@echo off
rem Frame rate test: Liberty Island, standing on the dock, VSync and frame cap off, a copy of your settings (yours stay
rem as they are). Six runs of 40 seconds: Classic and Modern, each with this build's threading and with Bevy's own.
rem Results: prof_fps.txt (one line per run) and prof_fps_*.log beside this file. Don't touch the mouse meanwhile.
rem Put it beside dxview.exe, or leave it in tools\ of a built source folder.
setlocal enabledelayedexpansion
set HERE=%~dp0
set EXE=%HERE%dxview.exe
if not exist "%EXE%" set EXE=%HERE%..\target\fast\dxview.exe
if not exist "%EXE%" (echo dxview.exe not found & pause & exit /b 1)
for %%F in ("%EXE%") do set DIR=%%~dpF
set DXVIEW_PROF=1
set DXVIEW_GOD=1
set DXVIEW_UNFOCUSED=1
set DXVIEW_SHOT_TIMES=%TEMP%;40
set DXVIEW_SAVE_DIR=%TEMP%\dxrust_prof_saves
(echo DX RUST frame rate test %date% %time%)> "%HERE%prof_fps.txt"
for %%M in (classic modern) do (
  call :settings %%M
  call :run %%M ours
  set DXVIEW_ST_SCHEDULES=First,PreUpdate,Fixed,Last
  call :run %%M parallel_update
  set DXVIEW_BEVY_THREADS=6
  call :run %%M bevy_threads
  set DXVIEW_ST_SCHEDULES=
  set DXVIEW_BEVY_THREADS=
)
type "%HERE%prof_fps.txt"
pause
exit /b 0

:settings
set DXVIEW_SETTINGS=%TEMP%\dxrust_prof_%1.txt
findstr /v /b /c:"VSync=" /c:"FPSLimit=" "%DIR%settings.txt" > "%DXVIEW_SETTINGS%" 2>nul
(echo VSync=0)>> "%DXVIEW_SETTINGS%"
(echo FPSLimit=0)>> "%DXVIEW_SETTINGS%"
set DXVIEW_LOOK=%1
exit /b 0

:run
set LOG=%HERE%prof_fps_%1_%2.log
echo %1, %2 ...
"%EXE%" 01_NYC_UNATCOIsland.dx > "%LOG%" 2>&1
(echo %1, %2:)>> "%HERE%prof_fps.txt"
for /f "delims=" %%L in ('findstr /c:"PROF frames" "%LOG%"') do set LAST=%%L
(echo     !LAST!)>> "%HERE%prof_fps.txt"
exit /b 0
