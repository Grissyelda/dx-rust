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
call :restore
echo Done. Traces are in parity_private\trace.
exit /b 0

:restore
if exist "%DXGAME%\System\DeusEx.ini.tracebak" (
  copy /y "%DXGAME%\System\DeusEx.ini.tracebak" "%DXGAME%\System\DeusEx.ini" >nul
  del "%DXGAME%\System\DeusEx.ini.tracebak"
)
exit /b 0

:run
echo Tracing %1 on %2 ...
if exist "%DXGAME%\System\DXTrace.log" del "%DXGAME%\System\DXTrace.log"
rem The launcher may not pass a map URL through, so the start map goes into the game's own ini as well: [URL]
rem LocalMap = the scenario URL, Class = the trace player. The ini is copied first and put back at the end.
if not exist "%DXGAME%\System\DeusEx.ini.tracebak" copy /y "%DXGAME%\System\DeusEx.ini" "%DXGAME%\System\DeusEx.ini.tracebak" >nul
powershell -NoProfile -Command "$p='%DXGAME%\System\DeusEx.ini'; $u='%2.dx?Game=DXTrace.TraceGame?Scenario=%1'; $s=$false; $o=foreach($l in Get-Content -LiteralPath $p){ if($l -match '^\['){ $s=($l -eq '[URL]') }; if($s -and $l -match '^LocalMap='){ 'LocalMap='+$u } elseif($s -and $l -match '^Class='){ 'Class=DXTrace.TracePlayer' } else { $l } }; Set-Content -LiteralPath $p -Value $o"
rem -localdata keeps the launcher on the game's own System\DeusEx.ini (vanilla package paths, no mod folders);
rem LOG= names the log so it can't be confused with a normal session's.
start "" /wait "%DXGAME%\System\DeusEx.exe" "%2.dx?Game=DXTrace.TraceGame?Class=DXTrace.TracePlayer?Scenario=%1" -skipdialog -localdata LOG=DXTrace.log
if not exist "%DXGAME%\System\DXTrace.log" (echo No DXTrace.log for %1 & exit /b 0)
powershell -NoProfile -Command "Get-Content -LiteralPath '%DXGAME%\System\DXTrace.log' | ForEach-Object { $i=$_.IndexOf('DXTRACE '); if ($i -ge 0) { $_.Substring($i+8) } } | Set-Content -LiteralPath '%HERE%parity_private\trace\orig_%1.log'"
exit /b 0
