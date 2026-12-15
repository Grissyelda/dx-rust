@echo off
rem Parity step 4: runs our build through one trace scenario (or "all") in Classic, with a settings copy of its own,
rem and keeps the trace in parity_private\trace\ours_<scenario>.log; then compares it with the original's trace
rem (TRACE_ORIGINAL.bat) when there is one, into parity_private\trace\diff_<scenario>.md.
setlocal enabledelayedexpansion
cd /d "%~dp0"
set "HERE=%~dp0"
if "%DXGAME%"=="" set "DXGAME=C:\GOG Games\Deus Ex GOTY"
rem The traced build is GitHub main (the master copy), kept in a clone beside this folder, with its own target:
rem sharing this folder's target let Cargo take this folder's older build of a crate of the same name as fresh.
if "%DXSRC%"=="" set "DXSRC=%USERPROFILE%\Documents\dx-rust-git"
if not exist "%DXSRC%\.git" (git clone https://github.com/Grissyelda/dx-rust "%DXSRC%") else (git -C "%DXSRC%" pull --ff-only)
set "SCEN=%~1"
if "%SCEN%"=="" set "SCEN=all"
taskkill /im dxview.exe /f >nul 2>&1
echo === build started %date% %time% === > build.log
pushd "%DXSRC%"
set "CARGO_TARGET_DIR=%DXSRC%\target"
"%USERPROFILE%\.cargo\bin\cargo.exe" build --profile fast -p dxview >> "%HERE%build.log" 2>&1
set BUILDERR=%errorlevel%
popd
if not "%BUILDERR%"=="0" (echo === BUILD FAILED === >> build.log & exit /b 1)
if not exist parity_private\trace mkdir parity_private\trace
if not exist test_out mkdir test_out
(echo ModernMode=0)> test_out\trace_settings.txt
(echo Sprint=0)>> test_out\trace_settings.txt
(echo VSync=0)>> test_out\trace_settings.txt
(echo WelcomeSeen=99)>> test_out\trace_settings.txt
set DXVIEW_SETTINGS=%~dp0test_out\trace_settings.txt
rem Classic, no mods, on the same install the original was traced on.
set DXVIEW_NO_MODS=1
set DXVIEW_SAVE_DIR=%~dp0test_out\trace_saves
for /f "tokens=1-3" %%a in ('findstr /b /c:"scenario " "%~dp0tools\parity\trace\scenarios.txt"') do (
  if "%SCEN%"=="all" (call :run %%b) else if "%SCEN%"=="%%b" (call :run %%b)
)
echo Done. Traces and diffs are in parity_private\trace.
exit /b 0

:run
echo Tracing %1 ...
set DXVIEW_TRACE=%1
set "DXVIEW_TRACE_OUT=%~dp0parity_private\trace\ours_%1.log"
"%DXSRC%\target\fast\dxview.exe" "%DXGAME%" > "%~dp0test_out\trace_%1_stdout.log" 2>&1
if exist "parity_private\trace\orig_%1.log" (
  where python >nul 2>nul && python tools\parity\tracediff.py "parity_private\trace\orig_%1.log" "parity_private\trace\ours_%1.log" --report "parity_private\trace\diff_%1.md" >nul
)
exit /b 0
