# Run after publishing the new Windows GPUI directory and its SHA256SUMS.txt.
# -WhatIf checks the hashes without waiting. -WaitForExit never terminates an app.
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)]
    [string]$Keep,
    [switch]$WaitForExit,
    [switch]$DeferBusy
)

$ErrorActionPreference = 'Stop'
$repository = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$target = [IO.Path]::Combine($repository, 'target')
$deliveryPattern = '\AOpenSCP-GPUI-[0-9a-f]{8}(-md-logo)?\z'
if ($Keep -cnotmatch '\AOpenSCP-GPUI-[0-9a-f]{8}\z') {
    throw 'Supply only the completed directory name, e.g. -Keep OpenSCP-GPUI-0123abcd'
}

function Assert-PlainItem([string]$Path, [bool]$Directory) {
    $attributes = [IO.File]::GetAttributes($Path)
    if (($attributes -band [IO.FileAttributes]::ReparsePoint) -or
        ([bool]($attributes -band [IO.FileAttributes]::Directory) -ne $Directory)) {
        throw "Unexpected file type or reparse point at $Path"
    }
}

function Get-DeliverySnapshot([string]$Name) {
    Assert-PlainItem $repository $true
    Assert-PlainItem $target $true
    $root = [IO.Path]::GetFullPath([IO.Path]::Combine($target, $Name))
    if ($Name -cnotmatch $deliveryPattern -or [IO.Path]::GetDirectoryName($root) -cne $target) {
        throw "Unexpected delivery path $root"
    }
    Assert-PlainItem $root $true
    $manifest = Join-Path $root 'SHA256SUMS.txt'
    Assert-PlainItem $manifest $false
    [pscustomobject]@{
        Name = $Name
        Root = $root
        Executable = Join-Path $root 'OpenSCP.exe'
        Manifest = $manifest
        Stamp = [IO.File]::GetLastWriteTimeUtc($manifest)
        Digest = (Get-FileHash -LiteralPath $manifest -Algorithm SHA256).Hash
    }
}

function Assert-DeliveryUnchanged($Delivery) {
    $current = Get-DeliverySnapshot $Delivery.Name
    if ($current.Stamp -ne $Delivery.Stamp -or $current.Digest -ne $Delivery.Digest) {
        throw "Delivery changed during cleanup at $($Delivery.Root)"
    }
}

function Get-VerifiedInventory($Delivery) {
    $root = $Delivery.Root
    $manifest = $Delivery.Manifest
    $hashes = @{}
    foreach ($line in [IO.File]::ReadAllLines($manifest)) {
        if ($line -notmatch '\A([a-f0-9]{64})  (.+)\z' -or $hashes.ContainsKey($Matches[2])) {
            throw "Invalid or duplicate entry in $manifest"
        }
        $hashes[$Matches[2]] = $Matches[1]
    }

    # Mirror package_native_desktop.py. Never use a manifest entry as a filesystem path.
    $resources = Join-Path $root 'resources'
    $atlas = Join-Path $resources 'blend-atlas'
    Assert-PlainItem $resources $true
    Assert-PlainItem $atlas $true
    $catalog = Join-Path $atlas 'catalog.json'
    Assert-PlainItem $catalog $false
    $packs = @(([IO.File]::ReadAllText($catalog) | ConvertFrom-Json).packs.PSObject.Properties.Name)
    if (!$packs.Count -or $hashes.Count -ne (3 + 5 * $packs.Count)) {
        throw "Incomplete or unexpected inventory in $manifest"
    }
    $packDirs = foreach ($pack in $packs) {
        if ($pack -cnotmatch '\A[a-zA-Z0-9_-]+\z') { throw "Unsafe pack name in $catalog" }
        $directory = Join-Path $atlas $pack
        Assert-PlainItem $directory $true
        $directory
    }
    $inventory = @('OpenSCP.exe', 'resources/database_main.s3db', 'resources/blend-atlas/catalog.json')
    foreach ($pack in $packs) {
        foreach ($slot in 1..5) { $inventory += "resources/blend-atlas/$pack/slot$slot.png" }
    }
    $files = foreach ($relative in $inventory) {
        $path = [IO.Path]::GetFullPath([IO.Path]::Combine($root, $relative))
        Assert-PlainItem $path $false
        if (!$hashes.ContainsKey($relative) -or !([IO.FileInfo]::new($path).Length) -or
            (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $hashes[$relative]) {
            throw "Missing or modified delivery file $path"
        }
        $path
    }
    [pscustomobject]@{
        Files = $files
        Directories = @($packDirs) + @($atlas, $resources, (Join-Path $root 'docs'), $root)
    }
}

function Get-DesktopProcess($Delivery) {
    Get-Process -Name OpenSCP -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $Delivery.Executable }
}

