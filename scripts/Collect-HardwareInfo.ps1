[CmdletBinding()]
param([string]$OutputPath = (Join-Path $PWD 'hardware.json'))
$ErrorActionPreference = 'Stop'
if ($OutputPath.StartsWith('\\') -or $OutputPath -match '^\w+://') { throw 'Use a local path.' }
$cpu = @(Get-CimInstance Win32_Processor | Select-Object Name,NumberOfCores,NumberOfLogicalProcessors)
$os = Get-CimInstance Win32_OperatingSystem
$ram = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory
$graphics = @(Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion,CurrentHorizontalResolution,CurrentVerticalResolution)
$diskType = $null
$diskBus = $null
$diskSizeGiB = $null
try {
    $disk = Get-Partition -DriveLetter $env:SystemDrive[0] | Get-Disk
    $diskBus = [string]$disk.BusType
    $diskSizeGiB = [math]::Round($disk.Size / 1GB, 1)
    $media = @(Get-PhysicalDisk | Where-Object { $_.DeviceId -eq [string]$disk.Number -and $_.FriendlyName -eq $disk.FriendlyName })
    if ($media.Count -eq 1) { $diskType = [string]$media[0].MediaType }
} catch { $diskType = $null }
$dpi = $null
try {
    if (-not ('Nexora.Display' -as [type])) {
        Add-Type -Namespace Nexora -Name Display -MemberDefinition '[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern uint GetDpiForSystem();'
    }
    $dpi = [Nexora.Display]::GetDpiForSystem()
} catch { $dpi = $null }
$runtime = $null
foreach ($key in @('HKLM:\SOFTWARE\WOW6432Node','HKCU:\SOFTWARE','HKLM:\SOFTWARE')) {
    $runtime = (Get-ItemProperty "$key\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" -Name pv -ErrorAction SilentlyContinue).pv
    if ($runtime) { break }
}
$version = Get-ItemProperty "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion" -ErrorAction SilentlyContinue
$info = [ordered]@{
    CPU = $cpu
    RAMMiB = [math]::Round($ram / 1MB)
    VisibleRAMMiB = [math]::Round($os.TotalVisibleMemorySize / 1024)
    AvailableRAMMiBAtCollection = [math]::Round($os.FreePhysicalMemory / 1024)
    Windows = $os.Caption
    OSVersion = $os.Version
    Build = $os.BuildNumber
    BuildRevision = $version.UBR
    DisplayVersion = $version.DisplayVersion
    Architecture = $os.OSArchitecture
    SystemDriveType = $diskType
    SystemDriveBus = $diskBus
    SystemDriveSizeGiB = $diskSizeGiB
    DiskTypeConfidence = $(if ($diskType -and $diskType -ne "Unspecified") { "MatchedDiskNumberAndName" } else { "Unavailable" })
    GPU = $graphics
    SystemDPI = $dpi
    WebView2Version = $runtime
}
$path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
if ($path.StartsWith('\\') -or ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($path))).DriveType -eq 'Network') { throw 'Use a local drive.' }
[IO.File]::WriteAllText($path, ($info | ConvertTo-Json -Depth 4), [Text.UTF8Encoding]::new($false))
