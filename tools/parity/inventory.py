#!/usr/bin/env python3
"""Parity pass, step 1: an inventory of the original game's code, labelled, and how much of it the port covers.

Reads the player's own install and our source; writes a private report (never commit its output: it lists the
original's functions with their addresses). See docs/parity.md.

    python3 tools/parity/inventory.py <Deus Ex System dir> <extracted .uc dir> <out dir> [--ghidra <dir>] [rust src dir ...]

<extracted .uc dir> comes from `dxtool extract-src <System dir> <dir>`. Rust dirs default to crates/*/src.
--ghidra: the folder of <dll>.functions.tsv files from tools/parity/ghidra/run.sh (exact function sizes and the
functions the DLLs don't export).

Writes into <out dir>:
    functions.tsv   every exported function of the engine DLLs: dll, rva, est_size, class, method, kind, signature
    natives.tsv     every `native` UnrealScript function: package, class, function, index, flags, exec found in
                    which DLL (rva), and whether our Rust marks it ported (// uc: / // native:)
    classes.tsv     per C++ class: exported methods, of them exec natives, physics / AI / render internals
    ledger.tsv      the parity ledger: every script native and every engine physics internal with its status
                    (ported / deviation / language / missing) and where our Rust carries its marker
    summary.md      the counts, per package and per DLL, and the biggest unmarked areas

Needs `pefile` (pip) and `llvm-undname` (LLVM) for the MSVC names.
"""

import collections
import os
import struct
import re
import subprocess
import sys

DLLS = ["Core", "Engine", "DeusEx", "Extension", "Render", "Fire", "ConSys", "Window", "IpDrv", "DeusExText", "Galaxy", "WinDrv"]

# Which script packages' natives each DLL implements.
PKG_DLL = {"Core": "Core", "Engine": "Engine", "DeusEx": "DeusEx", "Extension": "Extension", "ConSys": "ConSys",
           "Fire": "Fire", "IpDrv": "IpDrv", "Render": "Render", "Window": "Window"}

# Method-name prefixes that point at engine internals the scripts never name (the other half of the parity work).
INTERNAL_KINDS = [
    ("physics", re.compile(r"^(phys|calcVelocity|moveSmooth|stepUp|processLanded|processHitWall|startNewPhysics|"
                           r"findWaterLine|SmoothHitWall|performPhysics|physicsRotation|TwoWallAdjust|fixedTurn)", re.I)),
    ("ai/navigation", re.compile(r"^(find|Pick|Point|Reach|reach|walkReachable|jumpReachable|flyReachable|swimReachable|"
                                 r"breadthPath|moveTo|moveToward|rotateToward|setMoveTarget|SeePawn|LineOfSightTo|"
                                 r"CanHear|CheckEnemyVisible|ShowSelf|HearNoise|AI)", re.I)),
    ("collision", re.compile(r"^(Line|Point|ClearCollision|SetCollision|Encroach|CheckEncroach|MoveActor|FarMoveActor|"
                             r"SinglePointCheck|SingleLineCheck|MultiLineCheck|Trace)", re.I)),
    ("render/lighting", re.compile(r"^(Draw|Render|Light|Lit|Span|Tex|Fog|Blit|Precache|Corona|Sprite)", re.I)),
    ("tick/timing", re.compile(r"^(Tick|TickAuthoritative|TickSimulated|TickSpecial|UpdateTimers|ProcessState|"
                               r"PreNetReceive|PostNetReceive)", re.I)),
    ("sound", re.compile(r"^(PlaySound|PlayOwnedSound|Sound|DemoPlaySound|GetSoundDuration)", re.I)),
]


def demangle(names):
    """MSVC names -> readable signatures (llvm-undname, one name per line)."""
    if not names:
        return []
    p = subprocess.run(["llvm-undname"], input="\n".join(names), capture_output=True, text=True)
    out = []
    lines = p.stdout.splitlines()
    # llvm-undname echoes each input then prints the result.
    i = 0
    while i < len(lines) and len(out) < len(names):
        if lines[i] == names[len(out)]:
            res = lines[i + 1] if i + 1 < len(lines) else lines[i]
            out.append(res)
            i += 2
        else:
            i += 1
    while len(out) < len(names):
        out.append(names[len(out)])
    return out