$latest = Get-DeliverySnapshot $Keep
$kept = Get-VerifiedInventory $latest
Assert-DeliveryUnchanged $latest
Write-Host "Verified $Keep ($($kept.Files.Count) files)"
# Snapshot only earlier deliveries. Recheck both generations after any wait.
$older = foreach ($item in Get-ChildItem -LiteralPath $target -Directory) {
    if ($item.Name -eq $Keep -or $item.Name -cnotmatch $deliveryPattern) { continue }
    try {
        $candidate = Get-DeliverySnapshot $item.Name
        if ($candidate.Stamp -lt $latest.Stamp) { $candidate }
        else { Write-Warning "Preserved same-age or newer delivery $($item.Name)" }
    } catch {
        Write-Warning "Preserved $($item.Name). $_"
    }
}

$pending = $false
foreach ($old in ($older | Sort-Object { [bool](Get-DesktopProcess $_) })) {
    try {
        $running = @(Get-DesktopProcess $old)
        if ($running.Count -and !$WhatIfPreference) {
            if (!$WaitForExit) {
                $pending = $true
                Write-Warning "Still running. Preserved $($old.Name)"
                continue
            }
            Write-Host "Waiting for $($old.Name) to exit"
            foreach ($process in $running) { $process.WaitForExit() }
            Assert-DeliveryUnchanged $latest
            $kept = Get-VerifiedInventory $latest
        }
        Assert-DeliveryUnchanged $old
        $inventory = Get-VerifiedInventory $old
        if (!$PSCmdlet.ShouldProcess($old.Root, "Retire $($inventory.Files.Count) verified files and empty directories")) {
            continue
        }
        Assert-DeliveryUnchanged $latest
        Assert-DeliveryUnchanged $old
        if (Get-DesktopProcess $old) { throw "Application restarted in $($old.Root)" }
        # Delete the executable first. If Windows has locked it, leave its resources intact.
        foreach ($file in $inventory.Files) { [IO.File]::Delete($file) }
        [IO.File]::Delete($old.Manifest)
        foreach ($directory in $inventory.Directories) {
            if (![IO.Directory]::Exists($directory)) { continue }
            Assert-PlainItem $directory $true
            if (![IO.Directory]::GetFileSystemEntries($directory).Length) {
                [IO.Directory]::Delete($directory, $false)
            }
        }
        Write-Host "Retired $($old.Name)"
        if ([IO.Directory]::Exists($old.Root)) { Write-Warning "Preserved extra content in $($old.Root)" }
    } catch {
        Write-Warning "Stopped cleanup of $($old.Name). $_"
    }
}

if ($pending -and $DeferBusy -and !$WhatIfPreference) {
    $shell = (Get-Process -Id $PID).Path
    $arguments = @('-NoProfile', '-NonInteractive', '-File', ('"' + $PSCommandPath + '"'),
                   '-Keep', $Keep, '-WaitForExit')
    $worker = Start-Process -FilePath $shell -ArgumentList $arguments -WindowStyle Hidden -PassThru
    Write-Host "Deferred cleanup until the old application exits (worker $($worker.Id))"
}
