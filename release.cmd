@echo off
setlocal EnableExtensions
chcp 65001 >nul

cd /d "%~dp0"
set "REPO_ROOT=%CD%"
set "BUILD_DIR=%REPO_ROOT%\build\release"
set "RELEASE_DIR=%REPO_ROOT%\release"

if not defined MODSTUDIO_LIBS_SRC (
    if exist "%REPO_ROOT%\libs" (
        set "MODSTUDIO_LIBS_SRC=%REPO_ROOT%\libs"
    ) else if exist "%REPO_ROOT%\..\ModManager\libs" (
        set "MODSTUDIO_LIBS_SRC=%REPO_ROOT%\..\ModManager\libs"
    )
)

echo [1/4] 正在编译 ModStudio Release 可执行文件……
cargo build --release
set "EXIT_CODE=%ERRORLEVEL%"
if not "%EXIT_CODE%"=="0" (
    echo cargo build --release 失败，退出码：%EXIT_CODE%
    goto :done
)

echo [2/4] 正在准备绿色发布目录：%RELEASE_DIR%
if exist "%RELEASE_DIR%" (
    rmdir /s /q "%RELEASE_DIR%"
    if errorlevel 1 (
        echo 清理旧发布目录失败，请确认 modstudio.exe 已退出。
        set "EXIT_CODE=1"
        goto :done
    )
)
mkdir "%RELEASE_DIR%" || (
    echo 创建发布目录失败：%RELEASE_DIR%
    set "EXIT_CODE=1"
    goto :done
)

copy /y "%BUILD_DIR%\modstudio.exe" "%RELEASE_DIR%\modstudio.exe" >nul
set "EXIT_CODE=%ERRORLEVEL%"
if not "%EXIT_CODE%"=="0" (
    echo 拷贝 modstudio.exe 失败，退出码：%EXIT_CODE%
    goto :done
)

for %%F in ("%BUILD_DIR%\*.dll") do (
    copy /y "%%~fF" "%RELEASE_DIR%\%%~nxF" >nul || (
        echo 拷贝 %%~nxF 失败。
        set "EXIT_CODE=1"
        goto :done
    )
)

echo [3/4] 正在复制静态资源与许可声明……
if exist "%REPO_ROOT%\assets" (
    robocopy "%REPO_ROOT%\assets" "%RELEASE_DIR%\assets" /E /NFL /NDL /NJH /NJS /NC /NS /NP >nul
    if errorlevel 8 (
        echo 复制 assets 目录失败。
        set "EXIT_CODE=1"
        goto :done
    )
)
if exist "%REPO_ROOT%\LICENSES" (
    robocopy "%REPO_ROOT%\LICENSES" "%RELEASE_DIR%\LICENSES" /E /NFL /NDL /NJH /NJS /NC /NS /NP >nul
    if errorlevel 8 (
        echo 复制 LICENSES 目录失败。
        set "EXIT_CODE=1"
        goto :done
    )
)

echo [4/4] 正在整理运行时外部工具（libs）……
if not defined MODSTUDIO_LIBS_SRC (
    echo 未找到外部工具源目录 libs，已跳过 libs 复制（可设置 MODSTUDIO_LIBS_SRC 环境变量）。
    goto :summary
)

if exist "%MODSTUDIO_LIBS_SRC%\cue4parse\win-x64" (
    robocopy "%MODSTUDIO_LIBS_SRC%\cue4parse\win-x64" "%RELEASE_DIR%\libs\cue4parse\win-x64" /E /XF *.pdb /NFL /NDL /NJH /NJS /NC /NS /NP >nul
    if errorlevel 8 (
        echo 复制 cue4parse 运行时失败。
        set "EXIT_CODE=1"
        goto :done
    )
)
if exist "%MODSTUDIO_LIBS_SRC%\cue4parse\Mappings" (
    robocopy "%MODSTUDIO_LIBS_SRC%\cue4parse\Mappings" "%RELEASE_DIR%\libs\cue4parse\Mappings" /E /NFL /NDL /NJH /NJS /NC /NS /NP >nul
    if errorlevel 8 (
        echo 复制 usmap 映射文件失败。
        set "EXIT_CODE=1"
        goto :done
    )
)
if exist "%MODSTUDIO_LIBS_SRC%\packager\NteMorphTargetPatch.exe" (
    mkdir "%RELEASE_DIR%\libs\packager" >nul 2>&1
    copy /y "%MODSTUDIO_LIBS_SRC%\packager\NteMorphTargetPatch.exe" "%RELEASE_DIR%\libs\packager\NteMorphTargetPatch.exe" >nul || (
        echo 复制 NteMorphTargetPatch.exe 失败。
        set "EXIT_CODE=1"
        goto :done
    )
)
if exist "%MODSTUDIO_LIBS_SRC%\repak\repak.exe" (
    mkdir "%RELEASE_DIR%\libs\repak" >nul 2>&1
    copy /y "%MODSTUDIO_LIBS_SRC%\repak\repak.exe" "%RELEASE_DIR%\libs\repak\repak.exe" >nul || (
        echo 复制 repak.exe 失败。
        set "EXIT_CODE=1"
        goto :done
    )
    if exist "%MODSTUDIO_LIBS_SRC%\repak\oo2core_9_win64.dll" (
        copy /y "%MODSTUDIO_LIBS_SRC%\repak\oo2core_9_win64.dll" "%RELEASE_DIR%\libs\repak\oo2core_9_win64.dll" >nul || (
            echo 复制 repak\oo2core_9_win64.dll 失败。
            set "EXIT_CODE=1"
            goto :done
        )
    )
)
if exist "%MODSTUDIO_LIBS_SRC%\retoc\retoc.exe" (
    mkdir "%RELEASE_DIR%\libs\retoc" >nul 2>&1
    copy /y "%MODSTUDIO_LIBS_SRC%\retoc\retoc.exe" "%RELEASE_DIR%\libs\retoc\retoc.exe" >nul || (
        echo 复制 retoc.exe 失败。
        set "EXIT_CODE=1"
        goto :done
    )
    if exist "%MODSTUDIO_LIBS_SRC%\retoc\oo2core_9_win64.dll" (
        copy /y "%MODSTUDIO_LIBS_SRC%\retoc\oo2core_9_win64.dll" "%RELEASE_DIR%\libs\retoc\oo2core_9_win64.dll" >nul || (
            echo 复制 retoc\oo2core_9_win64.dll 失败。
            set "EXIT_CODE=1"
            goto :done
        )
    )
)

:summary
set "EXIT_CODE=0"
echo.
echo 已输出绿色发布目录：%RELEASE_DIR%
for %%F in ("%RELEASE_DIR%\*") do echo   %%~nxF  ^(%%~zF bytes^)
if exist "%RELEASE_DIR%\assets" echo   assets\
if exist "%RELEASE_DIR%\libs" echo   libs\
if exist "%RELEASE_DIR%\LICENSES" echo   LICENSES\

:done
echo.
if "%EXIT_CODE%"=="0" (
    echo Release 构建完成。
) else (
    echo Release 构建失败，退出码：%EXIT_CODE%
    if /i not "%~1"=="--no-pause" pause
)

exit /b %EXIT_CODE%
