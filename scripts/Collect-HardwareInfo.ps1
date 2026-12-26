[CmdletBinding()]
param([string]$OutputPath = (Join-Path $PWD 'hardware.json'))
$ErrorActionPreference = 'Stop'
if ($OutputPath.StartsWith('\\') -or $OutputPath -match '^\w+://') { throw 'Use a local path.' }
$cpu = @(Get-CimInstance Win32_Processor | Select-Object Name,NumberOfCores,NumberOfLogicalProcessors)
$os = Get-CimInstance Win32_OperatingSystem
$ram = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory
$graphics = @(Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion,CurrentHorizontalResolution,CurrentVerticalResolution)
$diskType = $null
try {
    $disk = Get-Partition -DriveLetter $env:SystemDrive[0] | Get-Disk
    $media = Get-PhysicalDisk | Where-Object { $_.DeviceId -eq $disk.Number } | Select-Object -First 1
    if ($media) { $diskType = [string]$media.MediaType }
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
$info = [ordered]@{
    CPU = $cpu
    RAMMiB = [math]::Round($ram / 1MB)
    Windows = $os.Caption
    OSVersion = $os.Version
    Build = $os.BuildNumber
    Architecture = $os.OSArchitecture
    SystemDriveType = $diskType
    GPU = $graphics
    SystemDPI = $dpi
    WebView2Version = $runtime
}
$path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
if ($path.StartsWith('\\') -or ([IO.DriveInfo]::new([IO.Path]::GetPathRoot($path))).DriveType -eq 'Network') { throw 'Use a local drive.' }
[IO.File]::WriteAllText($path, ($info | ConvertTo-Json -Depth 4), [Text.UTF8Encoding]::new($false))
