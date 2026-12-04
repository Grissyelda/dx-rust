#!/usr/bin/env python3
"""Parity pass, step 2: names for the functions a DLL doesn't export, from their guard() strings.

Unreal Engine 1 release builds wrap nearly every function in guard(Class::Function) ... unguard. The name lives in
the catch handler (appUnwindThrow(name)), outside the function's body. MSVC links it back through the C++ exception
tables: the prologue pushes the function's __ehhandler stub (mov eax, FuncInfo; jmp __CxxFrameHandler); FuncInfo
(magic 0x19930520) lists its try blocks; each try block's catch handlers are code that pushes the name.

    python3 tools/parity/guards.py <dll> <dll>.functions.tsv  -> adds a guard column (prints the summary)

Private output (it names the original's functions): write it under /parity_private/.
"""
import re
import struct
import sys

import pefile

GUARD = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*::~?[A-Za-z_][A-Za-z0-9_]*$")


def main():
    dll, tsv = sys.argv[1], sys.argv[2]
    pe = pefile.PE(dll)
    base = pe.OPTIONAL_HEADER.ImageBase
    img = pe.get_memory_mapped_image()

    def u32(rva):
        return struct.unpack_from("<I", img, rva)[0]

    def wide(rva):
        s = []
        for i in range(96):
            if rva + 2 * i + 2 > len(img):
                return None
            c = struct.unpack_from("<H", img, rva + 2 * i)[0]
            if c == 0:
                return "".join(s)
            if c < 0x20 or c > 0x7E:
                return None
            s.append(chr(c))
        return None

    def va2rva(v):
        r = v - base
        return r if 0 <= r < len(img) - 4 else None

    def handler_names(funcinfo):
        if u32(funcinfo) & 0x1FFFFFFF != 0x19930520 & 0x1FFFFFFF:
            return []
        ntry = u32(funcinfo + 12)
        tmap = va2rva(u32(funcinfo + 16))
        names = []
        if tmap is None or ntry > 64:
            return names
        for t in range(ntry):
            e = tmap + 20 * t
            ncatch = u32(e + 12)
            harr = va2rva(u32(e + 16))
            if harr is None or ncatch > 16:
                continue
            for h in range(ncatch):
                code = va2rva(u32(harr + 16 * h + 12))
                if code is None:
                    continue
                # The handler pushes the name for appUnwindThrow: push imm32 within its first 48 bytes.
                for k in range(code, code + 48):
                    if img[k] == 0x68:
                        r = va2rva(u32(k + 1))
                        s = wide(r) if r is not None else None
                        if s and GUARD.match(s):
                            names.append(s)
                            break
        return names

    lines = open(tsv).read().splitlines()
    head = lines[0].split("\t")
    gi = head.index("guard") if "guard" in head else None
    out = [lines[0] if gi is not None else lines[0] + "\tguard"]
    named = unnamed = 0
    for line in lines[1:]:
        p = line.split("\t")
        rva, size = int(p[0], 16), int(p[1])
        guard = p[gi] if gi is not None and gi < len(p) else ""
        if not guard and p[2] == "0":
            # push imm32 (the __ehhandler stub) in the first 32 bytes of the prologue.
            for k in range(rva, min(rva + 32, rva + max(size, 32))):
                if img[k] != 0x68:
                    continue
                stub = va2rva(u32(k + 1))
                if stub is None or img[stub] != 0xB8:
                    continue
                fi = va2rva(u32(stub + 1))
                if fi is None:
                    continue
                ns = handler_names(fi)
                if ns:
                    guard = ns[0]
                    break
        if p[4].startswith("FUN_") and p[2] == "0":
            unnamed += 1
            named += bool(guard)
        p = p[:gi] if gi is not None else p
        out.append("\t".join(p + [guard]))
    open(tsv, "w").write("\n".join(out) + "\n")
    print(f"{dll}: {unnamed} unnamed functions, {named} named by their guard")


if __name__ == "__main__":
    main()
