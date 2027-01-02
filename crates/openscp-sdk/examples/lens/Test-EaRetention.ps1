#requires -Version 7.0
# Read-only release check for the local Dawn kits. Never start an EXE or switch a runtime.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Current,
    [Parameter(Mandatory)][string]$Previous,
    [string]$Root = 'D:\real-ea',
    [string]$MapUiLauncher
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'EaDeliveryAccess.ps1')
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
    $names = @('runtime', 'dawn39', 'traffic39')
    if ('skyline64' -cin $assembly.GetManifestResourceNames()) { $names += 'skyline64' }
    if ('capture86' -cin $assembly.GetManifestResourceNames()) { $names += 'capture86' }
    if ('scene73' -cin $assembly.GetManifestResourceNames()) { $names += 'scene73' }
    foreach ($name in $names) {
        $stream = $assembly.GetManifestResourceStream($name)
        if (!$stream) { throw "缺少内置文件 / Missing resource $name in $Exe" }
        try { $bundle[$name] = (Get-FileHash -InputStream $stream -Algorithm SHA256).Hash }
        finally { $stream.Dispose() }
    }
    return $bundle
}

function Get-EaGraphicsImage([string]$kitName) {
    if ($kitName -eq '116-EA') { return 'Skyline116.exe' }
    if ($kitName -in '109-EA','110-EA','111-EA','112-EA','113-EA','114-EA','115-EA') { return 'Skyline109.exe' }
    if ($kitName -in '107-EA','108-EA') { return 'Skyline107.exe' }
    if ($kitName -in '84-EA','85-EA','86-EA','87-EA','88-EA','89-EA','90-EA','91-EA','92-EA','93-EA','94-EA','95-EA','96-EA','97-EA','98-EA','99-EA','100-EA','101-EA','102-EA','103-EA','104-EA','105-EA','106-EA') { return 'Skyline84.exe' }
    if ($kitName -eq '83-EA') { return 'Skyline83.exe' }
    if ($kitName -eq '82-EA') { return 'Skyline82.exe' }
    if ($kitName -eq '81-EA') { return 'Skyline81.exe' }
    if ($kitName -eq '80-EA') { return 'Skyline80.exe' }
    if ($kitName -in '78-EA','79-EA') { return 'Skyline78.exe' }
    if ($kitName -eq '77-EA') { return 'Skyline77.exe' }
    if ($kitName -in '74-EA','75-EA','76-EA') { return 'Skyline74.exe' }
    return 'Skyline64.exe'
}

function Assert-EaGraphicsPair([string]$kitName, [hashtable]$bundle, [string[]]$build,
                               [string]$live, [string]$workerHash) {
    $image = Get-EaGraphicsImage $kitName
    $pattern = [regex]::Escape($image)
    $graphics = @($build -match "\s$pattern$")
    if ($bundle.skyline64 -or $graphics.Count -or ($build -match '\bWORKER64\b')) {
        if (!$bundle.skyline64 -or $graphics.Count -ne 1 -or
            $graphics[0] -notmatch "^$($bundle.skyline64)\s+$pattern$") {
            throw "图形程序配对失败 / Invalid embedded graphics worker $kitName"
        }
        if ($live -eq $bundle.runtime -and $workerHash -ne $bundle.skyline64) {
            throw "缺少当前图形程序 / Missing active graphics worker $kitName"
        }
    }
}

