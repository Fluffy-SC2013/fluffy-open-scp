param([Parameter(Mandatory=$true)][string]$GameData)
$ErrorActionPreference='Stop'
$project=(Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location $project
try {
    $checks=Join-Path $project 'tmp/audio-infrastructure-checks'
    New-Item -ItemType Directory -Path $checks -Force|Out-Null
    cargo test -p fluffy-open-scp --lib --no-run --message-format=json > (Join-Path $checks 'build.jsonl')
    if($LASTEXITCODE -ne 0){throw 'Audio backend test build failed'}
    $artifacts=Get-Content -LiteralPath (Join-Path $checks 'build.jsonl')|ForEach-Object {ConvertFrom-Json $_}|Where-Object {$_.reason -eq 'compiler-artifact' -and $_.target.name -eq 'fluffy_open_scp_lib' -and $_.executable}
    $testExe=($artifacts|Select-Object -Last 1).executable
    if(!$testExe){throw 'Cargo did not report a test executable'}
    $copy=Join-Path $checks 'audio-tests.exe'
    Copy-Item -LiteralPath $testExe -Destination $copy -Force
    $manifest=Join-Path $checks 'audio-tests.manifest'
    @'
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
 <assemblyIdentity version="1.0.0.0" processorArchitecture="amd64" name="OpenSCP.Audio.Tests" type="win32"/>
 <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="amd64" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
</assembly>
'@ | Set-Content -LiteralPath $manifest -Encoding utf8
    $sdk=Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
    $mt=Get-ChildItem -LiteralPath $sdk -Directory|Sort-Object Name -Descending|ForEach-Object {Join-Path $_.FullName 'x64/mt.exe'}|Where-Object {Test-Path -LiteralPath $_}|Select-Object -First 1
    if(!$mt){throw 'Windows SDK mt.exe is needed for the test-copy Common Controls manifest'}
    & $mt -nologo -manifest $manifest "-outputresource:$copy;#1"
    if($LASTEXITCODE -ne 0){throw 'Test-copy manifest embedding failed'}
    $previousTemp=$env:TEMP;$previousTmp=$env:TMP;$previousData=$env:OPEN_SCP_AUDIO_GAME_DATA
    try {
        $env:TEMP=$checks;$env:TMP=$checks;$env:OPEN_SCP_AUDIO_GAME_DATA=(Resolve-Path -LiteralPath $GameData).Path
        & $copy 'audio_native::tests' --ignored --nocapture
        if($LASTEXITCODE -ne 0){throw 'Audio infrastructure integration tests failed'}
        foreach($filter in @('package_service::tests::lot_document_extracts_editor_references_and_preserves_unknowns','package_service::tests::media_','media_tools::tests')) {
            & $copy $filter --nocapture
            if($LASTEXITCODE -ne 0){throw "Existing media/source regression failed: $filter"}
        }
    } finally {$env:TEMP=$previousTemp;$env:TMP=$previousTmp;$env:OPEN_SCP_AUDIO_GAME_DATA=$previousData}
} finally {Pop-Location}
