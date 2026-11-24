# Delete build output in target\ that has not been used for N days (default 7). See sweep-target.sh for the reason.
#   scripts\sweep-target.ps1        # older than 7 days
#   scripts\sweep-target.ps1 3      # older than 3 days
param([int]$Days = 7)
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
cargo sweep --version *> $null
if ($LASTEXITCODE -ne 0) {
    Write-Error 'cargo-sweep is not installed. Install it once with: cargo install cargo-sweep'
    exit 1
}
cargo sweep --time $Days