$pair = @{}
foreach ($kit in $kits) {
    [OpenScp.EaDelivery]::CheckLabel($kit.FullName)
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
        [OpenScp.EaDelivery]::CheckLabel($exe.FullName)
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
foreach ($part in @($rollback.Keys) + @($pair[$Previous].Keys) | Sort-Object -Unique) {
    if ($rollback[$part] -ne $pair[$Previous][$part]) { throw "回退不匹配 / Rollback mismatch $part" }
}

$game = Join-Path $Root 'SimCity'
foreach ($dir in $game, "$game/SimCity", "$game/.scp", "$game/data/config", "$game/test-archive") {
    $path = (Get-Item -LiteralPath $dir -Force).FullName
    [OpenScp.EaDelivery]::CheckDirectory($path, $dir -eq "$game/test-archive")
}
foreach ($file in 'SimCity/d3d9.dll', '.scp/installed.json', '.scp/manifest.json', 'data/config/settings.json') {
    $item = Get-Item -LiteralPath (Join-Path $game $file) -Force
    if ($item.IsReadOnly) { throw "切换文件只读 / Read-only switch file $($item.FullName)" }
}
$live = (Get-FileHash -LiteralPath (Join-Path $game 'SimCity\d3d9.dll')).Hash
if ($live -notin @($pair[$Current].runtime, $pair[$Previous].runtime)) {
    throw "实装不在保留清单内 / Unknown installed runtime $live"
}
# The launcher extracts the graphics worker next to the game on first
# activation. An older rollback can leave that exact, unused file in place.
$workerPath = Join-Path $game 'SimCity\Skyline64.exe'
$workerHash = $null
if (Test-Path -LiteralPath $workerPath) {
    [OpenScp.EaDelivery]::CheckLabel($workerPath)
    $workerHash = (Get-FileHash -LiteralPath $workerPath).Hash
    if ($workerHash -notin @($pair[$Current].skyline64, $pair[$Previous].skyline64)) {
        throw "图形程序版本不匹配 / Unknown graphics worker $workerPath"
    }
}
# The separately delivered MapUI launcher can still be running on the
# previous runtime. Require an explicit, checksummed source and all four
# matching resources. Its Dawn cannot satisfy either standard kit.
$mapUiDawn = $null
if ($MapUiLauncher) {
    $source = Get-Item -LiteralPath $MapUiLauncher
    $expected = "Start-$Previous-MapUI.exe"
    $digest = (Get-FileHash -LiteralPath $source.FullName).Hash
    $sums = Get-Content -LiteralPath (Join-Path $source.DirectoryName 'SHA256SUMS.txt')
    if ($source.Name -ne $expected -or "$digest  $expected" -notin $sums) {
        throw "地图界面启动器校验失败 / Invalid MapUI launcher $MapUiLauncher"
    }
    $ui = Read-EaBundle $source.FullName
    foreach ($part in 'runtime', 'traffic39', 'skyline64', 'capture86') {
        if (!$ui[$part] -or $ui[$part] -ne $pair[$Previous][$part]) {
            throw "地图界面组件不匹配 / Unpaired MapUI component $part"
        }
    }
    $mapUiDawn = "Dawn-$Previous-MapUI.exe"
}
$installed = @{}
foreach ($exe in Get-ChildItem -LiteralPath $game -File -Force -Filter '*.exe') {
    if ($exe.Name -notmatch '^(Dawn|Traffic64|Start|Restore)-\d+') { continue }
    $role = @{ Dawn = 'dawn39'; Traffic64 = 'traffic39' }[$Matches[1]]
    [OpenScp.EaDelivery]::CheckLabel($exe.FullName)
    $hash = (Get-FileHash -LiteralPath $exe.FullName).Hash
    if ($exe.Name -eq $mapUiDawn) {
        if ($hash -ne $ui.dawn39) { throw "地图界面程序不匹配 / Unpaired MapUI Dawn $mapUiDawn" }
        $installed[$exe.Name] = $hash
        continue
    }
    if (!$role -or $hash -notin @($pair[$Current][$role], $pair[$Previous][$role])) {
        throw "过期程序 / Stale program $($exe.FullName)"
    }
    $installed[$exe.Name] = $hash
}
if ($mapUiDawn -and !$installed.ContainsKey($mapUiDawn)) {
    throw "缺少地图界面程序 / Missing MapUI Dawn $mapUiDawn"
}
# An empty game directory used to pass the stale-program check. Require the
# actual named files from both builds, even if a launcher's payload is complete.
foreach ($kit in $kits) {
    $build = Get-Content -LiteralPath (Join-Path $kit.FullName 'BUILD.txt')
    if ($kit.Name -eq '73-EA' -or $pair[$kit.Name].scene73) {
        $scene = Join-Path $game 'SimCity/Scene73.exe'
        [OpenScp.EaDelivery]::CheckLabel($scene)
        $hash = (Get-FileHash -LiteralPath $scene).Hash
        if ($hash -ne $pair[$kit.Name].scene73 -or @($build -match "^$hash\s+Scene73\.exe$").Count -ne 1) {
            throw "场景程序配对失败 / Invalid scene companion $scene"
        }
    }
    $graphicsHash = $workerHash
    if ($kit.Name -in '86-EA','87-EA','88-EA','89-EA','90-EA','91-EA','92-EA','93-EA','94-EA','95-EA','96-EA','97-EA','98-EA','99-EA','100-EA','101-EA','102-EA','103-EA','104-EA','105-EA','106-EA' -or $pair[$kit.Name].capture86) {
        $captureImage = if ($kit.Name -eq '116-EA') { 'Capture116.exe' } else { 'Capture86.exe' }
        $sink = Join-Path $game "SimCity/$captureImage"
        [OpenScp.EaDelivery]::CheckLabel($sink)
        $hash = (Get-FileHash -LiteralPath $sink).Hash
        if ($hash -ne $pair[$kit.Name].capture86 -or @($build -match "^$hash\s+$([regex]::Escape($captureImage))$").Count -ne 1) {
            throw "录制程序配对失败 / Capture worker mismatch $sink"
        }
        $codec = @($build -match '^[A-Fa-f0-9]{64}  [A-Za-z]:[\\/].*[\\/]ffmpeg\.exe$')
        if ($codec.Count -ne 1 -or (Get-FileHash -LiteralPath $codec[0].Substring(66)).Hash -ne $codec[0].Substring(0,64)) {
            throw '录像编码器配对失败 / Video encoder mismatch'
        }
    }
    $image = Get-EaGraphicsImage $kit.Name
    if ($image -ne 'Skyline64.exe') {
        $graphicsPath = Join-Path $game "SimCity/$image"
        [OpenScp.EaDelivery]::CheckLabel($graphicsPath)
        $graphicsHash = (Get-FileHash -LiteralPath $graphicsPath).Hash
        if ($graphicsHash -ne $pair[$kit.Name].skyline64) { throw "图形程序配对失败 / Invalid worker $graphicsPath" }
    } elseif ($kit.Name -eq '73-EA' -and $workerHash -ne $pair[$kit.Name].skyline64) {
        throw "图形程序配对失败 / Invalid worker $workerPath"
    }
    Assert-EaGraphicsPair $kit.Name $pair[$kit.Name] $build $live $graphicsHash
    foreach ($part in 'dawn39', 'traffic39') {
        $digest = $pair[$kit.Name][$part]
        $prefix = if ($part -eq 'dawn39') { 'Dawn' } else { 'Traffic64' }
        $names = @(foreach ($line in $build) {
            if ($line -match "^$digest\s+(?:.*[\\/])?($prefix-\d+[\w-]*\.exe)$") { $Matches[1] }
        })
        if ($names.Count -ne 1 -or $installed[$names[0]] -ne $digest) {
            throw "缺少配套程序 / Missing companion $($kit.Name) $prefix $names"
        }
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
