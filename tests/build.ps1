#requires -Version 7.2
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$temp = Join-Path $root '.tmp'
$case = Join-Path $temp ("build-test-" + [guid]::NewGuid().ToString('N'))
$work = Join-Path $case '.tmp'
$old = [DateTime]::UtcNow.AddDays(-3)
$originalLibs = $env:MODSTUDIO_LIBS_SRC

# 构建脚本在隔离目录中执行，记录 Cargo 参数，不触发真实编译和清理。
$calls = [Collections.Generic.List[string]]::new()
function cargo {
    $calls.Add(($args -join ' '))
    $global:LASTEXITCODE = 0
}
function Get-Process { return }

try {
    foreach ($name in 'expired', 'recent', 'pinned', 'repo/.git', 'tools') {
        [void][IO.Directory]::CreateDirectory("$work/$name")
    }
    Copy-Item -LiteralPath "$root/build.ps1", "$root/publish.ps1", "$root/release.cmd" -Destination $case
    $env:MODSTUDIO_LIBS_SRC = "$work/tools"
    foreach ($name in 'expired/file', 'pinned/.keep', 'change.patch', 'work.index', 'locked', 'tools/tool') {
        [IO.File]::WriteAllText("$work/$name", 'test')
        [IO.File]::SetLastWriteTimeUtc("$work/$name", $old)
    }
    [IO.File]::WriteAllText("$work/recent/new", 'test')
    foreach ($name in 'expired', 'recent', 'pinned', 'repo/.git', 'repo', 'tools') {
        [IO.Directory]::SetLastWriteTimeUtc("$work/$name", $old)
    }
    $lock = [IO.File]::Open("$work/locked", 'Open', 'Read', 'None')
    try {
        & "$case/build.ps1" CleanTemp -DryRun
        if (!(Test-Path "$work/expired/file")) { throw '预览删除了文件。' }
        & "$case/build.ps1" Build
        if ($calls[-1] -ne 'build --locked' -or (Test-Path "$work/expired")) { throw '自动清理失败。' }
        foreach ($name in 'recent/new', 'pinned/.keep', 'repo/.git', 'change.patch', 'work.index', 'locked', 'tools/tool') {
            if (!(Test-Path "$work/$name")) { throw "误删临时项：$name" }
        }
    } finally {
        $lock.Dispose()
    }
    & "$case/build.ps1" Clean
    if ($calls[-1] -notlike 'clean *--workspace --profile dev' -or (Test-Path "$work/locked")) { throw '普通清理失败。' }
    & "$case/build.ps1" CleanAll
    if ($calls[-1] -ne "clean --frozen --target-dir $case\build" -or (Test-Path "$work/recent") -or
        !(Test-Path "$work/pinned/.keep")) { throw '完整清理失败。' }

    [void][IO.Directory]::CreateDirectory("$case/build/release")
    Copy-Item -LiteralPath "$root/assets" -Destination $case -Recurse
    [void][IO.Directory]::CreateDirectory("$work/tools/cue4parse/win-x64")
    foreach ($name in 'WorkbenchAssets.exe', 'WorkbenchAssets.dll', 'WorkbenchAssets.deps.json',
                      'WorkbenchAssets.runtimeconfig.json', 'CUE4Parse.dll', 'CUE4Parse-Conversion.dll') {
        [IO.File]::WriteAllText("$work/tools/cue4parse/win-x64/$name", 'test')
    }
    foreach ($name in 'cue4parse/Mappings/HT-5.6.1-0+UE5-0196ef29.usmap', 'packager/NteMorphTargetPatch.exe',
                      'repak/repak.exe', 'retoc/retoc.exe', 'retoc/oo2core_9_win64.dll') {
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName("$work/tools/$name"))
        [IO.File]::WriteAllText("$work/tools/$name", 'test')
    }
    $binary = "$case/build/release/modstudio.exe"
    [IO.File]::WriteAllText($binary, 'version one')
    & "$case/publish.ps1"
    [IO.File]::WriteAllText("$case/release/stale.dll", 'old')
    [IO.File]::WriteAllText($binary, 'updated')
    & "$case/publish.ps1"
    if ((Test-Path "$case/release/stale.dll") -or (Get-Content "$case/release/modstudio.exe") -ne 'updated') {
        throw '增量发布失败。'
    }
    $env:MODSTUDIO_LIBS_SRC = "$work/missing"
    [IO.File]::WriteAllText($binary, 'broken')
    try {
        & "$case/publish.ps1" *> $null
        throw '接受了不完整的发布包。'
    } catch {
        if ($_ -notmatch '新发布包有缺项') { throw }
    }
    if ((Get-Content "$case/release/modstudio.exe") -ne 'updated') { throw '没有保留上一版。' }
    Write-Host '构建维护与发布检查通过。'
} finally {
    $env:MODSTUDIO_LIBS_SRC = $originalLibs
    if ([IO.Path]::GetDirectoryName($case) -eq $temp -and (Test-Path -LiteralPath $case)) {
        Remove-Item -LiteralPath $case -Recurse -Force
    }
}
