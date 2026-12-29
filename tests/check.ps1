#requires -Version 5.1
# Run from any directory. Live network, device and desktop tests remain opt-in.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo fmt --all -- --check
    if ($LASTEXITCODE) { throw 'Formatting check failed' }

    # Building the entire workspace can mask missing Windows feature flags.
    foreach ($package in 'neon-core', 'neon-settings', 'neon-platform') {
        cargo check --locked --all-targets -p $package
        if ($LASTEXITCODE) { throw "Isolated build failed for $package" }
    }
    cargo clippy --locked --release --workspace --all-targets -- -D warnings
    if ($LASTEXITCODE) { throw 'Clippy failed' }
    cargo test --locked --release --workspace --all-targets -- --test-threads=1
    if ($LASTEXITCODE) { throw 'Tests failed' }
    cargo build --locked --release --bin neon-tokyo
    if ($LASTEXITCODE) { throw 'Release build failed' }
    & "$PSScriptRoot\installer-whatif.ps1"
} finally {
    Pop-Location
}
