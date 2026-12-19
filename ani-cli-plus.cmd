@echo off
setlocal
set "ani=%~dp0target\windows\ani.exe"
if not exist "%ani%" (
    echo Run build-windows.ps1 first. See README.md for Windows setup.
    pause
    exit /b 1
)
"%ani%" %*
set "result=%errorlevel%"
if "%~1"=="" if not "%result%"=="0" pause
exit /b %result%
