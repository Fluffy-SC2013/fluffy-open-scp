# Emit one JSON observation per second. Keep the monitor separate from the game.
param([ValidateSet('SimCity','city_present')][string]$ProcessName='SimCity',[int]$ProcessId=0)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class WindowOwner {
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
}
"@
while ($true) {
    $games = @(Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Where-Object { !$ProcessId -or $_.Id -eq $ProcessId })
    if ($games.Count -ne 1) {
        [Console]::WriteLine((@{ count=$games.Count } | ConvertTo-Json -Compress))
        Start-Sleep -Seconds 1
        continue
    }
    $game = $games[0]
    $id = $game.Id
    $paths = @(
        "\Thread($ProcessName*)\% Processor Time"
        "\Thread($ProcessName*)\% User Time"
        "\Thread($ProcessName*)\% Privileged Time"
        "\Thread($ProcessName*)\Context Switches/sec"
        "\Thread($ProcessName*)\ID Thread"
        "\Thread($ProcessName*)\ID Process"
        "\GPU Engine(pid_${id}_*engtype_3D)\Utilization Percentage"
        "\GPU Process Memory(pid_${id}_*)\Dedicated Usage"
    )
    try {
        $begin = [Diagnostics.Stopwatch]::GetTimestamp()
        $sample = Get-Counter -Counter $paths -SampleInterval 1 -MaxSamples 1 -ErrorAction SilentlyContinue
        $end = [Diagnostics.Stopwatch]::GetTimestamp()
        $threads = @{}
        $gpu = $null
        $memory = $null
        foreach ($counter in $sample.CounterSamples) {
            if ($counter.Status -gt 1 -or $counter.CookedValue -lt 0) { continue }
            $value = $counter.CookedValue
            if ($counter.Path -like '*gpu engine*') {
                if ($null -eq $gpu -or $value -gt $gpu) { $gpu = $value }
            } elseif ($counter.Path -like '*gpu process memory*') {
                $memory += $value
            } else {
                $key = $counter.Path.Split('(')[1].Split(')')[0]
                if (!$threads.ContainsKey($key)) { $threads[$key] = @{} }
                $threads[$key][$counter.Path.Split('\')[-1]] = $value
            }
        }
        $game.Refresh()
        if ($game.HasExited) { continue }
        [uint32]$owner = 0
        $windowTid = [WindowOwner]::GetWindowThreadProcessId($game.MainWindowHandle, [ref]$owner)
        $window = $null
        $others = 0
        $best = $null
        $tid = $null
        foreach ($t in $threads.Values) {
            if ($t['id process'] -ne $id -or !$t['id thread']) { continue }
            if ($owner -eq $id -and $windowTid -eq $t['id thread']) {
                $window = $t
            } elseif ($t.ContainsKey('% processor time')) {
                $others += $t['% processor time']
            }
            if ($t.ContainsKey('% processor time') -and
                ($null -eq $best -or $t['% processor time'] -gt $best)) {
                $best = $t['% processor time']
                $tid = $t['id thread']
            }
        }
        $game.Refresh()
        if ($game.HasExited) { continue }
        $row = @{begin=$begin; end=$end; hz=[Diagnostics.Stopwatch]::Frequency; pid=$id; start=$game.StartTime.Ticks; cpu=$best; tid=$tid; gpu=$gpu
                 ram=$game.WorkingSet64; vram=$memory; count=1}
        if ($window) {
            $row.window = @{tid=$windowTid; cpu=$window['% processor time']; user=$window['% user time']
                            kernel=$window['% privileged time']; switches=$window['context switches/sec']
                            other_threads=$others; begin=$begin; end=$end; hz=[Diagnostics.Stopwatch]::Frequency}
        }
        [Console]::WriteLine(($row | ConvertTo-Json -Compress))
        if (!$sample) { Start-Sleep -Seconds 1 }
    } catch {
        [Console]::WriteLine('{"count":-1}')
        Start-Sleep -Seconds 1
    }
}
