@echo off
rem Brings this folder up to date with github.com/Grissyelda/dx-rust (main): downloads the zip and copies every
rem file in it over this folder. Files that aren't in the repository (target, logs, CLAUDE.md, parity_private,
rem android-key ...) are left alone; nothing here is deleted.
setlocal
cd /d "%~dp0"
set "TMPD=%TEMP%\dxrust_update"
if exist "%TMPD%" rmdir /s /q "%TMPD%"
mkdir "%TMPD%"
echo Downloading main from GitHub ...
powershell -NoProfile -Command "$ProgressPreference='SilentlyContinue'; Invoke-WebRequest -UseBasicParsing 'https://github.com/Grissyelda/dx-rust/archive/refs/heads/main.zip' -OutFile '%TMPD%\main.zip'; Expand-Archive -LiteralPath '%TMPD%\main.zip' -DestinationPath '%TMPD%' -Force" || (echo Download failed & pause & exit /b 1)
robocopy "%TMPD%\dx-rust-main" "%~dp0." /E /XF UPDATE_FROM_GITHUB.bat /NFL /NDL /NJH /NP > update.log
echo Updated (robocopy code %errorlevel%). >> update.log
rmdir /s /q "%TMPD%"
type update.log
