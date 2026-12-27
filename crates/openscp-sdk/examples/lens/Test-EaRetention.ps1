#requires -Version 7.0
# Read-only release check for the local Dawn kits. Never start an EXE or switch a runtime.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Current,
    [Parameter(Mandatory)][string]$Previous,
    [string]$Root = 'D:\real-ea'
)
$ErrorActionPreference = 'Stop'
$pattern = '^\d+-EA(?:-[a-z0-9-]+)?$'
if ($Current -notmatch $pattern -or $Previous -notmatch $pattern -or $Current -eq $Previous) {
    throw '两个交付目录必须不同 / Supply two distinct EA kit names'
}
$kits = @(Get-ChildItem -LiteralPath $Root -Force -Directory |
    Where-Object { $_.Name -match $pattern -or $_.Name -match '^Dawn-\d+-EA$' })
if ($kits.Count -ne 2 -or $Current -notin $kits.Name -or $Previous -notin $kits.Name) {
    throw "交付目录与保留清单不符 / Unexpected release set $($kits.Name -join ', ')"
}

function Read-EaBundle([string]$Exe) {
    # Read the embedded bytes of our own verified local launchers without invoking Activate.
    $assembly = [Reflection.Assembly]::Load([IO.File]::ReadAllBytes($Exe))
    $bundle = @{}
    foreach ($name in 'runtime', 'dawn39', 'traffic39') {
        $stream = $assembly.GetManifestResourceStream($name)
        if (!$stream) { throw "缺少内置文件 / Missing resource $name in $Exe" }
        try { $bundle[$name] = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
        finally { $stream.Dispose() }
    }
    return $bundle
}

$pair = @{}
foreach ($kit in $kits) {
    $files = @{}
    foreach ($line in Get-Content -LiteralPath (Join-Path $kit.FullName 'SHA256SUMS.txt')) {
        if ($line -notmatch '^([a-f0-9]{64})  ([\w.-]+(?:[\\/][\w.-]+)*)$' -or
            ($Matches[2] -split '[\\/]') -contains '..') { throw $line }
        $path = Join-Path $kit.FullName $Matches[2]
        if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $Matches[1]) { throw $path }
        $files.Add([IO.Path]::GetFullPath($path), $true)
    }
    $programs = @(Get-ChildItem -LiteralPath $kit.FullName -File -Recurse -Force -Filter '*.exe')
    foreach ($exe in $programs) {
        if (!$files.ContainsKey($exe.FullName) -or $exe.Name -notmatch '^(Start|Restore|Audit)-.+\.exe$') {
            throw "未登记或已停用 / Unexpected program $($exe.FullName)"
        }
    }
    $start = @($programs | Where-Object Name -Like 'Start-*')
    $restore = @($programs | Where-Object Name -Like 'Restore-*')
    if ($start.Count -ne 1 -or $restore.Count -ne [int]($kit.Name -eq $Current)) {
        throw "入口数量错误 / Unexpected start or restore count in $($kit.Name)"
    }
    $pair[$kit.Name] = Read-EaBundle $start[0].FullName
    if ($kit.Name -eq $Current) { $rollback = Read-EaBundle $restore[0].FullName }
}
foreach ($part in $rollback.Keys) {
    if ($rollback[$part] -ne $pair[$Previous][$part]) { throw "回退不匹配 / Rollback mismatch $part" }
}

$game = Join-Path $Root 'SimCity'
$live = (Get-FileHash -LiteralPath (Join-Path $game 'SimCity\d3d9.dll')).Hash
if ($live -notin @($pair[$Current].runtime, $pair[$Previous].runtime)) {
    throw "实装不在保留清单内 / Unknown installed runtime $live"
}
foreach ($exe in Get-ChildItem -LiteralPath $game -File -Force -Filter '*.exe') {
    if ($exe.Name -notmatch '^(Dawn|Traffic64|Start|Restore)-\d+') { continue }
    $role = @{ Dawn = 'dawn39'; Traffic64 = 'traffic39' }[$Matches[1]]
    if (!$role -or (Get-FileHash -LiteralPath $exe.FullName).Hash -notin @($pair[$Current][$role], $pair[$Previous][$role])) {
        throw "过期程序 / Stale program $($exe.FullName)"
    }
}
$snapshots = @(Get-ChildItem -LiteralPath (Join-Path $game 'test-archive') -Directory -Force -Filter 'switch-*')
if ($snapshots.Count -gt 1) { throw '旧快照未清理 / More than one switch snapshot' }
if ($snapshots.Count) {
    $hash = (Get-FileHash -LiteralPath (Join-Path $snapshots[0].FullName 'd3d9.dll')).Hash
    $other = if ($live -eq $pair[$Current].runtime) { $pair[$Previous].runtime } else { $pair[$Current].runtime }
    if ($hash -ne $other) { throw "过期快照 / Stale snapshot $hash" }
}
"交付核验通过 / Verified $Current -> $Previous | $live"
