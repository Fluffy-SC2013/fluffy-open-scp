# A single, external observation. Never starts, debugs, pauses or writes to the game.
# Run with PowerShell 7. The fixture path is restricted to the local test area.
param(
    [Parameter(Mandatory)][string]$Python,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [string]$Game='D:\real-ea\SimCity\SimCity\SimCity.exe',
    [string]$Api,
    [ValidateRange(1,3600)][int]$WaitSeconds=1800,
    [ValidateRange(5,3600)][int]$Seconds=1800,
    [switch]$Fixture
)
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath("$PSScriptRoot/../../tmp")+'\'
$folder=[IO.Path]::GetFullPath($OutputDirectory)
$Game=[IO.Path]::GetFullPath($Game)
if(!$folder.StartsWith($root,[StringComparison]::OrdinalIgnoreCase)){throw 'Expected project tmp/'}
$name=[IO.Path]::GetFileNameWithoutExtension($Game)
if($Fixture){
    if($name -ne 'ea_present_fixture' -or !$Game.StartsWith($root,[StringComparison]::OrdinalIgnoreCase)){throw 'Invalid fixture'}
}elseif($name -ne 'SimCity'){throw 'Invalid game name'}
$null=New-Item -ItemType Directory -Path $folder
$env:TMP=$env:TEMP=$folder
$tool=Join-Path $PSScriptRoot 'ea_incident.py'
$audit=Join-Path $env:LOCALAPPDATA 'OpenSCP\Audit49'
$utf8=[Text.UTF8Encoding]::new($false)
function Write-State([string]$text){
    [IO.File]::AppendAllText("$folder\status.log","$([DateTimeOffset]::Now.ToString('o')) $text"+[Environment]::NewLine,$utf8)
}
function Save-Object([string]$file,$data){
    [IO.File]::WriteAllText("$folder\$file",($data|ConvertTo-Json -Depth 5 -Compress),$utf8)
}
function Save-Events {
    $events=Get-WinEvent -FilterHashtable @{LogName='Application';Id=1000,1001,1002;StartTime=$begin} -ErrorAction SilentlyContinue
    $found=foreach($evt in $events){
        $values=@{}
        foreach($node in ([xml]$evt.ToXml()).Event.EventData.Data){
            if($node.Name){$values[$node.Name]=$node.'#text'}
        }
        if($values.AppName -ne 'SimCity.exe' -and $values.P1 -ne 'SimCity.exe' -and
           $values.EventName -ne 'AppTermFailureEvent'){continue}
        $who=$values.ProcessId
        if($who -and [long]$who -ne $gameId){continue}
        # Termination events often carry no PID. Never assign them a game PID.
        [ordered]@{time=$evt.TimeCreated.ToString('o');record=$evt.RecordId;id=$evt.Id;pid=$who;
            scope=$(if($who){'pid'}elseif($values.P1 -eq 'SimCity.exe'){'image'}else{'system'});
            name=$values.EventName;app=$values.AppName;bucket=$values.Bucket;report=$values.ReportId;
            module=$values.ModuleName;offset=$values.FaultingOffset;code=$values.ExceptionCode;
            hang=$values.HangType} |ConvertTo-Json -Compress
    }
    $globalEvents=Get-WinEvent -FilterHashtable @{LogName='System';StartTime=$begin;ProviderName=@(
        'Display','nvlddmkm','Microsoft-Windows-Resource-Exhaustion-Detector')} -ErrorAction SilentlyContinue
    $system=foreach($evt in $globalEvents){
        [ordered]@{time=$evt.TimeCreated.ToString('o');record=$evt.RecordId;id=$evt.Id;
            scope='system';provider=$evt.ProviderName} |ConvertTo-Json -Compress
    }
    [IO.File]::WriteAllLines("$folder\events.ndjson",[string[]](@($found)+@($system)),$utf8)
}
function Save-Report {
    try{
        Save-Events
    }catch{Write-State "events: $_"}
    & $Python -B $tool $folder --audit $audit
    if($LASTEXITCODE){throw 'report failed'}
}
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class EaWindow {
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool IsHungAppWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hwnd);
}
"@
# A process name or recycled PID alone is insufficient. The worker already
# publishes a per-city receipt. Only consult it if normal window discovery
# is incomplete, and never use it to override a different executable path.
function Test-CityReceipt([int]$processId,[datetime]$created,[long]$startQpc){
    $now=[Diagnostics.Stopwatch]::GetTimestamp()
    $files=Get-ChildItem -LiteralPath $audit -Filter '*-*-*.ndjson' -File -ErrorAction SilentlyContinue |
        Where-Object {$_.LastWriteTime -ge $created -and $_.Name -match '^\d+-\d+-\d+\.ndjson$'}
    foreach($f in $files){
        try{
            $r=Get-Content -LiteralPath $f.FullName -TotalCount 1 | ConvertFrom-Json
            if($r.v -eq 1 -and $r.replay -eq $false -and $r.hz -eq $hz -and
               $r.play -match "^$processId-\d+$" -and $r.session -eq ($f.BaseName -replace '-\d+$','') -and
               $startQpc -le $r.start_qpc -and $r.start_qpc -le $r.end_qpc -and $r.end_qpc -le $now){
                return $true
            }
        }catch{continue} # rotating file or incomplete first line
    }
    return $false
}
$hz=[Diagnostics.Stopwatch]::Frequency
$deadline=[DateTime]::UtcNow.AddSeconds($WaitSeconds)
Write-State "armed $name $WaitSeconds"
$candidates=@{}
do {
    if(Test-Path -LiteralPath "$folder\stop"){Write-State 'cancelled';return}
    # An initial, short-lived bootstrap can have exactly the same image.
    $matchesGame=@(foreach($proc in Get-Process -Name $name -ErrorAction SilentlyContinue){
        try{
            if($proc.HasExited){continue}
            $created=$proc.StartTime
            $path=$proc.Path
            if(!$created -or !$path){
                $info=Get-CimInstance Win32_Process -Filter "ProcessId=$($proc.Id)" -Property Name,CreationDate,ExecutablePath -ErrorAction SilentlyContinue
                if($info.Name -eq "$name.exe"){
                    if(!$created){$created=$info.CreationDate}
                    if(!$path){$path=$info.ExecutablePath}
                }
            }
            $key="$($proc.Id)-$($created.Ticks)"
            if(!$candidates.ContainsKey($key)){
                $identity=if(!$created){'unknown start'}elseif(!$path){'unknown path'}elseif($path -ne $Game){'other path'}else{'exact path'}
                Write-State "candidate $($proc.Id) $identity"
                $candidates[$key]=0
            }
            if(!$created -or ($path -and $path -ne $Game)){continue}
            $age=([DateTime]::Now-$created).TotalSeconds
            if($age -lt 3){continue}
            $now=[Diagnostics.Stopwatch]::GetTimestamp()
            $startQpc=$now-[long]($age*$hz)
            $window=$proc.MainWindowHandle
            if($path -eq $Game -and $null -ne $window -and $window -ne [IntPtr]::Zero){
                $source='window'
            }elseif(!$Fixture){
                if($candidates[$key] -gt $now){continue}
                if($candidates[$key] -ne -1){
                    $candidates[$key]=$now+2*$hz
                    if(!(Test-CityReceipt $proc.Id $created $startQpc)){continue}
                    $candidates[$key]=-1
                }
                $source='receipt'
            }else{continue}
            [pscustomobject]@{process=$proc;created=$created;start=$startQpc;source=$source;exact=($path -eq $Game)}
        }catch{
            $failure="error-$($proc.Id)"
            if(!$candidates.ContainsKey($failure)){
                $candidates[$failure]=$true
                Write-State "candidate $($proc.Id) unavailable: $_"
            }
        }
    })
    if($matchesGame.Count -eq 1 -and !$matchesGame[0].process.HasExited){break}
    if([DateTime]::UtcNow -ge $deadline){Write-State 'no matching process';return}
    Start-Sleep -Milliseconds 400
}while($true)
$matched=$matchesGame[0]
$gameProcess=$matched.process
$gameId=$gameProcess.Id
$begin=$matched.created
$session=[ordered]@{pid=$gameId;start_qpc=$matched.start;hz=$hz;begin=$begin.ToString('o');fixture=$Fixture.IsPresent;
                    identification=$matched.source;path_verified=$matched.exact}