CLASS_METHOD = re.compile(r"(?:^|[\s*&])(?:class |struct )?([A-Za-z_][A-Za-z0-9_]*)::(~?[A-Za-z_][A-Za-z0-9_]*)\s*\(")


def exports(system_dir):
    import pefile
    rows = []
    for dll in DLLS:
        path = os.path.join(system_dir, dll + ".dll")
        if not os.path.isfile(path):
            continue
        pe = pefile.PE(path, fast_load=True)
        pe.parse_data_directories(directories=[pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_EXPORT"]])
        syms = [s for s in getattr(pe, "DIRECTORY_ENTRY_EXPORT", None).symbols] if hasattr(pe, "DIRECTORY_ENTRY_EXPORT") else []
        text = next((s for s in pe.sections if s.Name.rstrip(b"\0") == b".text"), None)
        lo = text.VirtualAddress if text else 0
        hi = lo + (text.Misc_VirtualSize if text else 0)
        code = sorted({s.address for s in syms if lo <= s.address < hi})
        nxt = {a: (code[i + 1] if i + 1 < len(code) else hi) for i, a in enumerate(code)}
        mangled = [s.name.decode("latin-1") for s in syms if s.name]
        nice = dict(zip(mangled, demangle(mangled)))
        for s in syms:
            if not s.name:
                continue
            m = s.name.decode("latin-1")
            sig = nice.get(m, m)
            is_code = lo <= s.address < hi
            cm = CLASS_METHOD.search(sig)
            cls, meth = (cm.group(1), cm.group(2)) if cm else ("", m)
            # An upper bound: to the next exported function (unexported helpers in between count with it).
            size = nxt.get(s.address, 0) - s.address if is_code else 0
            rows.append({"dll": dll, "rva": s.address, "size": size, "class": cls, "method": meth,
                         "kind": "code" if is_code else "data", "sig": sig, "mangled": m})
    return rows


def native_numbers(system_dir):
    """The native number each exec function is registered under (GNatives[number]): IMPLEMENT_FUNCTION exports a
    pointer `int<Class><execFunc>` and registers it at start-up, either through GRegisterNative(number, ptr)
    (push ptr; push number; call GRegisterNative / call [IAT]) or, inside Core where GRegisterNative lives, inlined
    as mov eax,[ptr] ... mov [GNatives + 4 * number], eax. Returns {(dll, 'U'|'A'... class, execFunc): number}
    (number -1 = registered by name only)."""
    import pefile
    out = {}
    for dll in DLLS:
        path = os.path.join(system_dir, dll + ".dll")
        if not os.path.isfile(path):
            continue
        pe = pefile.PE(path)
        base = pe.OPTIONAL_HEADER.ImageBase
        exp = {}
        if hasattr(pe, "DIRECTORY_ENTRY_EXPORT"):
            exp = {s.address + base: s.name.decode("latin-1") for s in pe.DIRECTORY_ENTRY_EXPORT.symbols if s.name}
        gnatives = next((a for a, n in exp.items() if n.startswith("?GNatives@@")), None)
        iat = set()
        for d in getattr(pe, "DIRECTORY_ENTRY_IMPORT", []):
            for imp in d.imports:
                if imp.name and b"GRegisterNative" in imp.name:
                    iat.add(imp.address)
        text = next((s for s in pe.sections if s.Name.rstrip(b"\0") == b".text"), None)
        if not text:
            continue
        code = text.get_data()
        va = base + text.VirtualAddress
        u32 = lambda o: struct.unpack_from("<I", code, o)[0]
        found = {}
        for i in range(len(code) - 24):
            op = code[i]
            if op not in (0x68, 0xA1):
                continue
            name = exp.get(u32(i + 1))
            if not name or not name.startswith("int"):
                continue
            j = i + 5
            if op == 0x68:
                # push ptr; push number; call
                if code[j] == 0x6A:
                    num = struct.unpack_from("<b", code, j + 1)[0]
                    j += 2
                elif code[j] == 0x68:
                    num = struct.unpack_from("<i", code, j + 1)[0]
                    j += 5
                else:
                    continue
                if code[j] == 0xE8 or (code[j] == 0xFF and code[j + 1] == 0x15 and u32(j + 2) in iat):
                    found[name] = num
            elif gnatives is not None:
                # mov eax,[ptr]; (anything short); mov [GNatives + 4n], eax
                k = code.find(b"\xA3", j, j + 24)
                while k != -1 and k < j + 24:
                    dest = u32(k + 1)
                    if gnatives <= dest < gnatives + 4 * 4096 and (dest - gnatives) % 4 == 0:
                        found[name] = (dest - gnatives) // 4
                        break
                    k = code.find(b"\xA3", k + 1, j + 24)
        for name, num in found.items():
            # int<Class><execFunc>: the class is the C++ one (UObject, AActor ...); exec starts the function.
            m = re.match(r"int([AUXD][A-Za-z0-9_]*?)(exec[A-Za-z0-9_]+)$", name)
            if m:
                out[(dll, m.group(1), m.group(2))] = num
    return out


def ghidra_functions(ghidra_dir):
    """Ghidra's function lists (tools/parity/ghidra/ExportFunctions.java, guard column from guards.py):
    {dll: [(rva, size, thunk, callers, name, guard)]}."""
    res = {}
    if not ghidra_dir or not os.path.isdir(ghidra_dir):
        return res
    for f in os.listdir(ghidra_dir):
        if not f.endswith(".functions.tsv"):
            continue
        rows = []
        for line in open(os.path.join(ghidra_dir, f), encoding="utf-8", errors="replace").read().splitlines()[1:]:
            p = line.split("\t")
            if len(p) >= 5:
                rows.append((int(p[0], 16), int(p[1]), p[2] == "1", int(p[3]), p[4], p[5] if len(p) > 5 else ""))
        res[f.split(".")[0]] = rows
    return res


NATIVE = re.compile(
    r"^\s*((?:(?:static|final|simulated|latent|iterator|singular|private|protected|const|exec|intrinsic|"
    r"native(?:\(\d+\))?|event|function|operator\(\d+\)|preoperator|postoperator|operator)\s+)+)"
    r"(?:[A-Za-z_][\w<>]*\s+)?([A-Za-z_]\w*|[^\s(]+)\s*\(", re.M)


def script_natives(uc_dir):
    rows = []
    for root, _, files in os.walk(uc_dir):
        for f in files:
            if not f.endswith(".uc"):
                continue
            pkg = os.path.basename(os.path.dirname(root)) if os.path.basename(root).lower() == "classes" else os.path.basename(root)
            cls = f[:-3]
            src = open(os.path.join(root, f), encoding="latin-1").read()
            src = re.sub(r"//[^\n]*", "", src)
            for m in NATIVE.finditer(src):
                head = m.group(1)
                if "native" not in head and "intrinsic" not in head:
                    continue
                idx = re.search(r"native\((\d+)\)", head)
                flags = sorted(set(w for w in head.split() if not w.startswith("native") and w not in ("function",)))
                rows.append({"pkg": pkg, "class": cls, "func": m.group(2), "index": idx.group(1) if idx else "",
                             "flags": ",".join(flags), "operator": "operator" in head})
    return rows


MARKER = re.compile(r"//\s*(uc|native):\s*([A-Za-z_]\w*)\.([A-Za-z_]\w*)(?:\s*\(deviation:\s*([^)]*)\))?")

# Core.Object natives that Rust has built in (maths, strings, vectors, rotators): nothing to port.
LANGUAGE = set(n.lower() for n in """Abs Sin Cos Tan Atan Exp Loge Sqrt Square FRand FMin FMax FClamp Lerp Smerp Min Max
Clamp Rand VSize Normal Invert VRand MirrorVectorByNormal Len InStr Mid Left Right Caps Chr Asc RotRand GetAxes GetUnAxes
OrthoRotation Normalize ClockwiseFrom""".split())


DEVIATIONS = {}
MENTION = re.compile(r"\b([A-Z][A-Za-z0-9_]*)\.([A-Za-z_][A-Za-z0-9_]*)\b")


def rust_mentions(dirs):
    """Every Class.Function our Rust names in a comment: likely ported, not yet checked (no marker)."""
    seen = set()
    for d in dirs:
        for root, _, files in os.walk(d):
            for f in files:
                if f.endswith(".rs"):
                    for line in open(os.path.join(root, f), encoding="utf-8", errors="replace"):
                        i = line.find("//")
                        if i >= 0:
                            for m in MENTION.finditer(line[i:]):
                                seen.add((m.group(1).lower(), m.group(2).lower()))
    return seen


def rust_markers(dirs):
    marked = collections.defaultdict(list)
    for d in dirs:
        for root, _, files in os.walk(d):
            for f in files:
                if not f.endswith(".rs"):
                    continue
                p = os.path.join(root, f)
                for n, line in enumerate(open(p, encoding="utf-8", errors="replace"), 1):
                    for m in MARKER.finditer(line):
                        key = (m.group(2).lower(), m.group(3).lower())
                        marked[key].append(f"{os.path.relpath(p)}:{n}")
                        if m.group(4):
                            DEVIATIONS[key] = m.group(4).strip()
    return marked


def main():
    if len(sys.argv) < 4:
        print(__doc__)
        sys.exit(2)
    system_dir, uc_dir, out = sys.argv[1], sys.argv[2], sys.argv[3]
    rest = sys.argv[4:]
    ghidra_dir = None
    if "--ghidra" in rest:
        i = rest.index("--ghidra")
        ghidra_dir = rest[i + 1]
        rest = rest[:i] + rest[i + 2:]
    rust_dirs = rest or sorted(os.path.join("crates", c, "src") for c in os.listdir("crates") if os.path.isdir(os.path.join("crates", c, "src")))
    os.makedirs(out, exist_ok=True)

    funcs = exports(system_dir)
    natives = script_natives(uc_dir)
    marked = rust_markers(rust_dirs)
    mentions = rust_mentions(rust_dirs)
    numbers = native_numbers(system_dir)
    ghidra = ghidra_functions(ghidra_dir)

    # Exact sizes from Ghidra where it ran (by entry address).
    for dll, rows in ghidra.items():
        size = {x[0]: x[1] for x in rows}
        for r in funcs:
            if r["dll"] == dll and r["kind"] == "code" and r["rva"] in size:
                r["size"] = size[r["rva"]]
                r["exact"] = True

    # exec<Func> on the C++ class (A<Class> for actors, U<Class> for objects).
    execs = collections.defaultdict(list)
    for r in funcs:
        if r["kind"] == "code" and r["method"].startswith("exec"):
            execs[(r["class"][1:].lower(), r["method"][4:].lower())].append(r)

    with open(os.path.join(out, "functions.tsv"), "w") as fo:
        fo.write("dll\trva\test_size\tclass\tmethod\tkind\tsignature\n")
        for r in sorted(funcs, key=lambda r: (r["dll"], r["rva"])):
            fo.write(f"{r['dll']}\t0x{r['rva']:08x}\t{r['size']}\t{r['class']}\t{r['method']}\t{r['kind']}\t{r['sig']}\n")

    # Every function Ghidra found, named by its export, else by its guard() string, else left unnamed.
    if ghidra:
        names = {(r["dll"], r["rva"]): f"{r['class']}::{r['method']}" if r["class"] else r["method"] for r in funcs if r["kind"] == "code"}
        with open(os.path.join(out, "all_functions.tsv"), "w") as fo:
            fo.write("dll\trva\tsize\tcallers\tname\tnamed_by\n")
            for dll, rows in sorted(ghidra.items()):
                for rva, sz, thunk, callers, gname, guard in rows:
                    if thunk:
                        continue
                    if (dll, rva) in names:
                        nm, by = names[(dll, rva)], "export"
                    elif guard:
                        nm, by = guard, "guard"
                    else:
                        nm, by = gname, ""
                    fo.write(f"{dll}\t0x{rva:08x}\t{sz}\t{callers}\t{nm}\t{by}\n")

    # By native number: GNatives[number] -> the exec function registered there (any DLL).
    by_number = {}
    by_exec = {(r["dll"], r["class"], r["method"]): r for r in funcs if r["kind"] == "code"}
    for (dll, cls, ex), num in numbers.items():
        if num >= 0 and (dll, cls, ex) in by_exec:
            by_number[num] = by_exec[(dll, cls, ex)]

    nat_rows = []
    for n in natives:
        hit = list(execs.get((n["class"].lower(), n["func"].lower()), []))
        if not hit and n["index"] and int(n["index"]) in by_number:
            hit = [by_number[int(n["index"])]]
        port = marked.get((n["class"].lower(), n["func"].lower()), [])
        nat_rows.append({**n, "exec": ";".join(f"{h['dll']}@0x{h['rva']:08x}" for h in hit), "size": max((h["size"] for h in hit), default=0),
                         "exec_name": ";".join(f"{h['class']}::{h['method']}" for h in hit),
                         "ported": ";".join(port[:3])})
    with open(os.path.join(out, "natives.tsv"), "w") as fo:
        fo.write("package\tclass\tfunction\tindex\tflags\texec\texec_name\tsize\tported_at\n")
        for r in sorted(nat_rows, key=lambda r: (r["pkg"], r["class"], r["func"])):
            fo.write(f"{r['pkg']}\t{r['class']}\t{r['func']}\t{r['index']}\t{r['flags']}\t{r['exec']}\t{r['exec_name']}\t{r['size']}\t{r['ported']}\n")

    # The parity ledger: one status per original item.
    cls_status = {}
    cls_file = os.path.join(os.path.dirname(os.path.abspath(__file__)), "classes.tsv")
    for line in open(cls_file, encoding="utf-8"):
        if line.startswith("#") or not line.strip():
            continue
        c = line.rstrip("\n").split("\t")
        cls_status[c[0].lower()] = (c[1], c[2] if len(c) > 2 else "")

    def status(key, operator, pkg, func, cls=""):
        if key in marked:
            return ("deviation: " + DEVIATIONS[key]) if key in DEVIATIONS else "ported"
        if operator or (pkg == "Core" and func.lower() in LANGUAGE):
            return "language"
        if key in mentions:
            return "referenced"
        cs = cls_status.get(f"{pkg}.{cls}.{func}".lower()) or cls_status.get(f"{pkg}.{cls}".lower())
        if cs:
            return cs[0] + (f" ({cs[1]})" if cs[1] else "")
        return "missing"
    ledger = []
    for r in nat_rows:
        key = (r["class"].lower(), r["func"].lower())
        ledger.append(("native", r["pkg"], r["class"], r["func"], status(key, r["operator"], r["pkg"], r["func"], r["class"]),
                       ";".join(marked.get(key, [])[:3])))
    phys = INTERNAL_KINDS[0][1]
    for r in funcs:
        if r["kind"] != "code" or not r["class"] or r["dll"] != "Engine":
            continue
        key = (r["class"][1:].lower(), r["method"].lower())
        if phys.search(r["method"]) or key in marked:
            ledger.append(("internal", r["dll"], r["class"][1:], r["method"], status(key, False, "Engine", r["method"], r["class"][1:]),
                           ";".join(marked.get(key, [])[:3])))
    with open(os.path.join(out, "ledger.tsv"), "w") as fo:
        fo.write("kind\tpackage\tclass\tfunction\tstatus\tported_at\n")
        for row in sorted(ledger):
            fo.write("\t".join(row) + "\n")
    ledger_count = collections.Counter((k, st.split(":")[0].split(" (")[0]) for k, _, _, _, st, _ in ledger)

    # Per C++ class: what it exports, sorted into exec natives and internal areas.
    per = collections.defaultdict(lambda: collections.Counter())
    for r in funcs:
        if r["kind"] != "code" or not r["class"]:
            continue
        c = per[(r["dll"], r["class"])]
        c["methods"] += 1
        c["bytes"] += r["size"]
        if r["method"].startswith("exec"):
            c["exec"] += 1
            continue
        for kind, rx in INTERNAL_KINDS:
            if rx.search(r["method"]):
                c[kind] += 1
                break
    kinds = [k for k, _ in INTERNAL_KINDS]
    with open(os.path.join(out, "classes.tsv"), "w") as fo:
        fo.write("dll\tclass\tmethods\test_bytes\texec\t" + "\t".join(kinds) + "\n")
        for (dll, cls), c in sorted(per.items(), key=lambda x: -x[1]["bytes"]):
            fo.write(f"{dll}\t{cls}\t{c['methods']}\t{c['bytes']}\t{c['exec']}\t" + "\t".join(str(c[k]) for k in kinds) + "\n")

    # Summary.
    by_pkg = collections.defaultdict(lambda: collections.Counter())
    for r in nat_rows:
        b = by_pkg[r["pkg"]]
        b["natives"] += 1
        b["operators"] += r["operator"]
        b["found"] += bool(r["exec"])
        b["ported"] += bool(r["ported"])
    by_dll = collections.defaultdict(lambda: collections.Counter())
    for r in funcs:
        b = by_dll[r["dll"]]
        b["exports"] += 1
        if r["kind"] == "code":
            b["code"] += 1
            b["bytes"] += r["size"]
            b["exec"] += r["method"].startswith("exec")
    with open(os.path.join(out, "summary.md"), "w") as fo:
        fo.write("# Parity inventory (private: lists the original's functions)\n\n")
        fo.write("## Script natives by package\n\n| Package | Natives | Operators | exec found in a DLL | Marked ported in Rust |\n|---|---|---|---|---|\n")
        for pkg, b in sorted(by_pkg.items(), key=lambda x: -x[1]["natives"]):
            fo.write(f"| {pkg} | {b['natives']} | {b['operators']} | {b['found']} | {b['ported']} |\n")
        fo.write("\n## Parity ledger\n\nPorted = a marker on our Rust; referenced = our comments name it (likely ported, "
                 "not yet checked); language = Rust has it built in.\n\n"
                 "Replaced / not needed come from tools/parity/classes.tsv.\n\n"
                 "| Kind | Ported | Deviation | Referenced | Language | Replaced | Not needed | Missing |\n"
                 "|---|---|---|---|---|---|---|---|\n")
        for k in ("native", "internal"):
            fo.write(f"| {k} | {ledger_count[(k, 'ported')]} | {ledger_count[(k, 'deviation')]} | "
                     f"{ledger_count[(k, 'referenced')]} | {ledger_count[(k, 'language')]} | "
                     f"{ledger_count[(k, 'replaced')]} | {ledger_count[(k, 'not needed')]} | "
                     f"{ledger_count[(k, 'missing')]} |\n")
        fo.write(f"\nNative numbers recovered from the binaries: {sum(1 for v in numbers.values() if v >= 0)} fixed, "
                 f"{sum(1 for v in numbers.values() if v < 0)} by name only.\n")
        fo.write("\n## Binaries\n\n| DLL | Exports | Exported functions | exec natives | All functions (Ghidra) | Not exported | Named by guard | Still unnamed | Code bytes (all, Ghidra) |\n|---|---|---|---|---|---|---|---|---|\n")
        for dll, b in sorted(by_dll.items(), key=lambda x: -x[1]["bytes"]):
            g = ghidra.get(dll)
            exported = {r["rva"] for r in funcs if r["dll"] == dll and r["kind"] == "code"}
            allf = len([x for x in g if not x[2]]) if g else "-"
            hidden = len([x for x in g if not x[2] and x[0] not in exported]) if g else "-"
            gbytes = sum(x[1] for x in g if not x[2]) if g else "-"
            guarded = len([x for x in g if not x[2] and x[0] not in exported and x[5]]) if g else "-"
            unnamed = hidden - guarded if g else "-"
            fo.write(f"| {dll} | {b['exports']} | {b['code']} | {b['exec']} | {allf} | {hidden} | {guarded} | {unnamed} | {gbytes} |\n")
        fo.write("\n## Engine internals the scripts never name (non-exec methods by area)\n\n| Area | Methods |\n|---|---|\n")
        tot = collections.Counter()
        for c in per.values():
            for k in kinds:
                tot[k] += c[k]
        for k in kinds:
            fo.write(f"| {k} | {tot[k]} |\n")
        fo.write("\n## Largest classes (estimated exported code)\n\n| DLL | Class | Methods | Bytes | exec |\n|---|---|---|---|---|\n")
        for (dll, cls), c in sorted(per.items(), key=lambda x: -x[1]["bytes"])[:30]:
            fo.write(f"| {dll} | {cls} | {c['methods']} | {c['bytes']} | {c['exec']} |\n")
        missing = [r for r in nat_rows if not r["exec"] and not r["operator"]]
        fo.write(f"\n## Natives with no exec export found: {len(missing)}\n\n")
        for r in missing[:80]:
            fo.write(f"- {r['pkg']}.{r['class']}.{r['func']} (native {r['index'] or '-'})\n")
    print(open(os.path.join(out, "summary.md")).read())


if __name__ == "__main__":
    main()
