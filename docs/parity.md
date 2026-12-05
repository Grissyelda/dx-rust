# Classic parity pass

Goal: every piece of the original game that Deus Ex reaches is either ported (with a marker naming it), listed
as a deliberate deviation, or marked not needed - and recorded play matches the original.

## What stays private

Anything taken from the original's files stays on your own machine, as the game data does: the extracted
UnrealScript (`dxtool extract-src`), the inventory below (it lists the original's functions and addresses) and any
disassembly. `/parity_private/` is gitignored for it. What the project publishes is our Rust and descriptions of
behaviour in our own words.

## Step 1: inventory (tools/parity/inventory.py)

    cargo run --release -p dxtool -- extract-src "<Deus Ex>/System" dx_src
    pip install pefile            # and LLVM's llvm-undname
    python3 tools/parity/inventory.py "<Deus Ex>/System" dx_src parity_private

It reads the export tables of the game's DLLs (the engine exports nearly every class method by its C++ name, so
they arrive labelled), every `native` function in the scripts, and the `// uc:` / `// native:` markers in our
Rust, and writes:

- `functions.tsv`: every exported function (DLL, address, rough size, class, method, signature)
- `natives.tsv`: every script native, the `exec` function behind it, and where our Rust marks it ported
- `classes.tsv`: per C++ class, its exec natives and its internals by area (physics, AI, collision, render ...)
- `summary.md`: the counts

Sizes are rough (up to the next exported function) unless step 2 has run. Operators (`+`, `*` ...) don't map by
name; step 2 matches them by native number.

## Step 2: every function and the native number table

    tools/parity/ghidra/run.sh <Ghidra 11.x folder> "<Deus Ex>/System" parity_private/ghidra
    for d in Engine Core DeusEx Extension Render Fire ConSys; do
        python3 tools/parity/guards.py "<Deus Ex>/System/$d.dll" parity_private/ghidra/$d.functions.tsv
    done
    python3 tools/parity/inventory.py "<Deus Ex>/System" dx_src parity_private --ghidra parity_private/ghidra

- `ghidra/run.sh` runs Ghidra headless with `ghidra/ExportFunctions.java`: every function Ghidra finds, with its
  exact size and how often it's called, exported or not.
- `guards.py` names the functions a DLL doesn't export. UE1 release builds wrap functions in
  `guard(Class::Function)`; the name sits in the catch handler, which the MSVC exception tables link back to the
  function (prologue -> `__ehhandler` stub -> FuncInfo -> try blocks -> catch handlers).
- `inventory.py` recovers the native number table from the registration code (`GRegisterNative(n, ptr)` calls, and
  Core's inlined `GNatives[n] = ptr` stores), so natives named only by number (operators, intrinsics) find their
  `exec` function; with `--ghidra` it also uses exact sizes and writes `all_functions.tsv` (every function, named by
  its export, its guard, or not at all).

Most functions still unnamed after this are tiny (compiler helpers, thunks, destructors). DeusEx.dll and ConSys.dll
hardly use guard(), so their internal functions stay unnamed; they get names as step 3 reads them.

## Markers

- `// uc: Class.Function` (or `Class.State:Label`) on the Rust that ports a script function.
- `// native: Class.Function` on the Rust that implements a native or an engine internal, with a short spec of what
  it does in our own words above it. A port that differs on purpose says so:
  `// native: Class.Function (deviation: what differs and why)`.

## Step 3: specs, markers and the ledger

Each subsystem is read against the original (exports and guard names from step 2; private decompiled C from
`tools/parity/ghidra/Decompile.java`, which writes under `parity_private/decomp/`), and the Rust gets a spec in our
words and a marker. Differences found are fixed or marked as deviations.

    tools/parity/ghidra/run.sh-style:  analyzeHeadless <proj> dx -import Engine.dll -scriptPath tools/parity/ghidra \
        -postScript Decompile.java parity_private/decomp/physics APawn::physWalking ... -deleteProject

`inventory.py` writes `ledger.tsv`: every script native and every engine physics internal with a status:

- **ported**: a marker on our Rust (with its place);
- **deviation**: a marker that says how we differ;
- **referenced**: our comments name it but there's no marker yet (likely ported, not yet checked);
- **language**: Core maths, string and operator natives Rust has built in;
- **replaced / not needed**: whole classes listed in `tools/parity/classes.tsv` with the module that stands in for
  them (the UI window toolkit, network classes, editor-only classes ...) or why they don't matter;
- **missing**: none of the above.

Physics (subsystem 1) is done: `calcVelocity`, `physWalking` (floor gap), `physFalling`, `physSwimming` are ported
from their specs in `crates/imsim-core/src/movement.rs`.

## Step 4: trace diffing

The original and our build run the same scripted scenario and log the same fields; a tool compares them.

- `tools/parity/trace/scenarios.txt`: the scenarios (held keys, view direction, teleports, end), read by both sides.
- The original: the DXTrace mod (`tools/parity/trace/mod`, our own UnrealScript). `gen_mod.py` writes the scenario
  steps into it. `BUILD_TRACEMOD.bat` builds `DXTrace.u` with the Deus Ex SDK's UCC.exe (install SDK v1112fm into the
  game folder first); `TRACE_ORIGINAL.bat <scenario|all>` runs the game with
  `?Game=DXTrace.TraceGame?Class=DXTrace.TracePlayer?Scenario=<name>` and keeps the lines in
  `parity_private/trace/orig_<scenario>.log`.
- Ours: `DXVIEW_TRACE=<scenario>` starts on the scenario's map, plays it and writes
  `<data dir>/trace/ours_<scenario>.log` (or `DXVIEW_TRACE_OUT`). `TRACE_OURS.bat <scenario|all>` runs them.
- `tools/parity/tracediff.py <orig> <ours> [--pos 8 --vel 40 --report out.md]`: per player / pawn / mover the
  largest gaps and the first moment over tolerance, plus flags set in one run and not the other. It first shifts our
  times (within half a second) to line up the player's path: input lands on frames, so two runs start a frame or so
  apart. `--no-align` turns that off.
- Run both at a normal frame rate (the PC). At a few frames a second (headless software rendering) the physics clock
  is capped per frame and falls behind the game time the samples are stamped with.

## Next steps

- Step 3 for the remaining subsystems, in the roadmap's order (weapons and damage, AI, conversations and scripts,
  inventory and skills, HUD and menus, rendering, audio, save / load), turning `referenced` and `missing` into
  `ported` or `deviation`.
- More trace scenarios per subsystem (the roadmap asks for at least 40).
