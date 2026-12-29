# Smoke-test the plans with the real installer in dry-run mode only.
$ErrorActionPreference = 'Stop'
$scriptPath = Join-Path (Split-Path -Parent $PSScriptRoot) 'install.ps1'
$dir = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'NeonTokyoRust'
function Get-NeonBinaryState {
    foreach ($file in 'neon-tokyo.exe','neon-tokyo.previous.exe') {
        $path = Join-Path $dir $file
        if (Test-Path -LiteralPath $path) { (Get-FileHash -LiteralPath $path).Hash }
    }
    (Get-Process -Name 'neon-tokyo' -ErrorAction SilentlyContinue).Id
}
$before = @(Get-NeonBinaryState)
& $scriptPath -WhatIf
& $scriptPath -Build -Autostart -WhatIf
& $scriptPath -MigrateFrom $PSScriptRoot -WhatIf
& $scriptPath -Rollback -WhatIf
$after = @(Get-NeonBinaryState)
if (($before -join ',') -ne ($after -join ',')) { throw 'Application or backup changed during dry run.' }
Write-Host 'Installer dry runs completed without changing either binary or restarting Neon.'
