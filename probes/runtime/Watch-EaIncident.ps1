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
$hz=[Diagnostics.Stopwatch]::Frequency
$deadline=[DateTime]::UtcNow.AddSeconds($WaitSeconds)
Write-State "armed $name $WaitSeconds"
$candidates=@{}
do {
    if(Test-Path -LiteralPath "$folder\stop"){Write-State 'cancelled';return}
    # The launcher also runs a short, windowless SimCity.exe with the same
    # image name and path. Do not spend the one-shot capture on that PID.
    $matchesGame=@(foreach($proc in Get-Process -Name $name -ErrorAction SilentlyContinue){
        try{
            if($proc.Path -ne $Game -or $proc.HasExited){continue}
            $key="$($proc.Id)-$($proc.StartTime.Ticks)"
            if(!$candidates.ContainsKey($key)){
                $candidates[$key]=$true
                Write-State "candidate $($proc.Id)"
            }
            $age=([DateTime]::Now-$proc.StartTime).TotalSeconds
            if($proc.MainWindowHandle -ne [IntPtr]::Zero -and $age -ge 3){$proc}
        }catch{continue} # a short-lived process may already have exited
    })
    if($matchesGame.Count -eq 1 -and !$matchesGame[0].HasExited){break}
    if([DateTime]::UtcNow -ge $deadline){Write-State 'no matching process';return}
    Start-Sleep -Milliseconds 400
}while($true)
$gameProcess=$matchesGame[0]
$gameId=$gameProcess.Id
$begin=$gameProcess.StartTime
$start=[Diagnostics.Stopwatch]::GetTimestamp()-[long](([DateTime]::Now-$begin).TotalSeconds*$hz)
$session=[ordered]@{pid=$gameId;start_qpc=$start;hz=$hz;begin=$begin.ToString('o');fixture=$Fixture.IsPresent}
$runtime=Join-Path (Split-Path $Game -Parent) 'd3d9.dll'
if(!$Fixture -and (Test-Path -LiteralPath $runtime)){
    $session.runtime_sha256=(Get-FileHash -LiteralPath $runtime).Hash
}
Save-Object 'session.json' $session
Write-State "recording $gameId"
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
$last=$null
$wasHung=$false
$nextReport=0
$writer=[IO.StreamWriter]::new("$folder\samples.ndjson",$false,$utf8)
$writer.AutoFlush=$true
try{
    while(!$gameProcess.HasExited -and [DateTime]::UtcNow -lt $endAt -and !(Test-Path -LiteralPath "$folder\stop")){
        $t=[Diagnostics.Stopwatch]::GetTimestamp()
        try{
            $gameProcess.Refresh()
            $hwnd=$gameProcess.MainWindowHandle
            $row=[ordered]@{pid=$gameId;qpc=$t;at=[DateTimeOffset]::Now.ToString('o');
                private_bytes=$gameProcess.PrivateMemorySize64;working_set=$gameProcess.WorkingSet64;
                virtual_bytes=$gameProcess.VirtualMemorySize64;cpu_ms=$gameProcess.TotalProcessorTime.TotalMilliseconds}
            if($hwnd -ne [IntPtr]::Zero){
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
                $row.cpu_pct_core=[math]::Round(($row.cpu_ms-$last.cpu_ms)*$scale,2)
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
        }catch{if(!$gameProcess.HasExited){Write-State "sample: $_"}}
        $remaining=1000-1000*([Diagnostics.Stopwatch]::GetTimestamp()-$t)/$hz
        if($remaining -gt 0){Start-Sleep -Milliseconds ([int]$remaining)}
    }
}finally{
    $writer.Dispose()
    $session.end_qpc=[Diagnostics.Stopwatch]::GetTimestamp()
    $session.exited=$gameProcess.HasExited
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
