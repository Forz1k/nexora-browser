$ErrorActionPreference = 'Stop'
$tools = [ordered]@{
    MSVCTarget = [bool]((rustup target list --installed) -match '^x86_64-pc-windows-msvc$')
    CMake = [bool](Get-Command cmake.exe -ErrorAction SilentlyContinue)
    Compiler = [bool](Get-Command cl.exe,clang-cl.exe -ErrorAction SilentlyContinue)
    WindowsSDK = [bool]($env:WindowsSdkDir -or (Test-Path "${env:ProgramFiles(x86)}\Windows Kits\10\Lib"))
}
$tools | ConvertTo-Json
if ($tools.Values -contains $false) { throw 'CEF trial blocked. Run in an x64 MSVC developer shell with CMake and Windows SDK.' }
Write-Output 'Prerequisites only. Verify the CEF bootstrap and sandbox before launching.'
