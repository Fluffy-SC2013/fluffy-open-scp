param([Parameter(Mandatory=$true)][string]$Snapshot)
$ErrorActionPreference='Stop'
& "$PSScriptRoot/build.ps1" -Snapshot $Snapshot
$root=(Resolve-Path "$PSScriptRoot/../../..").Path
$output=Join-Path $root 'tmp/map-shared-runtime-20261209'
python -B "$PSScriptRoot/make_fixture.py" $Snapshot "$output/captured-image.bin"
if($LASTEXITCODE -ne 0){throw 'Fixture generation failed'}
$vs=& 'C:/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe' -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$vcvars=Join-Path $vs 'VC/Auxiliary/Build/vcvars32.bat'
$batch=@"
@echo off
call "$vcvars" >nul
if errorlevel 1 exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT /I"$output" "$PSScriptRoot/selftest.cpp" /Fe:runtime-selftest.exe /link /BASE:0x50000000 /DYNAMICBASE:NO /NXCOMPAT
if errorlevel 1 exit /b 1
runtime-selftest.exe captured-image.bin
if errorlevel 1 exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT /LD /DOPENSCP_MOCK_DGVOODOO "$PSScriptRoot/proxy_smoke.cpp" /Fe:mock-dgvoodoo.dll /link /DYNAMICBASE /NXCOMPAT
if errorlevel 1 exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT "$PSScriptRoot/proxy_smoke.cpp" /Fe:proxy-smoke.exe
if errorlevel 1 exit /b 1
proxy-smoke.exe "$output/d3d9.dll"
"@
[IO.File]::WriteAllText("$output/verify.cmd",$batch)
Push-Location $output
try { & $env:ComSpec /d /c "$output/verify.cmd"; if($LASTEXITCODE -ne 0){throw 'Native verification failed'} }
finally {Pop-Location}
$env:PYTHONPATH="$root/probes/runtime;$root/tmp/map-native-packaging-20261208/python-deps"
$env:OPENSCP_RUNTIME_SNAPSHOT=$Snapshot
python -B -m unittest test_map_runtime_resolver test_map_runtime_snapshot test_map_runtime_surface test_map_runtime_zoning test_zoning_grid_contract test_zoning_grid_routing test_zoning_grid_queries test_zoning_polygon_raster test_zoning_raster_evidence
if($LASTEXITCODE -ne 0){throw 'Runtime regression suite failed'}
