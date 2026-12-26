[CmdletBinding()]
param([switch]$Verify)
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    function Invoke-CargoChecked {
        & cargo @args
        if ($LASTEXITCODE) { throw "cargo $args failed" }
    }
    $meta = cargo metadata --format-version 1 --locked | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cargo metadata failed' }
    $target = $meta.target_directory
    $gnu = (rustc -vV) -match 'host: x86_64-pc-windows-gnu'
    if ($gnu) {
        if (-not (Get-Command dlltool.exe -ErrorAction SilentlyContinue)) { throw 'Put llvm-dlltool (named dlltool.exe) on PATH.' }
        $crate = $meta.packages | Where-Object name -eq 'webview2-com-sys'
        $loader = Join-Path (Split-Path $crate.manifest_path) 'x64\WebView2Loader.dll'
        if ((Get-FileHash $loader).Hash -ne '86545B66CDB0603BC26B626FB9AD610CB6E71F28D468F5EA66DF23B03DDA96D5') { throw 'Review WebView2 loader update and notices.' }
        foreach ($mode in 'debug','release') {
            $dir = Join-Path $target $mode
            New-Item -ItemType Directory -Force $dir | Out-Null
            Copy-Item -LiteralPath $loader -Destination $dir -Force
        }
    }
    if ($Verify) {
        Invoke-CargoChecked fmt --all --check
        Invoke-CargoChecked clippy --locked --workspace --all-targets '--' -D warnings
        Invoke-CargoChecked test --workspace --locked
        Invoke-CargoChecked audit
        Invoke-CargoChecked deny --locked check
    }
    Invoke-CargoChecked build --release --locked
    Get-FileHash (Join-Path $target 'release\nexora.exe')
} finally { Pop-Location }
