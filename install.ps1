#requires -Version 5.1
<#
.SYNOPSIS
Install Neon Tokyo for the current Windows user, or swap back to the last build.
.EXAMPLE
.\install.ps1 -Build -Autostart -WhatIf
.EXAMPLE
.\install.ps1 -Rollback
.NOTES
No elevation. Keeps profiles, lyrics, music bridge and settings in place.
-MigrateFrom imports missing settings and profiles only, never executable files.
A rollback swaps binaries. Existing preferences are preserved; an exact snapshot
from the previous upgrade is retained as settings.preinstall.json.
#>
[CmdletBinding(SupportsShouldProcess=$true, DefaultParameterSetName='Install')]
param(
    [Parameter(ParameterSetName='Install')] [switch] $Build,
    [Parameter(ParameterSetName='Install')] [switch] $Autostart,
    [Parameter(ParameterSetName='Install')] [string] $MigrateFrom,
    [Parameter(Mandatory=$true,ParameterSetName='Rollback')] [switch] $Rollback
)
$ErrorActionPreference = 'Stop'
$root = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'NeonTokyoRust'
$exe = Join-Path $root 'neon-tokyo.exe'
$backup = Join-Path $root 'neon-tokyo.previous.exe'
$settings = Join-Path $root 'settings.json'
$source = Join-Path $PSScriptRoot 'target\release\neon-tokyo.exe'
$label = 'Install Neon Tokyo'
if ($Rollback) {
    $source = $backup
    $label = 'Roll back Neon Tokyo'
} elseif ($Build) {
    $label = 'Build and install Neon Tokyo'
} elseif (!(Test-Path -LiteralPath $source -PathType Leaf)) {
    $source = Join-Path $PSScriptRoot 'neon-tokyo.exe'
}

function Test-NeonStartup {
    $sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
    $name = "Neon Tokyo - $sid"
    # Fail closed if Task Scheduler cannot be queried. A second logon
    # registration can start two copies before the tray is ready.
    $task = Get-ScheduledTask -TaskPath '\' -ErrorAction Stop | Where-Object TaskName -eq $name
    if ($task) { Write-Host "Keeping scheduled task: $name"; return $true }
    $run = Get-Item -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue
    if ($run) {
        foreach ($key in $run.GetValueNames()) {
            if ($run.GetValue($key) -match '(?i)neon-tokyo\.exe') {
                Write-Host "Keeping startup entry: $key"
                return $true
            }
        }
        if ($run.GetValueNames() -contains 'NeonTokyoRust') { throw 'Another app owns the NeonTokyoRust Run value.' }
    }
    $startup = [Environment]::GetFolderPath('Startup')
    if (Test-Path -LiteralPath $startup) {
        foreach ($link in Get-ChildItem -LiteralPath $startup -Filter '*.lnk') {
            $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link.FullName)
            if ($shortcut.TargetPath -eq $exe) { Write-Host 'Keeping existing Startup shortcut'; return $true }
        }
    }
    return $false
}

function Stop-NeonGracefully([Diagnostics.Process] $Process) {
    if (!$Process -or $Process.HasExited) { return }
    $control = Start-Process -FilePath $exe -ArgumentList '--stop' -WindowStyle Hidden -PassThru
    if (!$control.WaitForExit(5000) -or $control.ExitCode -ne 0 -or !$Process.WaitForExit(8000)) {
        throw 'Neon did not close normally. Close it from the tray and retry.'
    }
}

function Start-NeonChecked {
    # The explicit argument suppresses consumption of any old pending update.
    $app = Start-Process -FilePath $exe -WorkingDirectory $root -ArgumentList '--installed' -WindowStyle Hidden -PassThru
    if ($app.WaitForExit(3500)) { throw "Neon exited on startup ($($app.ExitCode))." }
    [Threading.Mutex]$mutex = $null
    if (![Threading.Mutex]::TryOpenExisting('Local\NeonTokyoRustApp',[ref]$mutex)) {
        Stop-NeonGracefully $app
        throw 'The application did not acquire its instance lock.'
    }
    $mutex.Dispose()
    return $app
}

