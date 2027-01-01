#requires -Version 5.1
[CmdletBinding()]
param([string] $Iscc = 'ISCC.exe', [switch] $Test)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $Iscc = (Get-Command $Iscc -ErrorAction Stop).Source
    $version = (Get-Content -LiteralPath 'Cargo.toml' | Select-String '^version = "(\d+\.\d+\.\d+)"$').Matches.Groups[1].Value
    if (!$version) { throw 'Expected a semantic version in Cargo.toml' }
    cargo test --locked --release -p neon-tokyo --test architecture
    if ($LASTEXITCODE) { throw 'Architecture checks failed' }
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=/build"+[char]31+"--remap-path-prefix=$pwd=/neon"
    cargo build --locked --release --bin neon-tokyo
    if ($LASTEXITCODE) { throw 'Release build failed' }
    if (!('NeonManifestCheck' -as [type])) {
        Add-Type -Path "$PSScriptRoot\ManifestCheck.cs" -ReferencedAssemblies System.Xml
    }
    [NeonManifestCheck]::Verify((Join-Path $pwd 'target\release\neon-tokyo.exe'))
    & "$PSScriptRoot\notices.ps1" -Check
    if (!( 'NeonArt' -as [type])) {
        Add-Type -Path "$PSScriptRoot\Art.cs" -ReferencedAssemblies System.Drawing
    }
    [NeonArt]::Generate((Join-Path $pwd 'target\art'))
    & $Iscc /Q "/DVersion=$version" "$PSScriptRoot\Neon.iss"
    if ($LASTEXITCODE) { throw 'Setup build failed' }
    Copy-Item -LiteralPath 'target\release\neon-tokyo.exe' -Destination 'dist\neon-tokyo.exe'
    $setupName = 'NeonTokyo-Setup-x64.exe'
    $manifestName = 'NeonTokyo-update.json'
    $setup = Get-Item -LiteralPath "dist\$setupName"
    if ($setup.Length -lt 2 -or $setup.Length -gt 64MB) { throw 'Setup exceeds updater size limits' }
    $digest = (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $manifest = [ordered]@{
        tag_name = "v$version"
        draft = $false
        prerelease = $false
        assets = @([ordered]@{ name = $setupName; size = $setup.Length; digest = "sha256:$digest" })
    } | ConvertTo-Json -Depth 5 -Compress
    [IO.File]::WriteAllText((Join-Path $pwd "dist\$manifestName"), $manifest, [Text.Encoding]::ASCII)
    $checksums = foreach ($name in $setupName, 'neon-tokyo.exe', $manifestName) {
        $hash = (Get-FileHash -LiteralPath "dist\$name" -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $name"
    }
    [IO.File]::WriteAllLines((Join-Path $pwd 'dist\SHA256SUMS.txt'), [string[]]$checksums, [Text.Encoding]::ASCII)
    if ($Test) { & "$PSScriptRoot\verify.ps1" -Iscc $Iscc -Version $version }
    $checksums
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    Pop-Location
}
