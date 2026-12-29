# Start the installed copy in a temporary, non-persistent configuration.
$ErrorActionPreference = 'Stop'
$exe = Join-Path $env:LOCALAPPDATA 'NeonTokyoRust\neon-tokyo.exe'
if (!(Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Neon Tokyo is not installed' }
$active = @(Get-Process -Name neon-tokyo -ErrorAction SilentlyContinue)
if ($active.Count -gt 1 -or ($active.Count -and $active[0].Path -ne $exe)) {
    throw 'Close other Neon Tokyo instances first'
}
if ($active.Count) {
    Start-Process -FilePath $exe -ArgumentList '--stop' -WindowStyle Hidden -Wait
    if (!$active[0].WaitForExit(7000)) { throw 'Neon Tokyo is still running' }
}
Start-Process -FilePath $exe -ArgumentList '--safe-mode' -WindowStyle Hidden