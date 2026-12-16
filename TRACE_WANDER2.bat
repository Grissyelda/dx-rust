@echo off
rem The player beside a wanderer, looking at it, for a minute (four spots), in the original and then ours. About 8
rem minutes plus our build.
cd /d "%~dp0"
call "%~dp0BUILD_TRACEMOD.bat" < nul
for %%s in (wander_seen_bp_w wander_seen_bp_e wander_seen_hq_w wander_seen_hq_s) do call "%~dp0TRACE_ORIGINAL.bat" %%s
for %%s in (wander_seen_bp_w wander_seen_bp_e wander_seen_hq_w wander_seen_hq_s) do call "%~dp0TRACE_OURS.bat" %%s
echo Done.
pause
