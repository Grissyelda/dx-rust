@echo off
rem Checks the player-start rule: rebuilds the trace mod (it carries the scenario list), traces the original game on
rem the three new two-start maps, then traces ours on those and the Area 51 bunker. About 5 minutes plus our build.
cd /d "%~dp0"
call "%~dp0BUILD_TRACEMOD.bat" < nul
for %%s in (idle_12_vandenberg_gas idle_15_area51_final idle_15_area51_page) do call "%~dp0TRACE_ORIGINAL.bat" %%s
for %%s in (idle_15_area51_bunker idle_12_vandenberg_gas idle_15_area51_final idle_15_area51_page) do call "%~dp0TRACE_OURS.bat" %%s
echo Done.
pause