$addStartup = $Autostart -and !(Test-NeonStartup)
$plan = "$label from $source"
if ($MigrateFrom) { $plan += "; import missing preferences from $MigrateFrom" }
if ($addStartup) { $plan += '; add HKCU startup' }
if (!$PSCmdlet.ShouldProcess($exe, $plan)) { return }

if ($Build) {
    Push-Location -LiteralPath $PSScriptRoot
    try {
        & cargo build --release --locked --bin neon-tokyo --target-dir (Join-Path $PSScriptRoot 'target')
        if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
    } finally { Pop-Location }
}
if (!(Test-Path -LiteralPath $source -PathType Leaf)) { throw "Missing $source" }
if ($MigrateFrom -and !(Test-Path -LiteralPath $MigrateFrom -PathType Container)) { throw 'Missing migration directory.' }
if ($MigrateFrom) { $MigrateFrom = (Get-Item -LiteralPath $MigrateFrom).FullName }
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
$running = @(Get-Process -Name 'neon-tokyo' -ErrorAction SilentlyContinue | Where-Object SessionId -eq $session)
if ($running.Count -gt 1 -or ($running.Count -and $running[0].Path -ne $exe)) {
    throw 'Close all other copies of Neon Tokyo before installing.'
}

[IO.Directory]::CreateDirectory($root) | Out-Null
$staged = Join-Path $root ([IO.Path]::GetRandomFileName())
$old = Join-Path $root ([IO.Path]::GetRandomFileName())
$hadExe = Test-Path -LiteralPath $exe -PathType Leaf
$swapped = $false
$closed = $false
$started = $null
$registered = $false
$runPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
try {
    [IO.File]::Copy($source,$staged)
    if ((Get-FileHash -LiteralPath $source).Hash -ne (Get-FileHash -LiteralPath $staged).Hash) { throw 'Staging verification failed.' }
    if ($MigrateFrom) {
        foreach ($name in 'settings.json','profile-1.json','profile-2.json','profile-3.json') {
            $original = Join-Path $MigrateFrom $name
            $dest = Join-Path $root $name
            if ((Test-Path -LiteralPath $original -PathType Leaf) -and !(Test-Path -LiteralPath $dest)) {
                Get-Content -LiteralPath $original -Encoding UTF8 -Raw | ConvertFrom-Json | Out-Null
                [IO.File]::Copy($original,$dest)
            }
        }
    }
    if ($running.Count) { Stop-NeonGracefully $running[0]; $closed = $true }
    if (!$Rollback -and (Test-Path -LiteralPath $settings -PathType Leaf)) {
        [IO.File]::Copy($settings,(Join-Path $root 'settings.preinstall.json'),$true)
    }
    if ($hadExe) { [IO.File]::Replace($staged,$exe,$old) }
    else { [IO.File]::Move($staged,$exe) }
    $swapped = $true
    $started = Start-NeonChecked
    if ($addStartup) {
        if (!(Test-Path -LiteralPath $runPath)) { New-Item -Path $runPath | Out-Null }
        New-ItemProperty -LiteralPath $runPath -Name NeonTokyoRust -Value ('"'+$exe+'"') -PropertyType String | Out-Null
        $registered = $true
    }
    if ($hadExe) {
        if (Test-Path -LiteralPath $backup) { [IO.File]::Replace($old,$backup,$staged) }
        else { [IO.File]::Move($old,$backup) }
    }
    Write-Host "Neon Tokyo is running: $exe"
} catch {
    $problem = $_
    if ($registered) { Remove-ItemProperty -LiteralPath $runPath -Name NeonTokyoRust }
    if ($started) { Stop-NeonGracefully $started }
    if ($swapped) {
        if ($hadExe) { [IO.File]::Replace($old,$exe,$staged) }
        else { Remove-Item -LiteralPath $exe }
    }
    if ($closed) { Start-NeonChecked | Out-Null }
    throw $problem
} finally {
    if (Test-Path -LiteralPath $staged -PathType Leaf) { Remove-Item -LiteralPath $staged }
}
