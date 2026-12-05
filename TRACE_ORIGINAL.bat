@echo off
rem Parity step 4: runs the original game through one trace scenario (or "all") and keeps its trace in
rem parity_private\trace\orig_<scenario>.log. Build the mod first (BUILD_TRACEMOD.bat). Don't touch the keyboard or
rem mouse while it runs; the game quits by itself at the end of each scenario.
setlocal enabledelayedexpansion
if "%DXGAME%"=="" set "DXGAME=C:\GOG Games\Deus Ex GOTY"
set "HERE=%~dp0"
set "SCEN=%~1"
if "%SCEN%"=="" set "SCEN=all"
if not exist "%HERE%parity_private\trace" mkdir "%HERE%parity_private\trace"
for /f "tokens=1-3" %%a in ('findstr /b /c:"scenario " "%HERE%tools\parity\trace\scenarios.txt"') do (
  if "%SCEN%"=="all" (call :run %%b %%c) else if "%SCEN%"=="%%b" (call :run %%b %%c)
)
echo Done. Traces are in parity_private\trace.
exit /b 0

:run
echo Tracing %1 on %2 ...
if exist "%DXGAME%\System\DeusEx.log" del "%DXGAME%\System\DeusEx.log"
start "" /wait "%DXGAME%\System\DeusEx.exe" "%2.dx?Game=DXTrace.TraceGame?Class=DXTrace.TracePlayer?Scenario=%1" -skipdialog
powershell -NoProfile -Command "Get-Content -LiteralPath '%DXGAME%\System\DeusEx.log' | ForEach-Object { $i=$_.IndexOf('DXTRACE '); if ($i -ge 0) { $_.Substring($i+8) } } | Set-Content -LiteralPath '%HERE%parity_private\trace\orig_%1.log'"
exit /b 0
