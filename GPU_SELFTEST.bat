@echo off
rem GPU self-test: builds GitHub main (in the dx-rust-git clone beside this folder, like TRACE_OURS.bat) and runs
rem `dxview --gpu-selftest` - every material and drawing path on test objects, no game files needed. The report is
rem written to selftest.txt (and each stage's picture to selftest_<stage>.ppm) beside dxview.exe in that clone's
rem target\fast folder, and copied here as selftest.txt. Optional: GPU_SELFTEST.bat <stage> (plain, modern, msaa,
rem simple) runs one stage.
setlocal
cd /d "%~dp0"
set "HERE=%~dp0"
if "%DXSRC%"=="" set "DXSRC=%USERPROFILE%\Documents\dx-rust-git"
if not exist "%DXSRC%\.git" (git clone https://github.com/Grissyelda/dx-rust "%DXSRC%") else (git -C "%DXSRC%" pull --ff-only)
echo === build started %date% %time% === > build.log
pushd "%DXSRC%"
set "CARGO_TARGET_DIR=%DXSRC%\target"
"%USERPROFILE%\.cargo\bin\cargo.exe" build --profile fast -p dxview >> "%HERE%build.log" 2>&1
set BUILDERR=%errorlevel%
popd
if not "%BUILDERR%"=="0" (echo === BUILD FAILED, see build.log === & pause & exit /b 1)
if not "%~1"=="" set "DXVIEW_SELFTEST_ONLY=%~1"
"%DXSRC%\target\fast\dxview.exe" --gpu-selftest
set RESULT=%errorlevel%
copy /y "%DXSRC%\target\fast\selftest.txt" "%HERE%selftest.txt" >nul 2>&1
type "%HERE%selftest.txt"
if "%RESULT%"=="0" (echo === PASSED ===) else (echo === FAILED: see selftest.txt ===)
pause
