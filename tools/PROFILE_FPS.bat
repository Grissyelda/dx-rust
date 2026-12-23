@echo off
rem Frame rate test: Liberty Island, standing on the dock, VSync and frame cap off, a copy of your settings (yours stay
rem as they are). Three runs, about three minutes: Classic, Modern, and Classic after switching from Modern in play.
rem Results: prof_fps.txt (the averages, the pace and the graphics card's time) and prof_fps_*.log beside this file. Don't touch the mouse meanwhile.
rem Put it beside dxview.exe, or leave it in tools\ of a built source folder.
setlocal enabledelayedexpansion
set HERE=%~dp0
set EXE=%HERE%dxview.exe
if not exist "%EXE%" set EXE=%HERE%..\target\fast\dxview.exe
if not exist "%EXE%" (echo dxview.exe not found & pause & exit /b 1)
for %%F in ("%EXE%") do set DIR=%%~dpF
rem The game folder: the first argument, else the one the launcher or the game remembers.
set "GAME=%~1"
if not defined GAME for /f "usebackq tokens=1* delims==" %%A in (`findstr /b /c:"GamePath=" "%DIR%launcher.txt" 2^>nul`) do set "GAME=%%B"
if not defined GAME (echo No GamePath in launcher.txt: drag your Deus Ex folder onto this file. & pause & exit /b 1)
echo Game folder: %GAME%
set DXVIEW_PROF=1
set DXVIEW_GOD=1
set DXVIEW_SHOT_REAL=1
set DXVIEW_SHOT_TIMES=%TEMP%;40
set DXVIEW_SAVE_DIR=%TEMP%\dxrust_prof_saves
(echo DX RUST frame rate test %date% %time%)> "%HERE%prof_fps.txt"
call :settings classic
call :run classic as_played
call :settings modern
call :run modern as_played
set DXVIEW_REMASTER_AT=10
set DXVIEW_SHOT_TIMES=%TEMP%;75
call :run classic after_switch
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
"%EXE%" "%GAME%" 01_NYC_UNATCOIsland.dx > "%LOG%" 2>&1 < nul
(echo %1, %2:)>> "%HERE%prof_fps.txt"
for %%K in ("PROF frames" "PROF pace" "PROF gpu total") do (
  set LAST=
  for /f "delims=" %%L in ('findstr /c:%%K "%LOG%"') do set LAST=%%L
  (echo     !LAST!)>> "%HERE%prof_fps.txt"
)
exit /b 0
