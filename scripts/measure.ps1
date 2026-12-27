[CmdletBinding()]
param(
    [Parameter(Mandatory)][int]$ProcessId,
    [ValidateRange(5,3600)][int]$Seconds = 300
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Use Windows.' }
$app = Get-Process -Id $ProcessId
if ($app.ProcessName -ne 'nullshell') { throw 'Expected the PID of nullshell.exe.' }
try {
    $startCpu = $app.TotalProcessorTime.TotalSeconds
    $time = [Diagnostics.Stopwatch]::StartNew()
    $samples = do {
        Start-Sleep -Seconds 1
        $app.Refresh()
        if ($app.HasExited) { throw 'Process exited during measurement.' }
        [pscustomobject]@{
            PrivateBytes = $app.PrivateMemorySize64
            WorkingSet = $app.WorkingSet64
            Handles = $app.HandleCount
        }
    } while ($time.Elapsed.TotalSeconds -lt $Seconds)
    $cpu = $app.TotalProcessorTime.TotalSeconds - $startCpu
    $time.Stop()
    [pscustomobject]@{
        Seconds = $time.Elapsed.TotalSeconds
        Samples = $samples.Count
        LogicalProcessors = [Environment]::ProcessorCount
        CpuPercent = 100 * $cpu / $time.Elapsed.TotalSeconds / [Environment]::ProcessorCount
    }
    $samples | Measure-Object -Property PrivateBytes,WorkingSet,Handles -Average -Maximum -Minimum
} finally {
    $app.Dispose()
}
