#!/usr/bin/env python3
"""Parity pass, step 1: an inventory of the original game's code, labelled, and how much of it the port covers.

Reads the player's own install and our source; writes a private report (never commit its output: it lists the
original's functions with their addresses). See docs/parity.md.

    python3 tools/parity/inventory.py <Deus Ex System dir> <extracted .uc dir> <out dir> [rust src dir ...]

<extracted .uc dir> comes from `dxtool extract-src <System dir> <dir>`. Rust dirs default to crates/*/src.

Writes into <out dir>:
    functions.tsv   every exported function of the engine DLLs: dll, rva, est_size, class, method, kind, signature
    natives.tsv     every `native` UnrealScript function: package, class, function, index, flags, exec found in
                    which DLL (rva), and whether our Rust marks it ported (// uc: / // native:)
    classes.tsv     per C++ class: exported methods, of them exec natives, physics / AI / render internals
    summary.md      the counts, per package and per DLL, and the biggest unmarked areas

Needs `pefile` (pip) and `llvm-undname` (LLVM) for the MSVC names.
"""

import collections
import os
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


MARKER = re.compile(r"//\s*(uc|native):\s*([A-Za-z_]\w*)\.([A-Za-z_]\w*)")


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
                        marked[(m.group(2).lower(), m.group(3).lower())].append(f"{os.path.relpath(p)}:{n}")
    return marked


def main():
    if len(sys.argv) < 4:
        print(__doc__)
        sys.exit(2)
    system_dir, uc_dir, out = sys.argv[1], sys.argv[2], sys.argv[3]
    rust_dirs = sys.argv[4:] or sorted(os.path.join("crates", c, "src") for c in os.listdir("crates") if os.path.isdir(os.path.join("crates", c, "src")))
    os.makedirs(out, exist_ok=True)

    funcs = exports(system_dir)
    natives = script_natives(uc_dir)
    marked = rust_markers(rust_dirs)

    # exec<Func> on the C++ class (A<Class> for actors, U<Class> for objects).
    execs = collections.defaultdict(list)
    for r in funcs:
        if r["kind"] == "code" and r["method"].startswith("exec"):
            execs[(r["class"][1:].lower(), r["method"][4:].lower())].append(r)

    with open(os.path.join(out, "functions.tsv"), "w") as fo:
        fo.write("dll\trva\test_size\tclass\tmethod\tkind\tsignature\n")
        for r in sorted(funcs, key=lambda r: (r["dll"], r["rva"])):
            fo.write(f"{r['dll']}\t0x{r['rva']:08x}\t{r['size']}\t{r['class']}\t{r['method']}\t{r['kind']}\t{r['sig']}\n")

    nat_rows = []
    for n in natives:
        hit = execs.get((n["class"].lower(), n["func"].lower()), [])
        port = marked.get((n["class"].lower(), n["func"].lower()), [])
        nat_rows.append({**n, "exec": ";".join(f"{h['dll']}@0x{h['rva']:08x}" for h in hit), "size": max((h["size"] for h in hit), default=0),
                         "ported": ";".join(port[:3])})
    with open(os.path.join(out, "natives.tsv"), "w") as fo:
        fo.write("package\tclass\tfunction\tindex\tflags\texec\test_size\tported_at\n")
        for r in sorted(nat_rows, key=lambda r: (r["pkg"], r["class"], r["func"])):
            fo.write(f"{r['pkg']}\t{r['class']}\t{r['func']}\t{r['index']}\t{r['flags']}\t{r['exec']}\t{r['size']}\t{r['ported']}\n")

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
        fo.write("\n## Binaries\n\n| DLL | Exports | Functions | exec natives | Code bytes (exported, est.) |\n|---|---|---|---|---|\n")
        for dll, b in sorted(by_dll.items(), key=lambda x: -x[1]["bytes"]):
            fo.write(f"| {dll} | {b['exports']} | {b['code']} | {b['exec']} | {b['bytes']} |\n")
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
