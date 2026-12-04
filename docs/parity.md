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

Sizes are rough (up to the next exported function). Operators (`+`, `*` ...) don't map by name; they are matched
by native index in step 2.

## Markers

- `// uc: Class.Function` (or `Class.State:Label`) on the Rust that ports a script function.
- `// native: Class.Function` on the Rust that implements a native or an engine internal, with a short spec of what
  it does in our own words above it.

## Next steps

2. Exact function boundaries and the native index table from the binaries (Ghidra, headless); operators matched.
3. A behaviour spec per native and per engine internal the game uses, in our own words; markers on the ports.
4. Trace diffing against the running original (a logging mod for the original, the same fields from our build).