$runtime=Join-Path (Split-Path $Game -Parent) 'd3d9.dll'
if(!$Fixture -and $matched.exact -and (Test-Path -LiteralPath $runtime)){
    $session.runtime_sha256=(Get-FileHash -LiteralPath $runtime).Hash
}
Save-Object 'session.json' $session
Write-State "recording $gameId via $($matched.source)"
$endAt=[DateTime]::UtcNow.AddSeconds($Seconds)
$paths=@("\GPU Engine(pid_$($gameId)_*)\Utilization Percentage",
         "\GPU Process Memory(pid_$($gameId)_*)\Dedicated Usage",
         "\GPU Process Memory(pid_$($gameId)_*)\Shared Usage")
$collector=$null
if($Api){
    try{
        $argsForFrames=@('-B', ('"'+$tool+'"'), ('"'+$folder+'"'), '--pid', $gameId,
                         '--capture', ('"'+$Api+'"'), '--seconds', $Seconds)
        $collector=Start-Process -FilePath $Python -ArgumentList $argsForFrames -WindowStyle Hidden -PassThru -WorkingDirectory $folder -RedirectStandardOutput "$folder\pm.log" -RedirectStandardError "$folder\pm.err"
    }catch{Write-State "PresentMon: $_"}
}
function Test-GameExited {
    $exited=$gameProcess.HasExited
    if($null -ne $exited){return $exited}
    # On restricted processes .NET can expose only a subset of properties.
    $current=Get-Process -Id $gameId -ErrorAction SilentlyContinue
    if(!$current -or $current.ProcessName -ne $name){return $true}
    $created=$current.StartTime
    if(!$created){
        $created=(Get-CimInstance Win32_Process -Filter "ProcessId=$gameId" -Property CreationDate -ErrorAction SilentlyContinue).CreationDate
    }
    return !$created -or [math]::Abs(($created-$begin).TotalMilliseconds) -ge 1
}
$last=$null
$wasHung=$false
$nextReport=0
$writer=[IO.StreamWriter]::new("$folder\samples.ndjson",$false,$utf8)
$writer.AutoFlush=$true
try{
    while(!(Test-GameExited) -and [DateTime]::UtcNow -lt $endAt -and !(Test-Path -LiteralPath "$folder\stop")){
        $t=[Diagnostics.Stopwatch]::GetTimestamp()
        try{
            $gameProcess.Refresh()
            $hwnd=$gameProcess.MainWindowHandle
            $row=[ordered]@{pid=$gameId;qpc=$t;at=[DateTimeOffset]::Now.ToString('o');
                private_bytes=$gameProcess.PrivateMemorySize64;working_set=$gameProcess.WorkingSet64;
                virtual_bytes=$gameProcess.VirtualMemorySize64}
            $cpu=$gameProcess.TotalProcessorTime
            if($null -ne $cpu){$row.cpu_ms=$cpu.TotalMilliseconds}
            if($null -ne $hwnd -and $hwnd -ne [IntPtr]::Zero){
                [uint32]$owner=0
                $tid=[EaWindow]::GetWindowThreadProcessId($hwnd,[ref]$owner)
                if($owner -eq $gameId){
                    $row.hung=[EaWindow]::IsHungAppWindow($hwnd)
                    $row.minimized=[EaWindow]::IsIconic($hwnd)
                    $row.window_tid=$tid
                    $thread=$gameProcess.Threads|Where-Object Id -eq $tid | Select-Object -First 1
                    if($thread){
                        $row.window_state=[string]$thread.ThreadState
                        if($row.window_state -eq 'Wait'){$row.wait_reason=[string]$thread.WaitReason}
                        try{$row.window_cpu_ms=$thread.TotalProcessorTime.TotalMilliseconds}catch{}
                    }
                }
            }
            if($last -and $t -gt $last.qpc){
                $scale=$hz/($t-$last.qpc)/10
                if($null -ne $row.cpu_ms -and $null -ne $last.cpu_ms){
                    $row.cpu_pct_core=[math]::Round(($row.cpu_ms-$last.cpu_ms)*$scale,2)
                }
                if($row.window_tid -and $row.window_tid -eq $last.window_tid -and
                   $null -ne $row.window_cpu_ms -and $null -ne $last.window_cpu_ms){
                    $row.window_pct_core=[math]::Round(($row.window_cpu_ms-$last.window_cpu_ms)*$scale,2)
                }
            }
            $last=$row
            $newHang=$row.hung -and !$wasHung
            if($newHang){Write-State "window unresponsive $t"}
            if($wasHung -and $row.hung -eq $false){Write-State "window recovered $t"}
            $wasHung=$row.hung
            try{
                $sample=Get-Counter -Counter $paths -MaxSamples 1 -ErrorAction SilentlyContinue
                foreach($counter in $sample.CounterSamples){
                    if($counter.Status -gt 1 -or $counter.CookedValue -lt 0){continue}
                    $v=$counter.CookedValue
                    if($counter.Path -like '*\Dedicated Usage'){$row.gpu_dedicated_bytes+=[long]$v}
                    elseif($counter.Path -like '*\Shared Usage'){$row.gpu_shared_bytes+=[long]$v}
                    elseif($counter.Path -match 'engtype_(3D|Copy|Compute[^)]*)\)'){
                        $k='gpu_'+$Matches[1]+'_pct'
                        $row[$k]=[Math]::Max([double]$row[$k],[Math]::Round($v,2))
                    }
                }
                $row.gpu_sample_end=[Diagnostics.Stopwatch]::GetTimestamp()
            }catch{$row.counter_error=$_.Exception.Message}
            $writer.WriteLine(($row|ConvertTo-Json -Compress))
            if($newHang -or ($row.hung -and $t -ge $nextReport)){
                $nextReport=$t+10*$hz
                try{Save-Report;Write-State "snapshot $t"}catch{Write-State "snapshot error $_"}
            }
        }catch{if(!(Test-GameExited)){Write-State "sample: $_"}}
        $remaining=1000-1000*([Diagnostics.Stopwatch]::GetTimestamp()-$t)/$hz
        if($remaining -gt 0){Start-Sleep -Milliseconds ([int]$remaining)}
    }
}finally{
    $writer.Dispose()
    $session.end_qpc=[Diagnostics.Stopwatch]::GetTimestamp()
    $session.exited=Test-GameExited
    if($session.exited){try{$session.exit_code=$gameProcess.ExitCode}catch{}}
    Save-Object 'session.json' $session
    [IO.File]::WriteAllText("$folder\stop",'')
    if($collector){$null=$collector.WaitForExit(4000)}
}
Save-Report
Write-State 'report ready'
if(!$Fixture -and $session.exited){
    # WER may fill in the same report's kernel bucket minutes after exit.
    Start-Sleep -Seconds 105
    Save-Report
    Write-State 'WER refresh complete'
}
