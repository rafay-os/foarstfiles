@echo off
rem Builds FrostFiles on this PC and replaces the installed copy.
cd /d "%~dp0"
cargo build --release || (pause & exit /b 1)
taskkill /f /im frostfiles.exe >nul 2>&1
timeout /t 1 /nobreak >nul
set "DEST=%LOCALAPPDATA%\Programs\FrostFiles"
if not exist "%DEST%" mkdir "%DEST%"
copy /y target\release\frostfiles.exe "%DEST%" >nul || (pause & exit /b 1)
start "" "%DEST%\frostfiles.exe"
