@echo off
setlocal EnableExtensions
chcp 65001 >nul

if /i "%~1"=="--check" (
    set "RELEASE_DIR=%~dp0release"
    if not "%~2"=="" set "RELEASE_DIR=%~f2"
    goto :check
)
cd /d "%~dp0"
set "REPO_ROOT=%CD%"
set "RELEASE_DIR=%REPO_ROOT%\release"

if not defined MODSTUDIO_LIBS_SRC (
    for %%D in ("%REPO_ROOT%\libs" "%REPO_ROOT%\..\ModManager\libs") do if not defined MODSTUDIO_LIBS_SRC (
        set "CHECK_ROOT=%%~fD"
        call :check_tools >nul
        if not errorlevel 1 set "MODSTUDIO_LIBS_SRC=%%~fD"
    )
    if not defined MODSTUDIO_LIBS_SRC if exist "%REPO_ROOT%\libs" set "MODSTUDIO_LIBS_SRC=%REPO_ROOT%\libs"
    if not defined MODSTUDIO_LIBS_SRC if exist "%REPO_ROOT%\..\ModManager\libs" set "MODSTUDIO_LIBS_SRC=%REPO_ROOT%\..\ModManager\libs"
)

set "NO_RUN="
set "NO_PAUSE="
for %%A in (%*) do (
    if /i "%%~A"=="--no-run" set "NO_RUN=1"
    if /i "%%~A"=="--no-pause" set "NO_PAUSE=1"
)

echo [1/2] 正在编译 ModStudio Release 可执行文件……
pwsh -NoProfile -File "%REPO_ROOT%\build.ps1" Release
set "EXIT_CODE=%ERRORLEVEL%"
if not "%EXIT_CODE%"=="0" goto :done

echo [2/2] 正在整理绿色发布目录：%RELEASE_DIR%
pwsh -NoProfile -File "%REPO_ROOT%\publish.ps1"
set "EXIT_CODE=%ERRORLEVEL%"

:done
if "%EXIT_CODE%"=="0" (
    echo Release 构建完成。
    if not defined NO_RUN start "" /d "%RELEASE_DIR%" "%RELEASE_DIR%\modstudio.exe"
) else (
    echo Release 构建失败，退出码：%EXIT_CODE%
    if not defined NO_PAUSE pause
)
exit /b %EXIT_CODE%

:check
set "CHECK_ROOT=%RELEASE_DIR%\libs"
call :check_tools
if not exist "%RELEASE_DIR%\modstudio.exe" (
    echo 缺少 modstudio.exe，程序无法启动。
    set "MISSING=1"
)
for %%F in (model-viewer.min.js workbench-model-light.hdr workbench-model-sky.jpg) do if not exist "%RELEASE_DIR%\assets\model-viewer\%%F" (
    echo 缺少 assets\model-viewer\%%F，影响离线三维预览。
    set "MISSING=1"
)
for /d %%G in ("%~dp0assets\games\*") do if exist "%%G\game.ini" (
    for %%F in (game.ini logo.png) do if exist "%%G\%%F" if not exist "%RELEASE_DIR%\assets\games\%%~nxG\%%F" (
        echo 缺少内置游戏资源：assets\games\%%~nxG\%%F。
        set "MISSING=1"
    )
    if exist "%~dp0assets\category-bg\%%~nxG\*.png" if not exist "%RELEASE_DIR%\assets\category-bg\%%~nxG\*.png" (
        echo 缺少 assets\category-bg\%%~nxG 下的头像，影响模组分类显示。
        set "MISSING=1"
    )
)
if exist "%~dp0assets\category-bg\*.png" if not exist "%RELEASE_DIR%\assets\category-bg\*.png" (
    echo 缺少 assets\category-bg 下的头像，影响模组分类显示。
    set "MISSING=1"
)
if not exist "%RELEASE_DIR%\7zz.exe" if not exist "%RELEASE_DIR%\libs\7zip\7zz.exe" (
    if not exist "%RELEASE_DIR%\7z.exe" if not exist "%RELEASE_DIR%\libs\7zip\7z.exe" echo 未随包提供 7-Zip，压缩包导入和导出需系统安装或配置 NTE_7ZIP_PATH。
)
if "%MISSING%"=="0" echo 发布包文件检查通过。
exit /b %MISSING%

:check_tools
set "MISSING=0"
for %%F in (WorkbenchAssets.exe WorkbenchAssets.dll WorkbenchAssets.deps.json WorkbenchAssets.runtimeconfig.json CUE4Parse.dll CUE4Parse-Conversion.dll) do if not exist "%CHECK_ROOT%\cue4parse\win-x64\%%F" (
    echo 缺少 libs\cue4parse\win-x64\%%F，影响资源解析、预览和导出。
    set "MISSING=1"
)
if not exist "%CHECK_ROOT%\cue4parse\Mappings\HT-5.6.1-0+UE5-0196ef29.usmap" (
    echo 缺少 HT-5.6.1-0+UE5-0196ef29.usmap，资源解析需另行配置映射文件。
    set "MISSING=1"
)
if not exist "%CHECK_ROOT%\packager\NteMorphTargetPatch.exe" (
    echo 缺少 NteMorphTargetPatch.exe，影响模组封包。
    set "MISSING=1"
)
for %%F in (repak\repak.exe retoc\retoc.exe) do if not exist "%CHECK_ROOT%\%%F" (
    echo 缺少 libs\%%F，影响封包和项目校验。
    set "MISSING=1"
)
if not exist "%CHECK_ROOT%\retoc\oo2core_9_win64.dll" (
    echo 缺少 libs\retoc\oo2core_9_win64.dll，影响压缩资源解析。
    set "MISSING=1"
)
exit /b %MISSING%
