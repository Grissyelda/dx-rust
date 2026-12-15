@echo off
rem Stops a running TRACE_ORIGINAL.bat loop (found by its command line) and the game it started.
powershell -NoProfile -Command "Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -like '*TRACE_ORIGINAL*' -or $_.CommandLine -like '*TRACE_ONE*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }"
taskkill /f /im DeusEx.exe >nul 2>&1
