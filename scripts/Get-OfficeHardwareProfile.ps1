# Read-only local inventory; does not launch a browser, write a file or contact a service.
# Run on Windows PowerShell x64, ordinary user. Copy the JSON manually if desired.
$ErrorActionPreference = 'Stop'
function TryRead([scriptblock] $Read) {
    try { & $Read } catch { $null }
}
$cpu = TryRead {
    @(Get-CimInstance -ClassName Win32_Processor -Property Name,NumberOfCores,NumberOfLogicalProcessors |
      ForEach-Object { [ordered]@{
        model = $_.Name.Trim()
        cores = $_.NumberOfCores
        logical_threads = $_.NumberOfLogicalProcessors
      } })
}
$os = TryRead {
    Get-CimInstance -ClassName Win32_OperatingSystem -Property Version,BuildNumber,TotalVisibleMemorySize |
      ForEach-Object { [ordered]@{
        version = $_.Version
        build = $_.BuildNumber
        visible_ram_gib = [math]::Round($_.TotalVisibleMemorySize / 1MB, 2)
      } }
}
$graphics = TryRead {
    @(Get-CimInstance -ClassName Win32_VideoController -Property Name,AdapterRAM,DriverVersion |
      ForEach-Object { [ordered]@{
        model = $_.Name
        driver_version = $_.DriverVersion
        wmi_adapter_ram_mib = if ($null -ne $_.AdapterRAM -and $_.AdapterRAM -gt 0) {
            [math]::Round($_.AdapterRAM / 1MB, 2)
        } else { $null }
      } })
}
$drives = TryRead {
    @(Get-PhysicalDisk -ErrorAction Stop | ForEach-Object { [ordered]@{
        media_type = $_.MediaType.ToString()
        bus_type = $_.BusType.ToString()
        capacity_gib = [math]::Round($_.Size / 1GB, 2)
      } })
}
[ordered]@{
    scope = 'Hardware only; no hostname, account, network, serials, files or automatic upload'
    cpu = $cpu
    os = $os
    graphics = $graphics
    graphics_note = 'WMI AdapterRAM limited to UInt32; not a reliable dedicated VRAM figure above 4 GiB.'
    disks = $drives
    unavailable_note = 'null means unreadable or unsupported; not zero.'
} | ConvertTo-Json -Depth 6
