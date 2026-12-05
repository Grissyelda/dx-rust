#!/usr/bin/env python3
"""Writes the trace mod's TracePlayer.uc with the steps of scenarios.txt (parity step 4).

    python3 tools/parity/trace/gen_mod.py   -> tools/parity/trace/mod/DXTrace/Classes/TracePlayer.uc

BUILD_TRACEMOD.bat runs this first when Python is there; the generated file is committed too, so the build also works
without Python.
"""
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def parse(path):
    """[(scenario, map, [(t, cmd, args)])]"""
    out = []
    cur = None
    for n, line in enumerate(open(path, encoding="utf-8"), 1):
        line = line.split("#", 1)[0].strip()
        if not line:
            continue
        p = line.split()
        if p[0] == "scenario":
            cur = (p[1], p[2], [])
            out.append(cur)
        elif p[0] == "at" and cur:
            cur[2].append((float(p[1]), p[2], [float(x) for x in p[3:]]))
        else:
            sys.exit(f"{path}:{n}: can't read {line!r}")
    return out


def main():
    scen = parse(os.path.join(HERE, "scenarios.txt"))
    lines = []
    i = 0
    for name, _, steps in scen:
        for t, cmd, args in sorted(steps, key=lambda s: s[0]):
            a = (args + [0.0, 0.0, 0.0])[:3]
            lines.append(f'\tSteps({i})=(Scenario="{name}",T={t:.6f},Cmd="{cmd}",A={a[0]:.6f},B={a[1]:.6f},C={a[2]:.6f})')
            i += 1
    if i > 1024:
        sys.exit("more than 1024 steps: raise Steps[] in TracePlayer.uc.in")
    src = open(os.path.join(HERE, "TracePlayer.uc.in"), encoding="utf-8").read()
    src = src.replace("// STEPS", "\n".join(lines))
    out = os.path.join(HERE, "mod", "DXTrace", "Classes", "TracePlayer.uc")
    with open(out, "w", encoding="utf-8", newline="\r\n") as f:
        f.write(src)
    print(f"{out}: {len(scen)} scenarios, {i} steps")


if __name__ == "__main__":
    main()
