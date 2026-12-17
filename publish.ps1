#requires -Version 7.2
$ErrorActionPreference = 'Stop'
$release = Join-Path $PSScriptRoot 'release'
$temp = Join-Path $PSScriptRoot '.tmp'
$compiled = Join-Path $PSScriptRoot 'build/release'
$libs = $env:MODSTUDIO_LIBS_SRC
$timer = [Diagnostics.Stopwatch]::StartNew()

function Add-DirectoryFiles($Source, $Prefix, $Exclude = '') {
    if (!$Source -or !(Test-Path -LiteralPath $Source -PathType Container)) { return }
    $root = (Get-Item -LiteralPath $Source).FullName
    foreach ($file in Get-ChildItem -LiteralPath $root -File -Recurse -Force) {
        if ($Exclude -and $file.Extension -eq $Exclude) { continue }
        $files[(Join-Path $Prefix ([IO.Path]::GetRelativePath($root, $file.FullName)))] = $file.FullName
    }
}

function Invoke-FileOperation([scriptblock]$Operation) {
    for ($attempt = 1; ; $attempt++) {
        try { & $Operation; return }
        catch [IO.IOException] {
            if ($attempt -ge 3) { throw }
            Start-Sleep -Milliseconds 200
        }
    }
}

$files = @{ 'modstudio.exe' = Join-Path $compiled 'modstudio.exe' }
foreach ($dll in Get-ChildItem -LiteralPath $compiled -File -Filter '*.dll') {
    $files[$dll.Name] = $dll.FullName
}
foreach ($name in 'assets', 'LICENSES') {
    Add-DirectoryFiles (Join-Path $PSScriptRoot $name) $name
}
if ($libs) {
    Add-DirectoryFiles (Join-Path $libs 'cue4parse/win-x64') 'libs/cue4parse/win-x64' '.pdb'
    foreach ($name in 'cue4parse/Mappings', '7zip') {
        Add-DirectoryFiles (Join-Path $libs $name) "libs/$name"
    }
    foreach ($name in 'packager/NteMorphTargetPatch.exe', 'repak/repak.exe', 'retoc/retoc.exe',
                      'repak/oo2core_9_win64.dll', 'retoc/oo2core_9_win64.dll') {
        $path = Join-Path $libs $name
        if (Test-Path -LiteralPath $path -PathType Leaf) { $files["libs/$name"] = $path }
    }
}

foreach ($dir in $release, $temp) {
    if ((Test-Path -LiteralPath $dir) -and (Get-Item -LiteralPath $dir -Force).Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) {
        throw "不能使用链接目录：$dir"
    }
}
if ((Test-Path -LiteralPath $release) -and
    (Get-ChildItem -LiteralPath $release -Force -Recurse -Attributes ReparsePoint | Select-Object -First 1)) {
    throw '发布目录中存在链接，已保留原目录。'
}

$work = Join-Path $temp ("publish-" + [guid]::NewGuid().ToString('N'))
$stage = Join-Path $work 'new'
$backup = Join-Path $work 'previous'
[void][IO.Directory]::CreateDirectory($stage)
try {
    [IO.File]::WriteAllText((Join-Path $work '.keep'), '正在发布。')
    $copied = 0
    $bytes = 0L
    foreach ($name in $files.Keys) {
        $source = Get-Item -LiteralPath $files[$name]
        $old = Join-Path $release $name
        $new = Join-Path $stage $name
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($new))
        $bytes += $source.Length
        if ([IO.File]::Exists($old) -and $source.Length -eq [IO.FileInfo]::new($old).Length -and
            $source.LastWriteTimeUtc -eq [IO.File]::GetLastWriteTimeUtc($old)) {
            try {
                [void](New-Item -ItemType HardLink -Path $new -Target $old)
                continue
            } catch {
                Write-Verbose "无法复用 $name，改为复制。"
            }
        }
        Invoke-FileOperation { [IO.File]::Copy($source.FullName, $new, $true) }
        $copied++
    }

    & "$PSScriptRoot/release.cmd" --check $stage
    if ($LASTEXITCODE -and (Test-Path -LiteralPath $release)) {
        & "$PSScriptRoot/release.cmd" --check $release *> $null
        if (!$LASTEXITCODE) { throw '新发布包有缺项，已保留原有完整版本。' }
    }
    if (!$copied -and [IO.Directory]::GetFiles($release, '*', 'AllDirectories').Length -eq $files.Count) {
        Write-Host ('发布目录没有变化，复用 {0} 个文件，共 {1:N2} MiB，耗时 {2:N2} 秒。' -f
            $files.Count, ($bytes / 1MB), $timer.Elapsed.TotalSeconds)
        return
    }
    if ([IO.Directory]::Exists($release)) {
        Invoke-FileOperation { [IO.Directory]::Move($release, $backup) }
    }
    try {
        Invoke-FileOperation { [IO.Directory]::Move($stage, $release) }
    } catch {
        if ([IO.Directory]::Exists($backup)) {
            Invoke-FileOperation { [IO.Directory]::Move($backup, $release) }
        }
        throw
    }
    Write-Host ('发布耗时 {0:N2} 秒，共 {1:N2} MiB，复制 {2} 个文件，复用 {3} 个文件。' -f
        $timer.Elapsed.TotalSeconds, ($bytes / 1MB), $copied, ($files.Count - $copied))
} finally {
    if ([IO.Directory]::Exists($backup) -and [IO.Directory]::Exists($stage)) {
        Write-Warning "上一次发布保留在 $backup"
    } elseif ([IO.Path]::GetDirectoryName($work) -eq $temp) {
        try {
            [IO.File]::Delete((Join-Path $work '.keep'))
            Remove-Item -LiteralPath $work -Recurse -Force
        }
        catch { Write-Warning "临时发布目录清理失败：$_" }
    }
}
