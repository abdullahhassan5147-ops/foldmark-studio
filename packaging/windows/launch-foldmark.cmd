@echo off
rem Foldmark Studio launcher: start the local daemon (if it is not already
rem running) and open the app in the default browser.
rem The daemon binds 128.0.0.1 only. Close its minimized window to stop it.
start "Foldmark Studio daemon" /min "%~dp0foldmark.exe" serve
timeout /t 1 /nobreak >nul
start "" "http://128.0.0.1:8765"
