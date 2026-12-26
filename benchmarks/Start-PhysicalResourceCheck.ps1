[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Program,
    [Parameter(Mandatory=$true)][ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedSha256,
    [ValidatePattern('^[0-9A-Fa-f]{64}$')][string]$ExpectedLoaderSha256,
    [ValidateRange(1,10)][int]$Minutes=3,
    [switch]$RunSmoke
)
# Default only hashes. Does NOT remove files, unlock executables, install or bypass OS safeguards.
$ErrorActionPreference='Stop'
$programItem=Get-Item -LiteralPath $Program
if ($programItem -isnot [System.IO.FileInfo] -or $programItem.Name -ine 'nexora.exe') {throw 'Expected nexora.exe'}
function Deny-Reparse($item) {
    for ($x=$item; $null -ne $x;) {
        if (($x.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {throw 'Reparse path not accepted'}
        if ($x -is [IO.FileInfo]) { $x=$x.Directory } else { $x=$x.Parent }
    }
}
Deny-Reparse $programItem
if ((Get-FileHash -LiteralPath $programItem.FullName -Algorithm SHA256).Hash -ne $ExpectedSha256) {throw 'EXE hash mismatch'}
$loader=Join-Path $programItem.DirectoryName 'WebView2Loader.dll'
if (Test-Path -LiteralPath $loader) {
    $l=Get-Item -LiteralPath $loader; Deny-Reparse $l
    if (!$ExpectedLoaderSha256 -or (Get-FileHash -LiteralPath $loader -Algorithm SHA256).Hash -ne $ExpectedLoaderSha256) {throw 'Loader hash mismatch or trusted digest absent'}
} elseif ($ExpectedLoaderSha256) {throw 'Declared loader not found'}
Write-Host 'Hash check passed. A checksum is not a publisher signature.'
if (!$RunSmoke) {return}
if ($env:OS -ne 'Windows_NT' -or !( [Environment]::Is64BitProcess )) {throw 'Use normal unelevated Windows x64 PowerShell'}
$p=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if ($p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {throw 'Start with standard user rights'}
if (@(Get-ChildItem Env: | Where-Object {$_.Name -like 'WEBVIEW2_*' -and $_.Value}).Count) {throw 'Runtime overrides present; no launch'}
Write-Host 'Synthetic guest only. Do not enter real URLs or credentials. If Windows blocks launch, stop.'
Write-Host 'Observe native Home; open reference cards via the menu, toggle Office Lite, inspect active/hidden/discarded counts. Close the window to stop.'
$app=Start-Process -FilePath $programItem.FullName -WorkingDirectory $programItem.DirectoryName -ArgumentList '--qa' -PassThru
$t=[Diagnostics.Stopwatch]::StartNew()
try {
    while (!$app.HasExited -and $t.Elapsed.TotalMinutes -lt $Minutes) {Start-Sleep -Milliseconds 250; $app.Refresh()}
} finally {
    if (!$app.HasExited) { [void]$app.CloseMainWindow() }
    if (!$app.WaitForExit(8000)) {throw 'Graceful close not confirmed; close only the guest test window manually. No process killed.'}
}
if ($app.ExitCode -ne 0) {throw "Application exit: $($app.ExitCode)"}
if ((Get-FileHash -LiteralPath $programItem.FullName).Hash -ne $ExpectedSha256) {throw 'EXE changed'}
Write-Host 'Guest shell exited normally. This is not visual, memory, or physical acceptance.'
