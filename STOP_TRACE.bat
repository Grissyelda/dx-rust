@echo off
rem Stops a running TRACE_ORIGINAL.bat loop and the game it started.
taskkill /f /fi "WINDOWTITLE eq *TRACE_ORIGINAL*" >nul 2>&1
taskkill /f /im DeusEx.exe >nul 2>&1
