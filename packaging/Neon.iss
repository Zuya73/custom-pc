#ifndef Version
  #error Run packaging\build.ps1
#endif

#ifdef TestRoot
  #define Dest TestRoot + "\Приложение"
  #define Links TestRoot + "\Меню"
  #define StartupKey "Software\NeonTokyo.SetupTests\" + TestId + "\Startup"
  #define MusicKey "Software\NeonTokyo.SetupTests\" + TestId + "\Music"
  #define Product "NeonTokyoTest" + TestId
#else
  #define Dest "{localappdata}\NeonTokyoRust"
  #define Links "{userprograms}\Neon Tokyo"
  #define StartupKey "Software\Microsoft\Windows\CurrentVersion\Run"
  #define MusicKey "Software\Google\Chrome\NativeMessagingHosts\ru.neontokyo.music"
  #define Product "Zuya73.NeonTokyo"
#endif

[Setup]
AppId={#Product}
AppName=Neon Tokyo
AppPublisher=Zuya73
AppVersion={#Version}
VersionInfoVersion={#Version}.0
VersionInfoDescription=Установка Neon Tokyo для Windows 11
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.22000
PrivilegesRequired=lowest
DefaultDirName={#Dest}
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableWelcomePage=no
DisableReadyPage=no
AllowNoIcons=no
CloseApplications=no
RestartApplications=no
SetupMutex=Local\{#Product}.Setup
#ifdef TestRoot
CreateUninstallRegKey=no
OutputDir={#TestRoot}
OutputBaseFilename=SetupTest
#else
AppMutex=Local\NeonTokyoRustApp
OutputDir=..\dist
OutputBaseFilename=NeonTokyo-Setup-x64
#endif
UninstallDisplayIcon={app}\Neon.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern dark hidebevels
WizardBackColor=#171124
WizardImageBackColor=#171124
WizardImageFile=..\target\art\night.png
WizardSmallImageFile=..\target\art\logo.png
SetupIconFile=..\target\art\Neon.ico
WizardResizable=yes

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Messages]
WelcomeLabel1=Ваш рабочий стол%nв стиле Neon
WelcomeLabel2=Neon Tokyo  {#Version}    /    Windows 11%n%nПанель задач, меню «Пуск» и виджеты в одной цветовой гамме. Настройте их после запуска сочетанием Ctrl+Alt+N.%n%nПапка установки для текущего пользователя%n%LOCALAPPDATA%\NeonTokyoRust%n%nCtrl+Alt+F12 вернёт панель Windows.
WizardSelectTasks=Настройка Neon Tokyo
SelectTasksDesc=Выберите, как будет работать Neon на этом компьютере.
SelectTasksLabel2=Можно пропустить этот шаг. Для музыки добавьте расширение в свой профиль Chrome по инструкции после установки.
FinishedHeadingLabel=Neon Tokyo установлен
FinishedLabel=Откройте настройки сочетанием Ctrl+Alt+N. Чтобы вернуть обычную панель Windows и оставить виджеты, нажмите Ctrl+Alt+F12.
SetupAppRunningError=Закройте Neon Tokyo через его значок в трее и нажмите «ОК». Перед обновлением модуля музыки закройте вкладки Яндекс Музыки.
UninstallAppRunningError=Закройте Neon Tokyo через его значок в трее и закройте вкладки Яндекс Музыки. Затем нажмите «ОК».

[Tasks]
Name: startup; Description: "Запускать Neon Tokyo при входе в Windows"; GroupDescription: "Автозагрузка"; Flags: unchecked; Check: OfferStartup
Name: music; Description: "Яндекс Музыка для Google Chrome"; GroupDescription: "Дополнительный компонент"; Flags: unchecked

[Files]
Source: "{app}\neon-tokyo.exe"; DestDir: "{app}"; DestName: "neon-tokyo.previous.exe"; Flags: external ignoreversion skipifsourcedoesntexist; Check: IsNeonUpdate
Source: "..\target\release\neon-tokyo.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\art\Neon.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\Music.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\Start.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\showcase\desktop.png"; DestDir: "{app}\showcase"; Flags: ignoreversion
Source: "..\docs\showcase\start-search.png"; DestDir: "{app}\showcase"; Flags: ignoreversion
Source: "..\docs\gallery15.png"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\neon-music.exe"; DestDir: "{app}"; Check: IncludeMusic; Flags: ignoreversion
Source: "..\music-extension\manifest.json"; DestDir: "{app}\Music"; Check: IncludeMusic; Flags: ignoreversion
Source: "..\music-extension\player.js"; DestDir: "{app}\Music"; Check: IncludeMusic; Flags: ignoreversion
Source: "..\music-extension\worker.js"; DestDir: "{app}\Music"; Check: IncludeMusic; Flags: ignoreversion

[Icons]
Name: "{#Links}\Знакомство с Neon Tokyo"; Filename: "{app}\Start.html"
Name: "{#Links}\Neon Tokyo"; Filename: "{app}\neon-tokyo.exe"; IconFilename: "{app}\Neon.ico"; WorkingDir: "{app}"
Name: "{#Links}\Настройки Neon"; Filename: "{app}\neon-tokyo.exe"; Parameters: "--settings"; IconFilename: "{app}\Neon.ico"
Name: "{#Links}\Вернуть панель Windows"; Filename: "{app}\neon-tokyo.exe"; Parameters: "--stock"; IconFilename: "{app}\Neon.ico"
Name: "{#Links}\Подключить Яндекс Музыку"; Filename: "{app}\Music.html"; Check: IncludeMusic

[Registry]
Root: HKCU; Subkey: "{#StartupKey}"; ValueType: string; ValueName: "NeonTokyoSetup"; ValueData: """{app}\neon-tokyo.exe"""; Tasks: startup; Check: not IsNeonUpdate
Root: HKCU; Subkey: "{#MusicKey}"; ValueType: string; ValueName: ""; ValueData: "{app}\ru.neontokyo.music.json"; Check: IncludeMusic

#ifndef TestRoot
[Run]
Filename: "{app}\neon-tokyo.exe"; Parameters: "--installed"; WorkingDir: "{app}"; Flags: nowait; Check: IsNeonUpdate
Filename: "{app}\neon-tokyo.exe"; Parameters: "--installed"; Description: "Запустить Neon Tokyo"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\Music.html"; Description: "Открыть инструкцию для Яндекс Музыки"; Tasks: music; Flags: shellexec nowait postinstall skipifsilent
#endif

[Code]
const
  StartupKey = '{#StartupKey}';
  MusicKey = '{#MusicKey}';
  StartupValue = 'NeonTokyoSetup';

function StartupCommand: String;
begin
  Result := '"' + ExpandConstant('{app}\neon-tokyo.exe') + '"';
end;

function ManifestPath: String;
begin
  Result := ExpandConstant('{app}\ru.neontokyo.music.json');
end;

function IsNeonUpdate: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:NEONUPDATE|0}') = '1');
end;

function IncludeMusic: Boolean;
var
  Existing: String;
begin
  if IsNeonUpdate then begin
    Result := RegQueryStringValue(HKCU, MusicKey, '', Existing) and
      (CompareText(Existing, ManifestPath) = 0);
  end else
    Result := WizardIsTaskSelected('music');
end;

function OfferStartup: Boolean;
var
  Names: TArrayOfString;
  Value: String;
  I: Integer;
#ifndef TestRoot
  Service, Items, Shortcut: Variant;
  Info: TFindRec;
#endif
begin
  Result := False;
  if IsNeonUpdate then exit;
  if RegGetValueNames(HKCU, StartupKey, Names) then
    for I := 0 to GetArrayLength(Names) - 1 do begin
      if CompareText(Names[I], StartupValue) = 0 then begin
        if not RegQueryStringValue(HKCU, StartupKey, StartupValue, Value) or
           (CompareText(Value, StartupCommand) <> 0) then exit;
      end else if RegQueryStringValue(HKCU, StartupKey, Names[I], Value) and
        (Pos('neon-tokyo.exe', Lowercase(Value)) > 0) then exit;
    end;
#ifndef TestRoot
  try
    Service := CreateOleObject('Schedule.Service');
    Service.Connect();
    Items := Service.GetFolder('\').GetTasks(1);
    for I := 1 to Items.Count do begin
      Value := Items.Item(I).Name;
      if Pos('Neon Tokyo - S-1-', Value) = 1 then exit;
    end;
    Service := CreateOleObject('WScript.Shell');
    if FindFirst(ExpandConstant('{userstartup}\*.lnk'), Info) then try
      repeat
        Shortcut := Service.CreateShortcut(ExpandConstant('{userstartup}\') + Info.Name);
        Value := Shortcut.TargetPath;
        if CompareText(ExtractFileName(Value), 'neon-tokyo.exe') = 0 then exit;
      until not FindNext(Info);
    finally
      FindClose(Info);
    end;
  except
    Log('Cannot check existing logon tasks. Skipping autostart.');
    exit;
  end;
#endif
  Result := True;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Existing: String;
begin
  Result := '';
  if CompareText(ExpandConstant('{app}'), ExpandConstant('{#Dest}')) <> 0 then
    Result := 'Устанавливайте Neon Tokyo в стандартную папку текущего пользователя.'
  else if IncludeMusic and RegValueExists(HKCU, MusicKey, '') and
    (not RegQueryStringValue(HKCU, MusicKey, '', Existing) or
    (CompareText(Existing, ManifestPath) <> 0)) then
    Result := 'Chrome использует другой модуль музыки Neon. Снимите отметку для Яндекс Музыки или сначала удалите прежнюю регистрацию.'
  else if not IsNeonUpdate and WizardIsTaskSelected('startup') and not OfferStartup then
    Result := 'Обнаружена другая запись автозапуска. Установите Neon без автозапуска.';
end;

procedure ClearStartup;
var
  Existing: String;
begin
  if RegQueryStringValue(HKCU, StartupKey, StartupValue, Existing) and
    (CompareText(Existing, StartupCommand) = 0) then
    RegDeleteValue(HKCU, StartupKey, StartupValue);
end;

procedure CurStepChanged(Step: TSetupStep);
var
  ExePath, Json: String;
begin
  if Step <> ssPostInstall then exit;
  if not IsNeonUpdate and not WizardIsTaskSelected('startup') then ClearStartup;
  if not IncludeMusic then exit;
  ExePath := ExpandConstant('{app}\neon-music.exe');
  StringChangeEx(ExePath, '\', '\\', True);
  Json := '{"name":"ru.neontokyo.music","description":"Neon Tokyo music controls",' +
    '"type":"stdio","path":"' + ExePath + '",' +
    '"allowed_origins":["chrome-extension://jdllgpomlnhdcbkbmcfjkokmcnfkoekl/"]}';
  if not SaveStringToFile(ManifestPath, Utf8Encode(Json), False) then
    RaiseException('Не удалось записать файл подключения Chrome. Закройте вкладки плеера и повторите установку.');
  if not SaveStringToFile(ExpandConstant('{app}\music.setup'), '1', False) then
    RaiseException('Не удалось сохранить состояние установки модуля Chrome.');
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Existing, Marker: String;
begin
  if Step <> usUninstall then exit;
  ClearStartup;
  Marker := ExpandConstant('{app}\music.setup');
  if not FileExists(Marker) then exit;
  if RegQueryStringValue(HKCU, MusicKey, '', Existing) and
    (CompareText(Existing, ManifestPath) = 0) then begin
    RegDeleteValue(HKCU, MusicKey, '');
    RegDeleteKeyIfEmpty(HKCU, MusicKey);
  end;
  DeleteFile(ManifestPath);
  DeleteFile(Marker);
end;
