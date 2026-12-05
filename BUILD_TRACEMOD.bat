@echo off
rem Parity step 4: builds the trace mod (DXTrace.u) into the original game with the Deus Ex SDK's UCC.exe.
rem Needs the SDK (v1112fm) installed into the game folder. Set DXGAME if the game isn't in the GOG folder.
setlocal
if "%DXGAME%"=="" set "DXGAME=C:\GOG Games\Deus Ex GOTY"
set "HERE=%~dp0"
if not exist "%DXGAME%\System\UCC.exe" (
  echo UCC.exe not found in "%DXGAME%\System". Install the Deus Ex SDK v1112fm into the game folder first.
  pause
  exit /b 1
)
where python >nul 2>nul && python "%HERE%tools\parity\trace\gen_mod.py"
if exist "%DXGAME%\DXTrace" rmdir /s /q "%DXGAME%\DXTrace"
xcopy /e /i /q "%HERE%tools\parity\trace\mod\DXTrace" "%DXGAME%\DXTrace" >nul
if exist "%DXGAME%\System\DXTrace.u" del "%DXGAME%\System\DXTrace.u"
rem A copy of DeusEx.ini with DXTrace added after the last EditPackages line.
powershell -NoProfile -Command "$l=Get-Content -LiteralPath '%DXGAME%\System\DeusEx.ini'; $i=($l | Select-String -Pattern '^EditPackages=' | Select-Object -Last 1).LineNumber; $o=$l[0..($i-1)]+'EditPackages=DXTrace'+$l[$i..($l.Count-1)]; Set-Content -LiteralPath '%DXGAME%\System\DXTraceMake.ini' -Value $o"
pushd "%DXGAME%\System"
UCC.exe make -ini=DXTraceMake.ini > "%HERE%tracemod_build.log" 2>&1
popd
if exist "%DXGAME%\System\DXTrace.u" (echo Built DXTrace.u) else (echo Build failed: see tracemod_build.log)
type "%HERE%tracemod_build.log" | findstr /i "error warning DXTrace"
pause
