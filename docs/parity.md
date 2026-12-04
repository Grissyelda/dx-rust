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
  it does in our own words above it.

## Next steps

3. A behaviour spec per native and per engine internal the game uses, in our own words; markers on the ports.
4. Trace diffing against the running original (a logging mod for the original, the same fields from our build).
