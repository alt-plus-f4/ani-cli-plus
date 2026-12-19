[CmdletBinding()]
param([switch]$WithMpv)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $out = Join-Path $PSScriptRoot 'target\windows'
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw 'Install Rust and the Visual Studio C++ build tools, then reopen PowerShell.'
    }
    cargo test --locked
    if ($LASTEXITCODE) { throw 'Tests failed' }
    cargo build --release --locked --target-dir target
    if ($LASTEXITCODE) { throw 'Build failed' }
    New-Item -ItemType Directory -Force $out | Out-Null
    Copy-Item target\release\ani.exe,ani.lua,LICENSE -Destination $out -Force
    Copy-Item mpv-ui -Destination $out -Recurse -Force
    if ($WithMpv) {
        $zip = Join-Path $PSScriptRoot 'target\mpv.zip'
        $sha = '8dd69cbab079086765fa5d873c09513b2834b85d146c1301718a757e8c0595ef'
        if (!(Test-Path $zip) -or (Get-FileHash $zip).Hash -ne $sha) {
            Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/mpv-player/mpv/releases/download/v0.42.0/mpv-v0.42.0-x86_64-pc-windows-msvc.zip' -OutFile $zip
        }
        if ((Get-FileHash $zip).Hash -ne $sha) { throw 'mpv checksum mismatch' }
        Expand-Archive -LiteralPath $zip -DestinationPath $out -Force
    }
    & "$out\ani.exe" --doctor
    if ($LASTEXITCODE) { throw 'Diagnostics failed' }
} finally {
    Pop-Location
}
