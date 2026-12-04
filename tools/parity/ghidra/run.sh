#!/bin/bash
# Parity pass, step 2: Ghidra's function lists for the game's DLLs (tools/parity/ghidra/ExportFunctions.java).
#   tools/parity/ghidra/run.sh <ghidra install dir> <Deus Ex System dir> <out dir> [DLL names...]
# Writes <out>/<dll>.functions.tsv and <out>/<dll>.log. Private output (lists the original's functions).
set -u
G="$1/support/analyzeHeadless"; SYS="$2"; OUT="$3"; shift 3
DLLS=("$@"); [ ${#DLLS[@]} -eq 0 ] && DLLS=(DeusEx Extension Core Engine ConSys Fire Render)
HERE="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$OUT"; PROJ="$(mktemp -d)"
for d in "${DLLS[@]}"; do
  "$G" "$PROJ" dx -import "$SYS/$d.dll" -overwrite -scriptPath "$HERE" -postScript ExportFunctions.java "$OUT" -deleteProject > "$OUT/$d.log" 2>&1
  echo "$d: exit $? ($(($(wc -l < "$OUT/$d.functions.tsv" 2>/dev/null || echo 1) - 1)) functions)"
done
rm -rf "$PROJ"
