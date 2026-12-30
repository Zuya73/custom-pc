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
try {
    Invoke-SetupCheck $setup ''
    Assert-Neon (Test-Path -LiteralPath "$app\neon-tokyo.exe") 'Missing app'
    Assert-Neon (!(Test-Path -LiteralPath "$app\Music")) 'Unexpected Chrome module'
    Assert-Neon (!(Test-Path -LiteralPath $key)) 'Unexpected registration'
    Assert-Neon (Test-Path -LiteralPath "$root\Меню\Neon Tokyo.lnk") 'Missing link'
    Invoke-SetupCheck $setup '/NEONUPDATE=1'
    Assert-Neon (!(Test-Path -LiteralPath "$app\Music")) 'Update enabled Chrome module'
    Assert-Neon (!(Test-Path -LiteralPath $key)) 'Update enabled autostart'
    [IO.File]::WriteAllText("$app\settings.json",'{"keep":true}')
    Invoke-SetupCheck $setup '/TASKS="startup"'
    $file = 'neon-tokyo.exe'
    Assert-Neon ((Get-FileHash "$app\$file").Hash -eq (Get-FileHash "target\release\$file").Hash) "Bad $file"
    $bytes = [IO.File]::ReadAllBytes("$app\$file")
    foreach ($enc in [Text.Encoding]::UTF8, [Text.Encoding]::Unicode) {
        Assert-Neon (!$enc.GetString($bytes).Contains($env:USERPROFILE)) "Build profile in $file"
    }
    foreach ($file in 'Start.html','gallery15.png','showcase\desktop.png','showcase\start-search.png','THIRD_PARTY_NOTICES.txt') {
        Assert-Neon ((Get-FileHash "$app\$file").Hash -eq (Get-FileHash "docs\$file").Hash) "Bad offline asset $file"
    }
    $bridge = "$app\ru.neontokyo.music.json"
    $link = "$root\Меню\Подключить Яндекс Музыку.lnk"
    $hostFile = "$app\neon-music.exe"
    $legacy = 'neon-music.exe','music.setup','Music.html','ru.neontokyo.music.json','Music\manifest.json','Music\worker.js','Music\player.js'
    foreach ($name in $legacy) { Assert-Neon (!(Test-Path -LiteralPath "$app\$name")) "Unexpected $name" }
    Assert-Neon (!(Test-Path -LiteralPath $link)) 'Unexpected shortcut'
    Assert-Neon ((Get-Item "$key\Startup").GetValue('NeonTokyoSetup') -eq ('"'+$app+'\neon-tokyo.exe"')) 'Autostart path'

    function Set-LegacyFixture {
        [IO.Directory]::CreateDirectory("$app\Music") | Out-Null
        foreach ($name in $legacy) { [IO.File]::WriteAllText("$app\$name",'1') }
        $json = @{name='ru.neontokyo.music';path=$hostFile;allowed_origins=@('chrome-extension://jdllgpomlnhdcbkbmcfjkokmcnfkoekl/')} | ConvertTo-Json
        [IO.File]::WriteAllText($bridge, $json)
        New-Item -Path "$key\Music" -Force -Value $bridge | Out-Null
        $shell = New-Object -ComObject WScript.Shell
        $shortcut = $shell.CreateShortcut($link)
        $shortcut.TargetPath = "$app\Music.html"
        $shortcut.Save()
    }
    Set-LegacyFixture
    Assert-Neon ((Get-FileHash "$app\Wallpapers\Mazda RX-7.jpg").Hash -eq (Get-FileHash 'assets\wallpapers\Mazda RX-7.jpg').Hash) 'Missing or invalid bundled wallpaper'
    $before = (Get-FileHash "$app\neon-tokyo.exe").Hash
    [IO.File]::WriteAllText("$app\Music\personal.txt",'keep')
    $locked = [IO.File]::Open($hostFile, 'Open', 'Read', 'None')
    try {
        Invoke-SetupCheck $setup '/NEONUPDATE=1' -ExpectFailure
        Assert-Neon ((Get-Item "$key\Music").GetValue('') -eq $bridge) 'Changed registration with busy host'
        Assert-Neon (Test-Path -LiteralPath $link) 'Removed link with busy host'
    } finally { $locked.Dispose() }
    Invoke-SetupCheck $setup '/NEONUPDATE=1'
    foreach ($name in $legacy) { Assert-Neon (!(Test-Path -LiteralPath "$app\$name")) "Legacy file left: $name" }
    Assert-Neon (!(Test-Path -LiteralPath $link)) 'Old shortcut still present'
    Assert-Neon (!(Test-Path -LiteralPath "$key\Music")) 'Old registration still present'
    Assert-Neon ([IO.File]::ReadAllText("$app\Music\personal.txt") -ceq 'keep') 'Deleted unrelated file'
    Assert-Neon ((Get-FileHash "$app\neon-tokyo.previous.exe").Hash -eq $before) 'No backup from update'
    Assert-Neon ((Get-Item "$key\Startup").GetValue('NeonTokyoSetup') -eq ('"'+$app+'\neon-tokyo.exe"')) 'Update changed autostart'
    Assert-Neon (([IO.File]::ReadAllText("$app\settings.json")) -ceq '{"keep":true}') 'Update changed preferences'

    $html = [IO.File]::ReadAllText("$app\Start.html")
    foreach ($match in [regex]::Matches($html,'(src|href)="([^"]+)"')) {
        $ref = $match.Groups[2].Value
        if ($ref.StartsWith('#')) {
            Assert-Neon ($html.Contains('id="' + $ref.Substring(1) + '"')) "Broken anchor: $ref"
        } elseif ($ref -notmatch '^https://') {
            Assert-Neon (Test-Path -LiteralPath "$app\$ref") "Broken link: $ref"
        }
    }
    # A manual host registration predating the marker only covered the EXE and JSON.
    Set-LegacyFixture
    Remove-Item -LiteralPath "$app\music.setup"
    Invoke-SetupCheck $setup '/NEONUPDATE=1'
    Assert-Neon (!(Test-Path $hostFile) -and !(Test-Path $bridge) -and !(Test-Path "$key\Music")) 'Manual registration left'
    Assert-Neon (Test-Path -LiteralPath "$app\Music\player.js") 'Removed file without installer marker'

    # Normal setup must also migrate. A registration, shortcut or startup pointing elsewhere is not ours.
    Set-LegacyFixture
    Set-Item -LiteralPath "$key\Music" -Value 'foreign-host.json'
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($link)
    $shortcut.TargetPath = "$app\settings.json"
    $shortcut.Save()
    Invoke-SetupCheck $setup '/TASKS="!startup"'
    Assert-Neon ($null -eq (Get-Item "$key\Startup").GetValue('NeonTokyoSetup')) 'Autostart not disabled'
    Assert-Neon (!(Test-Path $hostFile) -and !(Test-Path $bridge)) 'Manual setup did not clean up'
    Assert-Neon ($shell.CreateShortcut($link).TargetPath -eq "$app\settings.json") 'Removed foreign shortcut'
    [IO.File]::WriteAllText($hostFile,'foreign')
    Set-ItemProperty -LiteralPath "$key\Startup" -Name NeonTokyoSetup -Value 'foreign.exe'
    Invoke-SetupCheck $setup '/NEONUPDATE=1'
    Invoke-SetupCheck $uninstall ''
    Assert-Neon ($shell.CreateShortcut($link).TargetPath -eq "$app\settings.json") 'Uninstaller removed foreign shortcut'
    Assert-Neon (!(Test-Path "$app\neon-tokyo.exe")) 'Uninstall incomplete'
    Assert-Neon (([IO.File]::ReadAllText("$app\settings.json")) -ceq '{"keep":true}') 'Settings changed'
    Assert-Neon ([IO.File]::ReadAllText($hostFile) -ceq 'foreign') 'Deleted unrelated EXE'
    Assert-Neon ((Get-Item "$key\Music").GetValue('') -eq 'foreign-host.json') 'Overwrote foreign host'
    Assert-Neon ((Get-Item "$key\Startup").GetValue('NeonTokyoSetup') -eq 'foreign.exe') 'Overwrote foreign startup'
} finally {
    # Never recursively remove registry keys, even in the isolated test tree.
    if ($key -match '^HKCU:\\Software\\NeonTokyo\.SetupTests\\[a-f0-9]{32}$') {
        foreach ($part in "$key\Music","$key\Startup",$key) {
            if ((Test-Path -LiteralPath $part) -and (Get-Item -LiteralPath $part).SubKeyCount -eq 0) {
                Remove-Item -LiteralPath $part -Confirm:$false
            }
        }
    }
}
Write-Host "Setup checks passed. Logs in $root"
