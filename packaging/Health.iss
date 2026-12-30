// Guard the transaction in Setup itself. An old client need only pass
// /NEONUPDATE=1 /SILENT and quit. No detached watchdog or PID-based kill.
type
  // Inno Setup 6 runs 32-bit even when installing into a 64-bit directory.
  TNeonStartup = record
    Size: LongWord;
    Zero: array[0..63] of Byte;
  end;
  TNeonProcess = record
    ProcessHandle, ThreadHandle: THandle;
    ProcessId, ThreadId: LongWord;
  end;

var
  RecoveryArmed, HadSettings: Boolean;
  UpdateExit: Integer;
  AppPath, SettingsPath, ExeBackup, SettingsBackup, ExeDigest, SettingsDigest: String;
  UpdateToken: String;
  Child: TNeonProcess;

function SetupPID: LongWord;
  external 'GetCurrentProcessId@kernel32.dll stdcall';
function CreateReadyEvent(Security: THandle; ManualReset, Initial: BOOL; Name: String): THandle;
  external 'CreateEventW@kernel32.dll stdcall';
function StartChild(Path, CommandLine: String; ProcessSecurity, ThreadSecurity: THandle;
  Inherit: BOOL; Flags: LongWord; Env: THandle; Folder: String;
  var Startup: TNeonStartup; var Info: TNeonProcess): BOOL;
  external 'CreateProcessW@kernel32.dll stdcall';
function WaitHandle(H: THandle; Timeout: LongWord): LongWord;
  external 'WaitForSingleObject@kernel32.dll stdcall';
function EndChild(H: THandle; ExitCode: LongWord): BOOL;
  external 'TerminateProcess@kernel32.dll stdcall';
function ReplacePath(Source, Target: String; Flags: LongWord): BOOL;
  external 'MoveFileExW@kernel32.dll stdcall';

function WatchUpdate: Boolean;
begin
  Result := IsNeonUpdate;
#ifdef TestRoot
  #ifdef TestBinary
  Result := Result and (ExpandConstant('{param:NEONHEALTH|0}') = '1');
  #else
  Result := False;
  #endif
#endif
end;

// Separate, verified snapshots survive a failed [Files] step and Inno's
// internal rollback. Keep the public .previous.exe for manual recovery.
function Snapshot(Path, Backup: String): String;
begin
  if not Plain(Path) or not CopyFile(Path, Backup, True) then
    RaiseException('Не удалось создать резервную копию ' + Path);
  try
    Result := GetSHA256OfFile(Backup);
    if Result <> GetSHA256OfFile(Path) then
      RaiseException('Файл изменился во время резервного копирования ' + Path);
  except
    DeleteFile(Backup);
    RaiseException(GetExceptionMessage);
  end;
end;

function PrepareRecovery: String;
begin
  Result := '';
  if RecoveryArmed then exit;
  UpdateToken := IntToStr(SetupPID);
  AppPath := ExpandConstant('{app}\neon-tokyo.exe');
  SettingsPath := ExpandConstant('{app}\settings.json');
  ExeBackup := ExpandConstant('{app}\neon-tokyo.recover-') + UpdateToken + '.exe';
  SettingsBackup := ExpandConstant('{app}\settings.recover-') + UpdateToken + '.json';
  if not Plain(ExpandConstant('{app}')) or not FileExists(AppPath) then begin
    Result := 'Для обновления нужна предыдущая версия Neon в папке установки.';
    exit;
  end;
  try
    ExeDigest := Snapshot(AppPath, ExeBackup);
    HadSettings := FileExists(SettingsPath);
    if HadSettings then SettingsDigest := Snapshot(SettingsPath, SettingsBackup);
    RecoveryArmed := True;
    Log('Neon recovery armed.');
  except
    Result := GetExceptionMessage;
    if ExeDigest <> '' then DeleteFile(ExeBackup);
    ExeDigest := '';
  end;
end;

procedure StartUpdatedApp;
var
  Ready: THandle;
  Startup: TNeonStartup;
  CommandLine: String;
  I, Attempts: Integer;
  Status: LongWord;
begin
#ifdef TestRoot
  if ExpandConstant('{param:NEONFAIL|0}') = '1' then
    RaiseException('Neon simulated failure before launch');
  Attempts := 30;
#else
  Attempts := 300;
