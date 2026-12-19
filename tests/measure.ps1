param(
    [ValidateRange(1, 3600)]
    [int]$Seconds = 60,
    [string[]]$ProcessName = @('Taskbar Studio', 'Taskbar.Studio', 'taskbar-studio')
)

$ErrorActionPreference = 'Stop'
$session = (Get-Process -Id $PID).SessionId
$apps = @(Get-Process -Name $ProcessName -ErrorAction SilentlyContinue |
    Where-Object { $_.SessionId -eq $session } | Sort-Object Id)
if (!$apps.Count) { throw 'Start Taskbar Studio first. For a renamed executable, supply -ProcessName without .exe.' }

$logical = [Environment]::ProcessorCount
Write-Host "Sampling $($apps.Count) processes for $Seconds seconds on $logical logical processors."
$initial = @{}
foreach ($app in $apps) {
    $initial[$app.Id] = $app.TotalProcessorTime.TotalMilliseconds
}
$clock = [Diagnostics.Stopwatch]::StartNew()
Start-Sleep -Seconds $Seconds
$elapsed = $clock.Elapsed.TotalSeconds

$cpu = @{}
foreach ($app in $apps) {
    $app.Refresh()
    if ($app.HasExited) { throw 'A sampled process closed. Repeat with a stable set of windows.' }
    $cpu[$app.Id] = $app.TotalProcessorTime.TotalMilliseconds - $initial[$app.Id]
}

# Private bytes are committed memory. The private working set counts only
# resident pages unique to a process. Read both from the same counter sample.
$filter = ($apps | ForEach-Object { "IDProcess = $($_.Id)" }) -join ' OR '
$memory = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter $filter
$rows = foreach ($app in $apps) {
    $stats = $memory | Where-Object { $_.IDProcess -eq $app.Id }
    if (!$stats -or $app.HasExited) { throw "Missing process counters for PID $($app.Id). Repeat the sample." }
    [pscustomobject]@{
        PID = $app.Id
        CpuMs = $cpu[$app.Id]
        'CPU % of PC' = $cpu[$app.Id] / (10 * $elapsed * $logical)
        'WS MiB' = $stats.WorkingSet / 1MB
        'Private WS MiB' = $stats.WorkingSetPrivate / 1MB
        'Commit MiB' = $stats.PrivateBytes / 1MB
    }
}
$total = [ordered]@{ PID = 'Total' }
foreach ($field in 'CpuMs', 'CPU % of PC', 'WS MiB', 'Private WS MiB', 'Commit MiB') {
    $total[$field] = ($rows | Measure-Object -Property $field -Sum).Sum
}
@($rows) + [pscustomobject]$total | Format-Table -AutoSize -Property PID, CpuMs,
    @{Expression = 'CPU % of PC'; FormatString = 'F5'}, 'WS MiB', 'Private WS MiB', 'Commit MiB'
Write-Host 'Only the sampled processes are included. Shared pages can count toward more than one working set.'
