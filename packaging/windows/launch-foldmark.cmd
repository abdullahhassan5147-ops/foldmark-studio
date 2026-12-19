@echo off
rem Foldmark Studio launcher: open the app, starting the local daemon
rem only if it is not already answering. Health-checks
rem http://127.0.0.1:8765/ with curl.exe (ships with Windows 10 1803+)
rem instead of blindly spawning a duplicate daemon and sleeping 1s:
rem   1. If the daemon already answers, just open the browser.
rem   2. Otherwise start it minimized and poll until it answers
rem      (up to ~15s), then open the browser.
rem   3. If it never answers, say so plainly instead of opening a
rem      dead page. The daemon binds 127.0.0.1 only; close its
rem      minimized window to stop it.
setlocal
set "FM_URL=http://127.0.0.1:8765/"

call :healthy
if not errorlevel 1 goto open

start "Foldmark Studio daemon" /min "%~dp0foldmark.exe" serve

set /a FM_TRIES=0
:wait
timeout /t 1 /nobreak >nul
call :healthy
if not errorlevel 1 goto open
set /a FM_TRIES+=1
if %FM_TRIES% LSS 15 goto wait

echo Foldmark daemon did not answer at %FM_URL% after 15 seconds.
echo It may still be starting, or port 8765 may be in use by something else.
echo Run "foldmark serve" in a terminal to see the error, then try again.
pause
exit /b 1

:open
start "" "%FM_URL%"
exit /b 0

:healthy
rem Exit 0 only if something answers HTTP on the daemon port.
rem --fail makes HTTP errors count as unhealthy too. If curl.exe is
rem missing (pre-1803 Windows), errorlevel is 9009 and we fall through
rem to starting the daemon, matching the old behaviour.
curl.exe --fail --silent --max-time 2 -o nul "%FM_URL%" 2>nul
exit /b %errorlevel%
