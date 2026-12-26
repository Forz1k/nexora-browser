param([Parameter(Mandatory=$true)][int[]]$ProcessIds)
$ErrorActionPreference = 'Stop'
function Test-ProcessCounter($Counter) {
    return ($Counter.Name -match '^pid_(\d+)_') -and ($ProcessIds -contains [int]$Matches[1])
}
$mem = @(Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory | Where-Object { Test-ProcessCounter $_ })
$engines = @(Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine | Where-Object { Test-ProcessCounter $_ })
[ordered]@{
    samples = $mem.Count
    dedicatedBytes = ($mem | Measure-Object DedicatedUsage -Sum).Sum
    sharedBytes = ($mem | Measure-Object SharedUsage -Sum).Sum
    maxEnginePercent = ($engines | Measure-Object UtilizationPercentage -Maximum).Maximum
} | ConvertTo-Json -Compress
