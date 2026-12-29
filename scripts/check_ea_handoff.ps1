# Read-only EA handoff check. Never launches a game or changes EA services.
param([string]$LogRoot = "$env:ProgramData\EA Desktop\Logs",
      [ValidateRange(0,60)][int]$WaitSeconds = 25)

function Read-SimCityHandoff([string[]]$Lines) {
    $game = $null
    $attempt = $null
    foreach ($line in $Lines) {
        if ($line -notmatch '\[(\d{4}-\d\d-\d\dT[\d:.]+Z)\]\s+PID:\s*(\d+)') { continue }
        $stamp = [DateTimeOffset]::Parse($Matches[1])
        $serviceId = $Matches[2]
        if ($line -match 'Got exePath=\[([^\]]+)\]') {
            $game = $null
            $attempt = $null
            if ($Matches[1] -like '*\SimCity.exe') { $game = $serviceId }
        } elseif ($game -eq $serviceId -and $line -match 'exe=\[.*\\EAGEP\.exe\].*\| PID:\s*(\d+)') {
            $attempt = [pscustomobject]@{
                LocalTime = $stamp.LocalDateTime
                Helper = $Matches[1]
                TimeoutMs = $null
                ConnectedMs = $null
            }
            $start = $stamp
            $attempt
        } elseif ($attempt -and $game -eq $serviceId) {
            $ms = ($stamp - $start).TotalMilliseconds
            if ($ms -lt 0 -or $ms -gt 30e3) { continue }
            if ($line.Contains("EAGEP didn't respond in time")) { $attempt.TimeoutMs = $ms }
            if ($line.Contains('EAGEP.exe : Connected')) {
                $attempt.ConnectedMs = $ms
                $attempt = $null
            }
        }
    }
}

$log = Join-Path $LogRoot 'EABackgroundService.log'
if (Test-Path -LiteralPath $log) {
    $recent = @(Read-SimCityHandoff (Get-Content -LiteralPath $log -Tail 3000) | Select-Object -Last 6)
    $recent | Format-Table
    if ($recent.Count -and $null -ne $recent[-1].TimeoutMs) {
        Write-Warning 'Last SimCity handoff timed out before game launch. Avoid rapid retries. This is historical, not a prediction.'
    }
} else { Write-Warning 'EA service history unavailable.' }

$deadline = [DateTime]::UtcNow.AddSeconds($WaitSeconds)
while (Get-Process -Name SimCity,EAGEP,EALaunchHelper -ErrorAction SilentlyContinue) {
    if (Get-Process -Name SimCity -ErrorAction SilentlyContinue) { throw 'SimCity running. Defer switching.' }
    if ([DateTime]::UtcNow -ge $deadline) { throw 'EA helper still running. Defer switching and retry later.' }
    Start-Sleep -Milliseconds 500
}
if ((Get-Service EABackgroundService -ErrorAction SilentlyContinue).Status -ne 'Running') {
    Write-Warning 'EA service not running. Open EA app and wait for sign-in before testing.'
}
'No active SimCity or pending EA helper detected. EA launch remains unverified.'
