# Check the Windows Installer database, not just the cabinet contents.
param(
    [Parameter(Mandatory)][string]$Path,
    [switch]$Installed
)
$ErrorActionPreference = 'Stop'
$installer = New-Object -ComObject WindowsInstaller.Installer
$db = $installer.OpenDatabase((Resolve-Path -LiteralPath $Path).Path, 0)
function Get-MsiValues([string]$Table, [string]$Key, [string]$Value) {
    $view = $db.OpenView(('SELECT `{0}`,`{1}` FROM `{2}`' -f $Key, $Value, $Table))
    $null = $view.Execute()
    $result = @{}
    try {
        while ($row = $view.Fetch()) { $result[$row.StringData(1)] = $row.StringData(2) }
    } finally { $null = $view.Close() }
    return $result
}
$props = Get-MsiValues Property Property Value
$versions = Get-MsiValues File File Version
$names = Get-MsiValues File File FileName
$links = Get-MsiValues Shortcut Shortcut Target
if ($props.UpgradeCode -ne '{CF29E33E-C71E-5637-A757-79C582796548}' -or
    $props.REINSTALLMODE -ne 'amus' -or !$props.ProductVersion) {
    throw 'Missing OpenSCP upgrade or replacement policy'
}
$binaries = @{AppExe = 'fluffy-open-scp.exe'; CliExe = 'openscp-build.exe'}
foreach ($id in $binaries.Keys) {
    if ($versions[$id] -ne $props.ProductVersion -or
        ($names[$id] -split '\|')[-1] -ne $binaries[$id]) {
        throw "Missing or incorrect MSI file version or name for $id"
    }
}
foreach ($id in 'DesktopShortcut', 'StartMenuShortcut') {
    if ($links[$id] -ne '[INSTALLDIR]fluffy-open-scp.exe') { throw "Unexpected shortcut $id" }
}
Write-Output "Verified OpenSCP MSI $($props.ProductVersion) $($props.ProductCode)"
# The same ProductCode opens in maintenance mode, where unchanged components
# have no install action. Check those files on disk instead.
$present = $installer.ProductState($props.ProductCode) -eq 5
if ($Installed -and !$present) { throw "MSI $($props.ProductCode) is not installed" }
if (!$present) {
    # Ask Windows Installer to plan the upgrade only. Never execute the install sequence.
    $installer.UILevel = 2
    $plan = $installer.OpenPackage((Resolve-Path -LiteralPath $Path).Path, 0)
    foreach ($action in 'FindRelatedProducts', 'AppSearch', 'CostInitialize', 'FileCost', 'CostFinalize', 'MigrateFeatureStates') {
        $result = $plan.DoAction($action)
        if ($result -eq 0 -and $action -in 'FindRelatedProducts', 'AppSearch', 'MigrateFeatureStates') { continue }
        if ($result -ne 1) { throw "MSI planning failed at $action ($result)" }
    }
    foreach ($condition in '&MainProgram=3', '$App=3', '$Cli=3', '$DesktopLink=3', '$MenuLink=3') {
        if ($plan.EvaluateCondition($condition) -ne 1) { throw "MSI did not select $condition" }
    }
    Write-Output "Verified planned files and shortcuts in $($plan.TargetPath('INSTALLDIR'))"
    return
}

$location = $installer.ProductInfo($props.ProductCode, 'InstallLocation')
if (!$location) { throw 'Missing installed product location' }
foreach ($name in $binaries.Values) {
    $file = Get-Item -LiteralPath (Join-Path $location $name)
    if ($file.VersionInfo.FileVersion -ne $props.ProductVersion) { throw "Wrong installed version for $name" }
}
$shell = New-Object -ComObject WScript.Shell
foreach ($shortcut in @(
    (Join-Path ([Environment]::GetFolderPath('CommonDesktopDirectory')) 'OpenSCP.lnk'),
    (Join-Path ([Environment]::GetFolderPath('CommonPrograms')) 'OpenSCP\OpenSCP.lnk')
)) {
    if (!(Test-Path -LiteralPath $shortcut -PathType Leaf) -or
        $shell.CreateShortcut($shortcut).TargetPath -ne (Join-Path $location $binaries.AppExe)) {
        throw "Missing or invalid shortcut $shortcut"
    }
}
Write-Output "Verified installed executables and shortcuts under $location"
