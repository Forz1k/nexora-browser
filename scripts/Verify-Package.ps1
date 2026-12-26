[CmdletBinding()]
param([string]$Root = (Split-Path $PSScriptRoot -Parent))
$ErrorActionPreference = 'Stop'
$rootPath = (Resolve-Path -LiteralPath $Root).Path.TrimEnd('\')
$manifest = Join-Path $rootPath 'SHA256SUMS.txt'
$expected = @{}
foreach ($line in (Get-Content -LiteralPath $manifest -Encoding UTF8)) {
    if ($line -notmatch '^([a-fA-F0-9]{64})  (.+)$') { throw 'Malformed checksum record.' }
    $name = $Matches[2]
    $digest = $Matches[1]
    if ($expected.ContainsKey($name) -or $name -match '(^/|\\|:|(^|/)\.\.?(/|$))') { throw 'Invalid checksum path.' }
    $expected.Add($name,$digest)
}
$seen = 0
foreach ($file in (Get-ChildItem -LiteralPath $rootPath -File -Recurse -Force)) {
    if ($file.FullName -eq $manifest) { continue }
    $name = $file.FullName.Substring($rootPath.Length + 1).Replace('\','/')
    if (-not $expected.ContainsKey($name)) { throw "Additional file $name" }
    if ((Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -ne $expected[$name]) { throw "Checksum mismatch $name" }
    $seen++
}
if ($seen -ne $expected.Count -or $seen -eq 0) { throw 'Missing files.' }
$record = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $rootPath 'REPOSITORY.json') | ConvertFrom-Json
if ($record.sha -notmatch '^[a-f0-9]{40}$' -or $record.build.source_sha -ne $record.sha) { throw 'Invalid source revision.' }
if ($record.build.exe_sha256 -ne $expected['portable/nexora.exe']) { throw 'Build digest mismatch.' }
Write-Output "Verified $seen files for $($record.sha)"
