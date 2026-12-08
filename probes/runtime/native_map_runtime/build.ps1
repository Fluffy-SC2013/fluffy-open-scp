param([Parameter(Mandatory=$true)][string]$Snapshot)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot/../../..").Path
$output=Join-Path $root 'tmp/map-shared-runtime-20261209'
New-Item -ItemType Directory -Force -Path $output | Out-Null
$env:TMP=$output
$env:TEMP=$output
python -B "$PSScriptRoot/generate_recipe.py" $Snapshot "$output/recipe.h"
if($LASTEXITCODE -ne 0){throw 'Recipe generation failed'}
$vswhere='C:/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe'
$vs=& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if(!$vs){throw 'x86 MSVC tools unavailable'}
$vcvars=Join-Path $vs 'VC/Auxiliary/Build/vcvars32.bat'
$batch=@"
@echo off
call "$vcvars" >nul
if errorlevel 1 exit /b 1
cl /nologo /std:c++17 /EHsc /W4 /WX /O2 /MT /LD /I"$output" "$PSScriptRoot/runtime.cpp" "$PSScriptRoot/proxy.cpp" /link /DEF:"$PSScriptRoot/proxy.def" /OUT:"$output/d3d9.dll" /DYNAMICBASE /NXCOMPAT
"@
$batchPath=Join-Path $output 'build.cmd'
[IO.File]::WriteAllText($batchPath,$batch)
Push-Location $output
try { & $env:ComSpec /d /c $batchPath; if($LASTEXITCODE -ne 0){throw 'Native runtime build failed'} }
finally {Pop-Location}
Get-FileHash -Algorithm SHA256 "$output/d3d9.dll"
