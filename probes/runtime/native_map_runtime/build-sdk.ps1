param([Parameter(Mandatory=$true)][string]$Bridge,[Parameter(Mandatory=$true)][string]$RecipeDirectory,[string]$FixtureRoot,[switch]$DrawTest,
      [string]$EaImage,[string[]]$SavePair,[string]$TrafficWorker,[string]$VulkanBridge64,[switch]$Scene74,[switch]$Scene77,[switch]$Scene78,[switch]$Scene80,[switch]$Scene81,[switch]$Scene82,[switch]$Scene83,[switch]$Scene84,[string]$CaptureEncoder)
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
$graphicsHeader=''
if($CaptureEncoder){$Scene84=$true}
if($Scene84){$Scene83=$true}
if($Scene83){$Scene82=$true}
if($Scene82){$Scene81=$true}
if($Scene81){$Scene80=$true}
if($Scene80){$Scene78=$true}
if($Scene78){$Scene77=$true}
if($Scene77){$Scene74=$true}
if($Scene74 -and !$VulkanBridge64){throw 'Scene74 requires VulkanBridge64'}
$graphicsExe=if($Scene84){'Skyline84.exe'}elseif($Scene83){'Skyline83.exe'}elseif($Scene82){'Skyline82.exe'}elseif($Scene81){'Skyline81.exe'}elseif($Scene80){'Skyline80.exe'}elseif($Scene78){'Skyline78.exe'}elseif($Scene77){'Skyline77.exe'}elseif($Scene74){'Skyline74.exe'}else{'Skyline64.exe'}
if($VulkanBridge64){
    # The x86 CL flags may include a Traffic64 pairing header. The compute
    # worker has no simulation duties and links only the x64 Vulkan entry points.
    $lib64=(Resolve-Path -LiteralPath $VulkanBridge64).Path
    $vc64=Join-Path $vs 'VC/Auxiliary/Build/vcvars64.bat'
    $compile64=@"
@echo off
set "CL="
set "_CL_="
call "$vc64" >nul
if errorlevel 1 exit /b 1
cl /nologo /O2 /MT /W4 /WX /EHsc /std:c++17 "$PSScriptRoot/sdk_vulkan_worker.cpp" "$lib64" ws2_32.lib userenv.lib bcrypt.lib ntdll.lib advapi32.lib kernel32.lib user32.lib /Fe:$graphicsExe /link /DYNAMICBASE /NXCOMPAT /OPT:REF
"@
    [IO.File]::WriteAllText("$output/skyline64.cmd",$compile64)
    Push-Location $output
    try{
        & $env:ComSpec /d /c skyline64.cmd
        if($LASTEXITCODE){throw 'Skyline64 build failed'}
        $workerHash=(Get-FileHash -LiteralPath $graphicsExe).Hash.ToLowerInvariant()
        $pair=@"
#if !defined(OPENSCP_SKYLINE_VULKAN) || !defined(OPENSCP_SKYLINE_FENCE)
#error Skyline64 builds require Vulkan and fence protection
#endif
#if defined(OPENSCP_SKYLINE_ISOLATE) == defined(OPENSCP_SKYLINE_UNIFIED)
#error Select exactly one Skyline64 policy: stock opt-in or unified city admission
#endif
#define OPENSCP_SKYLINE_WORKER64 "$workerHash"
"@
        if($Scene74){$pair+="`r`n#define OPENSCP_SCENE74 1`r`n"}
        if($Scene77){$pair+="`r`n#define OPENSCP_SCENE77 1`r`n"}
        if($Scene78){$pair+="`r`n#define OPENSCP_SCENE78 1`r`n"}
        if($Scene80){$pair+="`r`n#define OPENSCP_SCENE80 1`r`n"}
        if($Scene81){$pair+="`r`n#define OPENSCP_SCENE81 1`r`n"}
        if($Scene82){$pair+="`r`n#define OPENSCP_SCENE82 1`r`n"}
        if($Scene83){$pair+="`r`n#define OPENSCP_SCENE83 1`r`n"}
        if($Scene84){$pair+="`r`n#define OPENSCP_SCENE84 1`r`n"}
        if($CaptureEncoder){
            $encoder=(Resolve-Path -LiteralPath $CaptureEncoder).Path
            $digest=(Get-FileHash -LiteralPath $encoder).Hash.ToLowerInvariant()
            $codec="#define OPENSCP_CAPTURE_CODEC LR`"($encoder)`"`r`n#define OPENSCP_CAPTURE_CODEC_HASH `"$digest`""
            [IO.File]::WriteAllText("$output/codec.h",$codec)
            $capture=@"
@echo off
set "CL="
set "_CL_="
call "$vc64" >nul
if errorlevel 1 exit /b 1
cl /nologo /utf-8 /std:c++17 /EHsc /W4 /WX /O2 /MT /FI"$output/codec.h" "$PSScriptRoot/sdk_capture_worker.cpp" /Fe:Capture86.exe /link /DYNAMICBASE /NXCOMPAT
"@
            [IO.File]::WriteAllText("$output/capture.cmd",$capture)
            & ./capture.cmd
            if($LASTEXITCODE){throw 'Capture86 build failed'}
            $captureHash=(Get-FileHash ./Capture86.exe).Hash.ToLowerInvariant()
            $pair+="`r`n#define OPENSCP_CAPTURE86 `"$captureHash`"`r`n"
        }
        [IO.File]::WriteAllText("$output/skyline-pair.h",$pair)
        $graphicsHeader='/FI"'+$output.FullName+'\skyline-pair.h"'
        Get-FileHash -Algorithm SHA256 $graphicsExe
    }finally{Pop-Location}
}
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
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT /LD /DOPENSCP_SDK_PRELOAD $pairHeader $graphicsHeader /I"$include" "$PSScriptRoot/runtime.cpp" "$PSScriptRoot/proxy.cpp" "$bridgePath" ws2_32.lib userenv.lib bcrypt.lib ntdll.lib advapi32.lib kernel32.lib /link /DEF:"$PSScriptRoot/proxy.def" /OUT:d3d9.dll /DYNAMICBASE /NXCOMPAT /MAP:sdk.map
if not "%errorlevel%"=="0" exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT "$PSScriptRoot/proxy_smoke.cpp" /Fe:proxy-smoke.exe
if not "%errorlevel%"=="0" exit /b 1
proxy-smoke.exe "$output\d3d9.dll"
if not "%errorlevel%"=="0" exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT /DOPENSCP_SDK_PRELOAD $pairHeader $graphicsHeader /I"$include" "$PSScriptRoot/sdk_test.cpp" "$bridgePath" ws2_32.lib userenv.lib bcrypt.lib ntdll.lib advapi32.lib kernel32.lib /Fe:sdk-test.exe /link /BASE:0x20000000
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
            if($LASTEXITCODE){throw 'EA49 worker handoff or fallback failed'}
            $auditPath="$env:LOCALAPPDATA/OpenSCP/Audit49"
        } finally { $env:LOCALAPPDATA=$originalAppData }
        python "$PSScriptRoot/check_ea40_audit.py" $auditPath
        if($LASTEXITCODE){throw 'EA49 task ledger mismatch'}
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
        if($VulkanBridge64){
            [IO.File]::Copy("$output/$graphicsExe","$draw/$graphicsExe",$true)
            if((Get-FileHash -LiteralPath "$draw/$graphicsExe").Hash -ne $workerHash){throw 'Skyline64 test copy mismatch'}
        }
        $testBatch=@"
@echo off
call "$vcvars" >nul
if not "%errorlevel%"=="0" exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT /DOPENSCP_SDK_PRELOAD $graphicsHeader "$PSScriptRoot/sdk_draw_test.cpp" "$bridgePath" ws2_32.lib userenv.lib bcrypt.lib ntdll.lib advapi32.lib kernel32.lib user32.lib d3d9.lib /Fe:draw-test.exe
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
