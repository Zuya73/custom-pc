#requires -Version 5.1
# Test build uses unique paths, no production registry keys, launch actions or real shell links.
param([Parameter(Mandatory)][string]$Iscc, [Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$id = [guid]::NewGuid().ToString('N')
$root = Join-Path $pwd "target\setup-test-$id"
$app = Join-Path $root 'Приложение'
$key = "HKCU:\Software\NeonTokyo.SetupTests\$id"
$setup = Join-Path $root 'SetupTest.exe'
$uninstall = Join-Path $app 'unins000.exe'
function Invoke-SetupCheck([string]$File, [string]$Options, [switch]$ExpectFailure) {
    $log = Join-Path $root ("run-" + [guid]::NewGuid() + ".log")
    $process = Start-Process -FilePath $File -ArgumentList ('/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG="' + $log + '" ' + $Options) -WindowStyle Hidden -Wait -PassThru
    if (($process.ExitCode -ne 0) -ne $ExpectFailure.IsPresent) {
        throw "Unexpected exit $($process.ExitCode) in $log"
    }
}
function Assert-Neon([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
}
New-Item -ItemType Directory -Path $root | Out-Null
& $Iscc /Q "/DVersion=$Version" "/DTestRoot=$root" "/DTestId=$id" "$PSScriptRoot\Neon.iss"
if ($LASTEXITCODE) { throw 'Test setup build failed' }
Invoke-SetupCheck $setup ''
Assert-Neon (Test-Path -LiteralPath "$app\neon-tokyo.exe") 'Missing app'
Assert-Neon (!(Test-Path -LiteralPath "$app\Music")) 'Unexpected Chrome module'
Assert-Neon (!(Test-Path -LiteralPath $key)) 'Unexpected registration'
Assert-Neon (Test-Path -LiteralPath "$root\Меню\Neon Tokyo.lnk") 'Missing link'
Invoke-SetupCheck $setup '/NEONUPDATE=1'
Assert-Neon (!(Test-Path -LiteralPath "$app\Music")) 'Update enabled Chrome module'
Assert-Neon (!(Test-Path -LiteralPath $key)) 'Update enabled autostart'
[IO.File]::WriteAllText("$app\settings.json",'{"keep":true}')
Invoke-SetupCheck $setup '/TASKS="music,startup"'
foreach ($file in 'neon-tokyo.exe','neon-music.exe') {
    Assert-Neon ((Get-FileHash "$app\$file").Hash -eq (Get-FileHash "target\release\$file").Hash) "Bad $file"
    $bytes = [IO.File]::ReadAllBytes("$app\$file")
    foreach ($enc in [Text.Encoding]::UTF8, [Text.Encoding]::Unicode) {
        Assert-Neon (!$enc.GetString($bytes).Contains($env:USERPROFILE)) "Build profile in $file"
    }
}
foreach ($file in 'Start.html','Music.html','gallery15.png','showcase\desktop.png','showcase\start-search.png','THIRD_PARTY_NOTICES.txt') {
    Assert-Neon ((Get-FileHash "$app\$file").Hash -eq (Get-FileHash "docs\$file").Hash) "Bad offline asset $file"
}
foreach ($page in 'Start.html','Music.html') {
    $html = [IO.File]::ReadAllText("$app\$page")
    foreach ($match in [regex]::Matches($html,'(src|href)="([^"]+)"')) {
        $ref = $match.Groups[2].Value
        if ($ref -notmatch '^https://') { Assert-Neon (Test-Path -LiteralPath "$app\$ref") "Broken link: $ref" }
    }
}
Assert-Neon (Test-Path -LiteralPath "$root\Меню\Подключить Яндекс Музыку.lnk") 'No Music shortcut'
$bridge = "$app\ru.neontokyo.music.json"
Assert-Neon ((Get-Item "$key\Music").GetValue('') -eq $bridge) 'Wrong registration'
Assert-Neon ((Get-Item "$key\Startup").GetValue('NeonTokyoSetup') -eq ('"'+$app+'\neon-tokyo.exe"')) 'Autostart path'
$content = ConvertFrom-Json ([IO.File]::ReadAllText($bridge))
Assert-Neon ($content.path -ceq "$app\neon-music.exe") 'Wrong UTF-8 path'
$manifest = ConvertFrom-Json ([IO.File]::ReadAllText("$app\Music\manifest.json"))
$sha = [Security.Cryptography.SHA256]::Create()
try { $digest = $sha.ComputeHash([Convert]::FromBase64String($manifest.key)) } finally { $sha.Dispose() }
$extensionId = -join ($digest[0..15] | ForEach-Object { [char](97 + ($_ -shr 4)); [char](97 + ($_ -band 15)) })
Assert-Neon ($content.allowed_origins.Count -eq 1 -and $content.allowed_origins[0] -ceq "chrome-extension://$extensionId/") 'Wrong extension ID'
Assert-Neon ((Get-ChildItem "$app\Music" -Force).Count -eq 3) 'Unexpected extension files'
foreach ($file in 'manifest.json','worker.js','player.js') {
    Assert-Neon ((Get-FileHash "$app\Music\$file").Hash -eq (Get-FileHash "music-extension\$file").Hash) "Bad $file"
}
Assert-Neon ((Get-FileHash "$app\Music.html").Hash -eq (Get-FileHash "docs\Music.html").Hash) 'Offline guide'
$before=(Get-FileHash "$app\neon-tokyo.exe").Hash
[IO.File]::WriteAllText("$app\Music\worker.js",'old version')
Invoke-SetupCheck $setup '/NEONUPDATE=1'
Assert-Neon ((Get-FileHash "$app\neon-tokyo.previous.exe").Hash -eq $before) 'No backup from update'
Assert-Neon ((Get-FileHash "$app\Music\worker.js").Hash -eq (Get-FileHash "music-extension\worker.js").Hash) 'Update did not include existing Chrome bridge'
Assert-Neon ((Get-Item "$key\Startup").GetValue('NeonTokyoSetup') -eq ('"'+$app+'\neon-tokyo.exe"')) 'Update changed autostart'
Assert-Neon (([IO.File]::ReadAllText("$app\settings.json")) -ceq '{"keep":true}') 'Update changed preferences'
Invoke-SetupCheck $setup '/TASKS="music,!startup"'
Assert-Neon ($null -eq (Get-Item "$key\Startup").GetValue('NeonTokyoSetup')) 'Autostart not disabled'
Invoke-SetupCheck $uninstall ''
Assert-Neon (!(Test-Path "$app\neon-tokyo.exe") -and !(Test-Path $bridge) -and !(Test-Path "$key\Music")) 'Uninstall incomplete'
Assert-Neon (([IO.File]::ReadAllText("$app\settings.json")) -ceq '{"keep":true}') 'Settings changed'
Invoke-SetupCheck $setup '/TASKS="music,startup"'
Set-Item -LiteralPath "$key\Music" -Value 'foreign-host.json'
Set-ItemProperty -LiteralPath "$key\Startup" -Name NeonTokyoSetup -Value 'foreign.exe'
Invoke-SetupCheck $setup '/TASKS="music"' -ExpectFailure
Invoke-SetupCheck $uninstall ''
Assert-Neon ((Get-Item "$key\Music").GetValue('') -eq 'foreign-host.json') 'Overwrote foreign host'
Assert-Neon ((Get-Item "$key\Startup").GetValue('NeonTokyoSetup') -eq 'foreign.exe') 'Overwrote foreign startup'
if ($key -match '^HKCU:\\Software\\NeonTokyo\.SetupTests\\[a-f0-9]{32}$') {
    Remove-Item -LiteralPath $key -Recurse -Force
}
Write-Host "Setup checks passed. Logs in $root"
