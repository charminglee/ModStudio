#requires -Version 7.2
[CmdletBinding()]
param(
    [ValidateSet('Build', 'Run', 'Gallery', 'Test', 'Release', 'Status', 'Clean', 'CleanTemp', 'CleanAll')]
    [string]$Action = 'Build',
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
$build = Join-Path $PSScriptRoot 'build'
$temp = Join-Path $PSScriptRoot '.tmp'
$stamp = Join-Path $build '.maintenance'
$manual = $Action -in 'Clean', 'CleanTemp', 'CleanAll'
$cutoff = [DateTime]::UtcNow.AddDays(-2)

function Get-TreeSize([string]$Path) {
    $size = 0L
    if ([IO.Directory]::Exists($Path)) {
        $options = [IO.EnumerationOptions]@{
            RecurseSubdirectories = $true
            AttributesToSkip = [IO.FileAttributes]::ReparsePoint
            IgnoreInaccessible = $false
        }
        foreach ($file in [IO.DirectoryInfo]::new($Path).EnumerateFiles('*', $options)) {
            $size += $file.Length
        }
    }
    return $size
}

function Test-ExpiredTemp([IO.FileSystemInfo]$Item) {
    if ($Item.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint) -or
        $Item.Name -in '.git', '.keep' -or $Item.Extension -in '.patch', '.diff', '.index' -or
        ($Action -ne 'CleanAll' -and $Item.LastWriteTimeUtc -ge $cutoff)) {
        return $false
    }
    if ($Item -is [IO.DirectoryInfo]) {
        foreach ($child in $Item.EnumerateFileSystemInfos()) {
            if (!(Test-ExpiredTemp $child)) { return $false }
        }
    } else {
        $Item.Open([IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::None).Dispose()
    }
    return $true
}

function Clear-TempFiles {
    if (![IO.Directory]::Exists($temp) -or (Test-Path -LiteralPath "$temp/.keep") -or
        (Test-Path -LiteralPath "$temp/.git")) { return }
    foreach ($item in [IO.DirectoryInfo]::new($temp).GetFileSystemInfos()) {
        try {
            if ([IO.Path]::GetDirectoryName($item.FullName) -ne $temp) { throw '临时目录越界。' }
            if ($env:MODSTUDIO_LIBS_SRC) {
                $tools = [IO.Path]::GetFullPath($env:MODSTUDIO_LIBS_SRC, $PSScriptRoot)
                if ("$tools\".StartsWith("$($item.FullName)\", [StringComparison]::OrdinalIgnoreCase)) { continue }
            }
            if (!(Test-ExpiredTemp $item)) { continue }
            Write-Host "待清理临时项：$($item.Name)"
            if (!$DryRun) {
                Remove-Item -LiteralPath $item.FullName -Force -Recurse
            }
        } catch {
            Write-Warning "跳过临时项 $($item.Name)：$_"
        }
    }
}

function Clear-CargoCache([string[]]$Selection) {
    if (![IO.Directory]::Exists($build)) { return }
    if (Get-ChildItem -LiteralPath $build -Recurse -Force -Attributes ReparsePoint | Select-Object -First 1) {
        throw '构建目录包含链接，已跳过清理。'
    }
    $options = @('clean', '--frozen', '--target-dir', $build) + $Selection
    if ($DryRun) { $options += '--dry-run' }
    Write-Host "cargo $options"
    & cargo @options
    if ($LASTEXITCODE) { throw 'Cargo 清理失败。' }
}

function Invoke-Maintenance {
    foreach ($dir in $build, $temp) {
        if ((Test-Path -LiteralPath $dir) -and (Get-Item -Force -LiteralPath $dir).Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) {
            throw "跳过链接目录：$dir"
        }
    }
    if ((Test-Path -LiteralPath $stamp) -and (Get-Item -LiteralPath $stamp -Force).LinkType) {
        throw '维护记录不能是链接。'
    }
    $version = rustc -V
    if ($LASTEXITCODE) { throw '读取 Rust 工具链版本失败。' }
    $previous = if ([IO.File]::Exists($stamp)) { [IO.File]::ReadAllText($stamp) }
    $changed = $previous -and $previous -ne $version
    if (!$manual -and $Action -ne 'Status' -and !$changed -and
        [IO.File]::GetLastWriteTimeUtc($stamp) -gt [DateTime]::UtcNow.AddHours(-6)) { return }

    $size = Get-TreeSize $build
    $release = Get-TreeSize (Join-Path $build 'release')
    Write-Host ('构建目录共 {0:N2} GiB，其中 Release 占 {1:N2} GiB，临时目录占 {2:N2} GiB。' -f
        ($size / 1GB), ($release / 1GB), ((Get-TreeSize $temp) / 1GB))
    if ($Action -eq 'Status') { return }

    $running = Get-Process modstudio, nyui-gallery -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith("$build\", [StringComparison]::OrdinalIgnoreCase) }
    if (!$DryRun -and ($running -or (Get-Process cargo, rustc -ErrorAction SilentlyContinue))) {
        if ($manual) { throw '构建或应用正在运行，请稍后重试。' }
        Write-Host '构建或应用正在运行，本次跳过自动清理。'
        return
    }
    if ($Action -eq 'CleanTemp') {
        Clear-TempFiles
        return
    }
    if ($Action -eq 'CleanAll') {
        Clear-CargoCache @()
    } else {
        if ($release -gt 8GB) {
            Clear-CargoCache @('--release')
            $size -= $release
        }
        if ($size -ge 45GB) {
            Clear-CargoCache @('--profile', 'dev')
        } elseif ($manual -or $size -ge 35GB -or $changed) {
            Clear-CargoCache @('--workspace', '--profile', 'dev')
        } elseif ($size -ge 25GB) {
            Write-Host '构建缓存已达 25 GiB，保留热缓存，达到 35 GiB 时清理工作区产物。'
        }
    }
    Clear-TempFiles
    if (!$DryRun -and $Action -ne 'CleanAll') {
        [void][IO.Directory]::CreateDirectory($build)
        [IO.File]::WriteAllText($stamp, $version)
    }
}

if ($DryRun -and !$manual) { throw '仅清理命令支持 -DryRun。' }
$targetDir = $env:CARGO_TARGET_DIR
$buildDir = $env:CARGO_BUILD_BUILD_DIR
Push-Location -LiteralPath $PSScriptRoot
try {
    $env:CARGO_TARGET_DIR = $build
    $env:CARGO_BUILD_BUILD_DIR = $build
    try {
        Invoke-Maintenance
    } catch {
        if ($manual -or $Action -eq 'Status') { throw }
        Write-Warning "自动维护未完成：$_"
    }
    [string[]]$command = switch ($Action) {
        Build   { 'build' }
        Run     { 'run' }
        Gallery { 'run', '--manifest-path', (Join-Path $PSScriptRoot '../NyUI/Cargo.toml'), '-p', 'nyui-gallery' }
        Test    { 'test', '--workspace' }
        Release { 'build', '--release' }
        default { return }
    }
    & cargo @command --locked
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
} finally {
    $env:CARGO_TARGET_DIR = $targetDir
    $env:CARGO_BUILD_BUILD_DIR = $buildDir
    Pop-Location
}
