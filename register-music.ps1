$ErrorActionPreference='Stop'
$dir="$env:LOCALAPPDATA\NeonTokyoRust"
$hostPath="$dir\ru.neontokyo.music.json"
if(!(Test-Path "$dir\neon-music.exe")){throw "Missing neon-music.exe"}
$manifest=@{name='ru.neontokyo.music';description='Neon Tokyo music controls';type='stdio';path="$dir\neon-music.exe";allowed_origins=@('chrome-extension://jdllgpomlnhdcbkbmcfjkokmcnfkoekl/')} | ConvertTo-Json
[IO.File]::WriteAllText($hostPath,$manifest,[Text.UTF8Encoding]::new($false))
New-Item 'HKCU:\Software\Google\Chrome\NativeMessagingHosts\ru.neontokyo.music' -Force -Value $hostPath | Out-Null
