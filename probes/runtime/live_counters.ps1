# Emit one JSON observation per second. Keep the monitor separate from the game.
$ErrorActionPreference = 'Stop'
while ($true) {
    $games = @(Get-Process -Name SimCity -ErrorAction SilentlyContinue)
    if ($games.Count -ne 1) {
        [Console]::WriteLine((@{ count=$games.Count } | ConvertTo-Json -Compress))
        Start-Sleep -Seconds 1
        continue
    }
    $game = $games[0]
    $id = $game.Id
    $paths = @(
        '\Thread(SimCity*)\% Processor Time'
        '\Thread(SimCity*)\ID Thread'
        '\Thread(SimCity*)\ID Process'
        "\GPU Engine(pid_${id}_*engtype_3D)\Utilization Percentage"
        "\GPU Process Memory(pid_${id}_*)\Dedicated Usage"
    )
    try {
        $sample = Get-Counter -Counter $paths -SampleInterval 1 -MaxSamples 1 -ErrorAction SilentlyContinue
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
        $best = $null
        $tid = $null
        foreach ($t in $threads.Values) {
            if ($t['id process'] -eq $id -and $t.ContainsKey('% processor time') -and
                ($null -eq $best -or $t['% processor time'] -gt $best)) {
                $best = $t['% processor time']
                $tid = $t['id thread']
            }
        }
        $game.Refresh()
        if ($game.HasExited) { continue }
        $row = @{pid=$id; start=$game.StartTime.Ticks; cpu=$best; tid=$tid; gpu=$gpu
                 ram=$game.WorkingSet64; vram=$memory; count=1}
        [Console]::WriteLine(($row | ConvertTo-Json -Compress))
        if (!$sample) { Start-Sleep -Seconds 1 }
    } catch {
        [Console]::WriteLine('{"count":-1}')
        Start-Sleep -Seconds 1
    }
}