#endif
  Ready := CreateReadyEvent(0, True, False, 'Local\NeonTokyoUpdateReady-' + UpdateToken);
  Status := DLLGetLastError;
  if Ready = 0 then RaiseException('Cannot create Neon readiness event');
  try
    if Status = 183 then RaiseException('Neon readiness event already exists');
    Startup.Size := 68;
    CommandLine := '"' + AppPath + '" --update-ready ' + UpdateToken;
    if not StartChild(AppPath, CommandLine, 0, 0, False, 0, 0, ExpandConstant('{app}'),
      Startup, Child) then RaiseException('Cannot launch updated Neon');
    ReleaseFile(Child.ThreadHandle);
    for I := 1 to Attempts do begin
      Status := WaitHandle(Ready, 100);
      if Status = 0 then begin
        if WaitHandle(Child.ProcessHandle, 500) <> 258 then
          RaiseException('Neon exited immediately after signalling readiness');
        RecoveryArmed := False;
        ReleaseFile(Child.ProcessHandle);
        DeleteFile(ExeBackup);
        if HadSettings then DeleteFile(SettingsBackup);
        Log('Neon update ready.');
        exit;
      end;
      if Status <> 258 then RaiseException('Neon event wait failed');
      if WaitHandle(Child.ProcessHandle, 0) <> 258 then
        RaiseException('Neon exited before readiness');
    end;
    RaiseException('Neon readiness timed out');
  finally
    ReleaseFile(Ready);
  end;
end;

// Stop only the exact child returned by CreateProcess. Even a successful
// TerminateProcess is asynchronous. Never touch files until it has exited.
procedure StopFailedChild;
begin
  if Child.ProcessHandle = 0 then exit;
  try
    if WaitHandle(Child.ProcessHandle, 0) = 258 then
      EndChild(Child.ProcessHandle, 71);
    if WaitHandle(Child.ProcessHandle, 10000) <> 0 then
      RaiseException('Neon child still running. Keeping recovery files.');
  finally
    ReleaseFile(Child.ProcessHandle);
    Child.ProcessHandle := 0;
  end;
end;

procedure RestoreSnapshot(Backup, Target, Digest: String);
var
  I: Integer;
begin
  if not Plain(Backup) or (GetSHA256OfFile(Backup) <> Digest) then
    RaiseException('Invalid recovery snapshot ' + Backup);
  for I := 1 to 50 do begin
    // Same directory, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH.
    if ReplacePath(Backup, Target, 9) then exit;
    Sleep(100);
  end;
  RaiseException('Cannot restore ' + Target + '. Snapshot retained at ' + Backup);
end;

procedure RecoverUpdate;
var
  ExitCode: Integer;
begin
  if not RecoveryArmed then exit;
  RecoveryArmed := False;
  UpdateExit := 72;
  try
    StopFailedChild;
    RestoreSnapshot(ExeBackup, AppPath, ExeDigest);
    if HadSettings then
      RestoreSnapshot(SettingsBackup, SettingsPath, SettingsDigest)
    else if FileExists(SettingsPath) then begin
      if not ReplacePath(SettingsPath, SettingsBackup, 8) then
        RaiseException('Cannot set aside settings created by failed update');
    end;
    if not Exec(AppPath, '--installed', ExpandConstant('{app}'), SW_SHOWNORMAL, ewNoWait, ExitCode) then
      RaiseException('Cannot restart previous Neon');
    UpdateExit := 71;
    Log('Neon previous version restored and restarted.');
  except
    Log('Neon recovery failed: ' + GetExceptionMessage);
  end;
#ifndef TestRoot
  if UpdateExit = 71 then
    SuppressibleMsgBox('Обновить Neon Tokyo не удалось. Восстановлены прежние настройки и запущена предыдущая версия.',
      mbInformation, MB_OK, IDOK)
  else
    SuppressibleMsgBox('Не удалось автоматически восстановить и запустить Neon Tokyo.' + #13#10 +
      'Проверьте резервные копии в папке ' + ExpandConstant('{app}'),
      mbError, MB_OK, IDOK);
#endif
end;

function GetCustomSetupExitCode: Integer;
begin
  Result := UpdateExit;
end;

procedure DeinitializeSetup;
begin
  // Setup failed or was cancelled during installation, before ssPostInstall.
  if RecoveryArmed then RecoverUpdate;
end;
