@echo off
setlocal EnableExtensions
chcp 65001 >nul

pushd "%~dp0" || exit /b 1
pwsh -NoProfile -File "%~dp0build.ps1" Gallery
set "EXIT_CODE=%ERRORLEVEL%"
popd

if not "%EXIT_CODE%"=="0" (
    echo 组件画廊运行失败，退出码：%EXIT_CODE%
    if /i not "%~1"=="--no-pause" pause
)
exit /b %EXIT_CODE%
