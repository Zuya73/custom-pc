#ifndef Version
  #error Run packaging\build.ps1
#endif

#ifdef TestRoot
  #ifdef TestBinary
    #define AppBinary TestBinary
  #endif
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
#ifndef AppBinary
  #define AppBinary "..\target\release\neon-tokyo.exe"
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
; Never replay an older uninstall log against replacement files or links
; that no longer belong to Neon after migration.
UninstallLogMode=overwrite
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
SelectTasksLabel2=При желании вы сможете включить автозапуск позже.
FinishedHeadingLabel=Neon Tokyo установлен
FinishedLabel=Откройте настройки сочетанием Ctrl+Alt+N. Чтобы вернуть обычную панель Windows и оставить виджеты, нажмите Ctrl+Alt+F12.
SetupAppRunningError=Закройте Neon Tokyo через его значок в трее и нажмите «ОК».
UninstallAppRunningError=Закройте Neon Tokyo через его значок в трее и нажмите «ОК».

[Tasks]
Name: startup; Description: "Запускать Neon Tokyo при входе в Windows"; GroupDescription: "Автозагрузка"; Flags: unchecked; Check: OfferStartup

[Files]
Source: "..\assets\wallpapers\Mazda RX-7.jpg"; DestDir: "{app}\Wallpapers"; Flags: onlyifdoesntexist
Source: "{app}\neon-tokyo.exe"; DestDir: "{app}"; DestName: "neon-tokyo.previous.exe"; Flags: external ignoreversion skipifsourcedoesntexist; Check: IsNeonUpdate
Source: "{#AppBinary}"; DestDir: "{app}"; DestName: "neon-tokyo.exe"; Flags: ignoreversion
Source: "..\target\art\Neon.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\Start.html"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\showcase\desktop.png"; DestDir: "{app}\showcase"; Flags: ignoreversion
Source: "..\docs\showcase\start-search.png"; DestDir: "{app}\showcase"; Flags: ignoreversion
Source: "..\docs\gallery15.png"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{#Links}\Знакомство с Neon Tokyo"; Filename: "{app}\Start.html"
Name: "{#Links}\Neon Tokyo"; Filename: "{app}\neon-tokyo.exe"; IconFilename: "{app}\Neon.ico"; WorkingDir: "{app}"
Name: "{#Links}\Настройки Neon"; Filename: "{app}\neon-tokyo.exe"; Parameters: "--settings"; IconFilename: "{app}\Neon.ico"
Name: "{#Links}\Вернуть панель Windows"; Filename: "{app}\neon-tokyo.exe"; Parameters: "--stock"; IconFilename: "{app}\Neon.ico"

[Registry]
Root: HKCU; Subkey: "{#StartupKey}"; ValueType: string; ValueName: "NeonTokyoSetup"; ValueData: """{app}\neon-tokyo.exe"""; Tasks: startup; Check: not IsNeonUpdate

#ifndef TestRoot
[Run]
Filename: "{app}\neon-tokyo.exe"; Parameters: "--installed"; Description: "Запустить Neon Tokyo"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent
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

// Migration only. Never enumerate browser profiles, launch Chrome, or remove a
// directory tree. Only process the named files from the previous installer.
function Attributes(Path: String): LongWord;
  external 'GetFileAttributesW@kernel32.dll stdcall';
function OpenExisting(Path: String; Access, Share, Security, Disposition, Flags, Template: LongWord): Integer;
  external 'CreateFileW@kernel32.dll stdcall';
function ReleaseFile(Handle: Integer): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function Plain(Path: String): Boolean;
begin
  Result := (Attributes(Path) and $400) = 0; // No reparse points
end;

#include "Health.iss"

function RegisteredHere: Boolean;
var
  Value: String;
begin
  Result := RegQueryStringValue(HKCU, MusicKey, '', Value) and
    (CompareText(Value, ManifestPath) = 0);
end;

function HasMarker: Boolean;
var
  Path: String;
  Data: AnsiString;
begin
  Path := ExpandConstant('{app}\music.setup');
  Result := Plain(Path) and LoadStringFromFile(Path, Data) and (Data = '1');
end;

function LegacyHost: Boolean;
var
  Data: AnsiString;
  ExePath, Body: String;
begin
  Result := HasMarker;
  if Result then exit;
  // Early manual installs had no marker. Require both the registration
  // and a manifest for this exact host and extension.
  if not RegisteredHere or not Plain(ManifestPath) then exit;
  if not LoadStringFromFile(ManifestPath, Data) then exit;
  Body := Utf8Decode(Data);
  ExePath := ExpandConstant('{app}\neon-music.exe');
  StringChangeEx(ExePath, '\', '\\', True);
  Result := (Pos('"ru.neontokyo.music"', Body) > 0) and
    (Pos('"chrome-extension://jdllgpomlnhdcbkbmcfjkokmcnfkoekl/"', Body) > 0) and
    (Pos('"' + ExePath + '"', Body) > 0);
end;

function HostBusy: Boolean;
var
  Path: String;
  H: Integer;
begin
  Result := False;
  Path := ExpandConstant('{app}\neon-music.exe');
  if not FileExists(Path) or not Plain(Path) or not LegacyHost then exit;
  // OPEN_EXISTING, GENERIC_WRITE | DELETE. Don't write or terminate the host.
  H := OpenExisting(Path, $40010000, 7, 0, 3, 0, 0);
  Result := H = -1;
  if not Result then ReleaseFile(H);
end;

function RemoveLegacyFile(Path: String): Boolean;
begin
  Result := True;
  if FileExists(Path) and Plain(Path) then Result := DeleteFile(Path);
end;

procedure RemoveOldLink(Guide: String);
var
  Path, Target: String;
  Shell, Link: Variant;
begin
  if not Plain(ExpandConstant('{#Links}')) then exit;
  Path := ExpandConstant('{#Links}\Подключить Яндекс Музыку.lnk');
  if not FileExists(Path) or not Plain(Path) then exit;
  try
    Shell := CreateOleObject('WScript.Shell');
    Link := Shell.CreateShortcut(Path);
    Target := Link.TargetPath;
    if CompareText(Target, Guide) = 0 then RemoveLegacyFile(Path);
  except
    Log('Leaving unrecognized shortcut intact.');
  end;
end;

procedure CleanupLegacy;
var
  Folder, Guide, Digest: String;
  Marked: Boolean;
begin
  if not Plain(ExpandConstant('{app}')) then exit;
  Marked := HasMarker;
  if LegacyHost then begin
    if not RemoveLegacyFile(ExpandConstant('{app}\neon-music.exe')) then
      RaiseException('Закройте вкладки прежнего плеера и повторите установку.');
    Folder := ExpandConstant('{app}\Music');
    if Marked and Plain(Folder) then begin
      if not RemoveLegacyFile(Folder + '\manifest.json') or
         not RemoveLegacyFile(Folder + '\player.js') or
         not RemoveLegacyFile(Folder + '\worker.js') then
        RaiseException('Закройте вкладки прежнего плеера и повторите установку.');
      RemoveDir(Folder); // Only if empty
    end;
    if not RemoveLegacyFile(ManifestPath) then
      RaiseException('Не удалось удалить прежний манифест Neon.');
    if Marked then RemoveLegacyFile(ExpandConstant('{app}\music.setup'));
  end;
  if RegisteredHere then begin
    RegDeleteValue(HKCU, MusicKey, '');
    RegDeleteKeyIfEmpty(HKCU, MusicKey);
  end;
  Guide := ExpandConstant('{app}\Music.html');
  RemoveOldLink(Guide);
  // Versions 1.6 and 1.7 also installed the guide without the optional host.
  if FileExists(Guide) and Plain(Guide) then begin
    if Marked then begin
      RemoveLegacyFile(Guide);
      exit;
    end;
    try
      Digest := Uppercase(GetSHA256OfFile(Guide));
    except
      Log('Leaving unrecognized legacy document intact.');
      exit;
    end;
    if
      (Digest = 'E0421496B91C9E90DE4A5142CFB52649941AFA96E602FA533F65EEB529BBDECC') or
      (Digest = 'E105B84C45A215268DB7DE7102EFB3237D6F97855AA61893EF353F9CADB2D13B') then
      RemoveLegacyFile(Guide);
  end;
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
begin
  Result := '';
  if CompareText(ExpandConstant('{app}'), ExpandConstant('{#Dest}')) <> 0 then
    Result := 'Устанавливайте Neon Tokyo в стандартную папку текущего пользователя.'
  else if Plain(ExpandConstant('{app}')) and HostBusy then
    Result := 'Закройте вкладки прежнего плеера и повторите установку.'
  else if not IsNeonUpdate and WizardIsTaskSelected('startup') and not OfferStartup then
    Result := 'Обнаружена другая запись автозапуска. Установите Neon без автозапуска.';
  if (Result = '') and WatchUpdate then Result := PrepareRecovery;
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
begin
  if Step <> ssPostInstall then exit;
  if RecoveryArmed then begin
    try
      CleanupLegacy;
      StartUpdatedApp;
    except
      Log('Neon update failed: ' + GetExceptionMessage);
      RecoverUpdate;
    end;
  end else begin
    CleanupLegacy;
    if not IsNeonUpdate and not WizardIsTaskSelected('startup') then ClearStartup;
  end;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then ClearStartup;
end;
