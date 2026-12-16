@echo off
rem Two one-minute idle traces (Battery Park, UNATCO HQ) to time the original's wanderers, then ours. About 4 minutes
rem plus our build.
cd /d "%~dp0"
call "%~dp0BUILD_TRACEMOD.bat" < nul
for %%s in (idle_long_02_nyc_batterypark idle_long_01_nyc_unatcohq) do call "%~dp0TRACE_ORIGINAL.bat" %%s
for %%s in (idle_long_02_nyc_batterypark idle_long_01_nyc_unatcohq) do call "%~dp0TRACE_OURS.bat" %%s
echo Done.
pause
