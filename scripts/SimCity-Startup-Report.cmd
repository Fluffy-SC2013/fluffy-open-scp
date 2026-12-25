@echo off
setlocal DisableDelayedExpansion
set "SC_DIAG_DIR=%~dp0"
echo SimCity startup report - read only. No game launch or upload.
powershell.exe -NoProfile -NonInteractive -Command ^
  "$root=$env:SC_DIAG_DIR; $exe=Join-Path $root 'SimCity.exe';" ^
  "foreach($name in 'SimCity.exe','d3d9.dll','OpenSCP-d3d9-backend.dll','OpenSCP-map-runtime.ini') {" ^
  " $file=Join-Path $root $name; if(!(Test-Path -LiteralPath $file -PathType Leaf)){if($name -ne 'OpenSCP-d3d9-backend.dll'){Write-Output ($name+' missing')};continue};" ^
  " try{$sha=[Security.Cryptography.SHA256]::Create();$stream=[IO.File]::OpenRead($file);try{$hash=[BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','')}finally{$stream.Dispose();$sha.Dispose()}; Write-Output ($name+' '+(Get-Item -LiteralPath $file).Length+' bytes');Write-Output $hash;" ^
  " if($name -eq 'd3d9.dll'){switch($hash){'8DCA26382AF0464756856A870F719D545830143A95CB2E2C5BA49D477D429EAD'{'OpenSCP R9'} 'EA090F31941A04239DEB98CE36C38E0233DE0082A0107AD361D375E8676508D5'{'OpenSCP R10'} '266B7278565A0F46116BAECD7647E2B163034D37B8863E86C056AA0B25D46880'{'OpenSCP R11'} '5B4D509A5A6CABDA138DB1AE47AE83453C3B6B84C1F9326825D6A7C2409EF0AE'{'OpenSCP R12'} default{'Other DLL'}}}}" ^
  " catch{Write-Output ($name+' unreadable')} };" ^
  "$status=Join-Path $root 'OpenSCP-map-runtime.status.json'; if(Test-Path -LiteralPath $status -PathType Leaf){Write-Output '--- OpenSCP-map-runtime.status.json'; Get-Content -LiteralPath $status -Raw};" ^
  "try{$events=Get-WinEvent -FilterHashtable @{LogName='Application';ProviderName='Application Error';Id=1000;StartTime=(Get-Date).AddDays(-14)} -ErrorAction Stop}" ^
  "catch{Write-Output 'Application Error log unavailable or empty';exit 1};" ^
  "$groups=@{};foreach($e in $events){$v=$e.Properties.Value;if($v.Count -lt 12 -or $v[0] -ne 'SimCity.exe' -or $v[10] -ne $exe){continue};" ^
  " $key='{0:X}:{1:X}' -f $v[8],$v[9];if(!$groups.ContainsKey($key)){if($groups.Count -ge 4){continue};$groups[$key]=@()};$groups[$key]+=$e};" ^
  "if(!$groups.Count){'No matching SimCity.exe crashes in the last 14 days. Place this file next to SimCity.exe.'};" ^
  "foreach($key in $groups.Keys){Write-Output ('--- PID:StartTime (hex) '+$key);foreach($e in ($groups[$key] | Sort-Object TimeCreated)){" ^
  " $v=$e.Properties.Value;Write-Output ('{0:MM-dd HH:mm:ss.fff} {1} {2} +{3} code={4}' -f $e.TimeCreated,$v[3],$v[4],$v[7],$v[6])}}"
if /i not "%~1"=="--no-pause" pause
