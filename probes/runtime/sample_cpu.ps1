# Sample an existing process. No elevation, game launch or process writes.
param(
    [Parameter(Mandatory)][int]$ProcessId,
    [Parameter(Mandatory)][string]$OutputFile,
    [ValidateRange(1,120)][int]$Seconds = 30
)
$ErrorActionPreference = 'Stop'
if (-not ('OpenScpFocus' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class OpenScpFocus {
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    public static uint Current() {
        uint id;
        GetWindowThreadProcessId(GetForegroundWindow(), out id);
        return id;
    }
}
"@
}
$process = Get-Process -Id $ProcessId
$start = $process.StartTime
$clock = [Diagnostics.Stopwatch]::StartNew()
$results = for ($i = 0; $i -le $Seconds; $i++) {
    if ($i) { Start-Sleep -Milliseconds 1000 }
    $process.Refresh()
    if ($process.HasExited -or $process.StartTime -ne $start) { throw 'Process ended' }
    $now = $clock.Elapsed.TotalMilliseconds
    $total = $process.TotalProcessorTime.TotalMilliseconds
    $current = @{}
    $peak = -1
    $best = $null
    foreach ($thread in $process.Threads) {
        try {
            $id = $thread.Id
            $elapsed = $thread.TotalProcessorTime
            if ($null -eq $elapsed) { continue }
            $cpu = $elapsed.TotalMilliseconds
        } catch { continue }
        $current[$id] = $cpu
        if ($i -and $previous.ContainsKey($id)) {
            $delta = $cpu - $previous[$id]
            if ($delta -gt $peak) { $peak = $delta; $best = $id }
        }
    }
    if ($i) {
        $dt = $now - $last
        [pscustomobject]@{
            pid = $ProcessId
            utc_ms = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
            interval_ms = [math]::Round($dt,3)
            foreground = [int]([OpenScpFocus]::Current() -eq $ProcessId)
            process_pct = [math]::Round(100*($total-$lastTotal)/$dt,2)
            tid = $best
            peak_pct = if ($peak -ge 0) { [math]::Round(100*$peak/$dt,2) }
            working_set_bytes = $process.WorkingSet64
        }
    }
    $previous = $current
    $last = $now
    $lastTotal = $total
}
$results | Export-Csv -LiteralPath $OutputFile -NoTypeInformation -NoClobber -Encoding utf8
