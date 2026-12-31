#requires -Version 7.0
# Check a packaged EA97 launcher offline. No game or Dawn process is started.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Launcher,
    [Parameter(Mandatory)][string]$Original,
    [Parameter(Mandatory)][string]$Switched
)
$ErrorActionPreference = 'Stop'
$assembly = [Reflection.Assembly]::Load([IO.File]::ReadAllBytes($Launcher))
$verify = $assembly.GetType('Launch48').GetMethod('VerifyMapConfig', [Reflection.BindingFlags]'Static,NonPublic')
if (!$verify) { throw 'Missing map configuration validator' }
foreach ($path in $Original, $Switched) {
    $verify.Invoke($null, [object[]]@([string]$path))
}
$before = [IO.File]::ReadAllText($Original)
$after = [IO.File]::ReadAllText($Switched)
if ($before -ceq $after -or ($before -creplace 'environment=0x[0-9a-f]{8}', '') -cne
                            ($after -creplace 'environment=0x[0-9a-f]{8}', '')) {
    throw 'Expected only the map environment to change'
}
$candidate = Join-Path $env:TMP ("map-config-" + [guid]::NewGuid().ToString('N') + ".ini")
try {
    $invalid = @(
        $after.Replace('backend=system','backend=other.dll')
        $after.Replace('log=', 'log=altered-')
        $after.Replace('width=8192','width=4096')
        ($after -creplace 'environment=0x[0-9a-f]{8}', 'environment=0x00000000')
        ($after -creplace 'environment=0x[0-9a-f]{8}', 'environment=0x1234567G')
        ($after + "[other]"+[Environment]::NewLine)
        ($after + $after)
    )
    foreach ($item in $invalid) {
        [IO.File]::WriteAllText($candidate, $item)
        try { $verify.Invoke($null, [object[]]@([string]$candidate)) }
        catch {
            if ($_.Exception.GetBaseException() -is [IO.IOException]) { continue }
            throw
        }
        throw 'Unexpected map configuration accepted'
    }
} finally {
    if (Test-Path -LiteralPath $candidate) { Remove-Item -LiteralPath $candidate }
}
"PASS original, switched and $($invalid.Count) invalid map configurations"
