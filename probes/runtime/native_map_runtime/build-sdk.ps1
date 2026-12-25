param([Parameter(Mandatory=$true)][string]$Bridge,[Parameter(Mandatory=$true)][string]$RecipeDirectory,[string]$FixtureRoot,[switch]$DrawTest,
      [string]$EaImage,[string[]]$SavePair,[string]$TrafficWorker)
$ErrorActionPreference='Stop'
if($EaImage){
    if(!$FixtureRoot -or $SavePair.Count -ne 2 -or !$env:OPENSCP_MATERIAL_FIXTURE){
        throw 'EA batch requires FixtureRoot, two saves and OPENSCP_MATERIAL_FIXTURE'
    }
    $FixtureRoot=(Resolve-Path -LiteralPath $FixtureRoot).Path
    $EaImage=(Resolve-Path -LiteralPath $EaImage).Path
    $SavePair=@($SavePair | ForEach-Object {(Resolve-Path -LiteralPath $_).Path})
    if($SavePair[0] -eq $SavePair[1]){throw 'Expected two distinct saves'}
    $env:OPENSCP_MATERIAL_FIXTURE=(Resolve-Path -LiteralPath $env:OPENSCP_MATERIAL_FIXTURE).Path
    $DrawTest=$true
}
$root=(Resolve-Path "$PSScriptRoot/../../..").Path
$output=New-Item -ItemType Directory -Force (Join-Path $root ("tmp/sdk-x86-"+(Get-Date -Format yyyyMMdd)))
$env:TMP=$env:TEMP=$output.FullName
$bridgePath=(Resolve-Path $Bridge).Path
$include=(Resolve-Path $RecipeDirectory).Path
if(!(Test-Path "$include/recipe.h")){throw 'Missing verified map recipe'}
$vswhere='C:/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe'
$vs=& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if(!$vs){throw 'x86 MSVC tools unavailable'}
$vcvars=Join-Path $vs 'VC/Auxiliary/Build/vcvars32.bat'
$pairHeader=''
if($TrafficWorker){
    $TrafficWorker=(Resolve-Path -LiteralPath $TrafficWorker).Path
    $digest=(Get-FileHash -LiteralPath $TrafficWorker).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText("$output/traffic-pair.h",('#define OPENSCP_TRAFFIC64 "'+$digest+'"'))
    $pairHeader='/FI"'+$output.FullName+'\traffic-pair.h"'
}
$batch=@"
@echo off
call "$vcvars" >nul
if not "%errorlevel%"=="0" exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT /LD /DOPENSCP_SDK_PRELOAD $pairHeader /I"$include" "$PSScriptRoot/runtime.cpp" "$PSScriptRoot/proxy.cpp" "$bridgePath" ws2_32.lib userenv.lib bcrypt.lib ntdll.lib advapi32.lib kernel32.lib /link /DEF:"$PSScriptRoot/proxy.def" /OUT:d3d9.dll /DYNAMICBASE /NXCOMPAT /MAP:sdk.map
if not "%errorlevel%"=="0" exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT "$PSScriptRoot/proxy_smoke.cpp" /Fe:proxy-smoke.exe
if not "%errorlevel%"=="0" exit /b 1
proxy-smoke.exe "$output\d3d9.dll"
if not "%errorlevel%"=="0" exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT /DOPENSCP_SDK_PRELOAD $pairHeader /I"$include" "$PSScriptRoot/sdk_test.cpp" "$bridgePath" ws2_32.lib userenv.lib bcrypt.lib ntdll.lib advapi32.lib kernel32.lib /Fe:sdk-test.exe /link /BASE:0x20000000
if not "%errorlevel%"=="0" exit /b 1
sdk-test.exe
if not "%errorlevel%"=="0" exit /b 1
set "LOCALAPPDATA=$output"
sdk-test.exe --mesh-test write
if not "%errorlevel%"=="0" exit /b 1
sdk-test.exe --mesh-test read
if not "%errorlevel%"=="0" exit /b 1
echo PASS SDK30 cross-process geometry and save isolation
"@
$batchPath=Join-Path $output 'sdk.cmd'
[IO.File]::WriteAllText($batchPath,$batch)
Push-Location $output
try {
    & $env:ComSpec /d /c $batchPath
    if($LASTEXITCODE -ne 0){throw 'Build or independent proxy test failed'}
    if(!(Select-String -Path sdk.map -SimpleMatch '_openscp_sdk_preload')){throw 'Missing SDK bridge'}
    if($TrafficWorker){
        $originalAppData=$env:LOCALAPPDATA
        try {
            $env:LOCALAPPDATA=Join-Path $output ("replay-"+[guid]::NewGuid().ToString('N'))
            & ./sdk-test.exe --ea39-test $TrafficWorker
            if($LASTEXITCODE){throw 'EA41 worker handoff or fallback failed'}
            $auditPath="$env:LOCALAPPDATA/OpenSCP/Audit41"
        } finally { $env:LOCALAPPDATA=$originalAppData }
        python "$PSScriptRoot/check_ea40_audit.py" $auditPath
        if($LASTEXITCODE){throw 'EA41 task ledger mismatch'}
    }
    if($EaImage){
        # Detached PE reference and read-only files only. Never run SimCity.
        $priorLane=$env:OPENSCP_LANE_BALANCE
        $priorMesh=$env:OPENSCP_MESH_TEST_ROOT
        try {
            $env:OPENSCP_MESH_TEST_ROOT=(New-Item -Type Directory -Force "$output/save-replay").FullName
            & ./sdk-test.exe --save-switch @SavePair
            if($LASTEXITCODE){throw "Save isolation failed $LASTEXITCODE"}
            foreach($name in 'SimCity_Game.package','SimCityDataEP1.package'){
                & ./sdk-test.exe --package-replay "$FixtureRoot/SimCityData/$name"
                if($LASTEXITCODE){throw "Package replay failed $name $LASTEXITCODE"}
            }
            foreach($mode in 'normal','stock','mismatch','disabled'){
                $env:OPENSCP_LANE_BALANCE=if($mode -eq 'disabled'){'0'}else{'1'}
                $options=@()
                if($mode -in 'stock','mismatch'){$options+=@($mode)}
                & ./sdk-test.exe $FixtureRoot $EaImage @options
                if($LASTEXITCODE){throw "EA replay failed $mode $LASTEXITCODE"}
            }
        } finally {
            $env:OPENSCP_LANE_BALANCE=$priorLane
            $env:OPENSCP_MESH_TEST_ROOT=$priorMesh
        }
    } elseif($FixtureRoot){
        & ./sdk-test.exe (Resolve-Path $FixtureRoot).Path
        if($LASTEXITCODE -ne 0){throw "Offline retail fixture failed $LASTEXITCODE"}
    }
    if($DrawTest){
        # Keep the standalone device test away from the proxy DLL.
        $draw=New-Item -ItemType Directory -Force (Join-Path $output 'draw-test')
        if(Test-Path "$draw/d3d9.dll"){throw 'Unexpected local D3D9 provider'}
        $testBatch=@"
@echo off
call "$vcvars" >nul
if not "%errorlevel%"=="0" exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT /DOPENSCP_SDK_PRELOAD "$PSScriptRoot/sdk_draw_test.cpp" "$bridgePath" ws2_32.lib userenv.lib bcrypt.lib ntdll.lib advapi32.lib kernel32.lib user32.lib d3d9.lib /Fe:draw-test.exe
if not "%errorlevel%"=="0" exit /b 1
draw-test.exe
"@
        [IO.File]::WriteAllText("$draw/test.cmd",$testBatch)
        Push-Location $draw
        try {
            & $env:ComSpec /d /c test.cmd
            if($LASTEXITCODE){throw 'D3D9 submission test failed'}
            if($EaImage){
                # Fresh executable paths exercise the first-run compatibility table.
                foreach($i in 1..3){
                    $fresh=Join-Path $draw ("draw-"+[guid]::NewGuid().ToString('N')+".exe")
                    [IO.File]::Copy("$draw/draw-test.exe",$fresh)
                    try {
                        & $fresh
                        if($LASTEXITCODE){throw "Cold device replay $i failed $LASTEXITCODE"}
                    } finally { Remove-Item -LiteralPath $fresh }
                }
            }
        } finally {Pop-Location}
    }
    Get-FileHash -Algorithm SHA256 d3d9.dll
} finally {Pop-Location}
