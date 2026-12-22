; QZ Launcher installer (Inno Setup 6).
; Built by tools\make_release.py, which passes the version and the icon path:
;   ISCC /DMyAppVersion=0.1.0 /DVersionInfoVersion=0.1.0.0 /DAppIcon=<OUT_DIR>\app.ico tools\setup.iss
; The settings are kept in %APPDATA%\QZ Launcher, the game where it is.

#define MyAppName "QZ Launcher"
#define MyAppUserModelID "Fan4Metal.QZLauncher"
#define MyAppFileStem "QZ_Launcher"
#define MyAppExeName "qz_launcher.exe"
#define MyAppPublisher "Fan4_Metal"
#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif
#ifndef VersionInfoVersion
  #define VersionInfoVersion "0.0.0.0"
#endif
#ifndef AppIcon
  #error AppIcon is passed by make_release.py
#endif

[Setup]
AppId={{181F850D-E9D8-474D-AF87-0E7A28CC2065}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
VersionInfoVersion={#VersionInfoVersion}
AppCopyright=Copyright (C) 2026 {#MyAppPublisher}
AppPublisher={#MyAppPublisher}
AppPublisherURL=https://github.com/Fan4Metal/qz_launcher
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename={#MyAppFileStem}_{#MyAppVersion}_Setup
SetupIconFile={#AppIcon}
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes

[Languages]
; No licence to accept (the GPL asks for none): a page before the
; installation says which licences apply (UTF-8 with a BOM, or Inno reads
; them as ANSI).
Name: "english"; MessagesFile: "compiler:Default.isl"; InfoBeforeFile: "installer_notice.en.txt"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"; InfoBeforeFile: "installer_notice.ru.txt"

[CustomMessages]
english.UpdatesGroup=Updates:
russian.UpdatesGroup=Обновления:
english.UpdatesTask=Check for launcher updates at start (once a day)
russian.UpdatesTask=Проверять обновления лаунчера при запуске (раз в сутки)

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
; Its initial state is the launcher's own setting (CurPageChanged below).
Name: "checkupdates"; Description: "{cm:UpdatesTask}"; GroupDescription: "{cm:UpdatesGroup}"

[Files]
Source: "..\target\release\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\images\icon.png"; DestDir: "{app}\images"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\THIRD_PARTY_LICENSES.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\licenses\GPL-2.0.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\licenses\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.ru.md"; DestDir: "{app}"; Flags: ignoreversion

[Registry]
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\{#MyAppUserModelID}"; ValueType: string; ValueName: "DisplayName"; ValueData: "{#MyAppName}"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\{#MyAppUserModelID}"; ValueType: string; ValueName: "IconUri"; ValueData: "{app}\images\icon.png"; Flags: uninsdeletevalue uninsdeletekeyifempty

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; AppUserModelID: "{#MyAppUserModelID}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; AppUserModelID: "{#MyAppUserModelID}"; Tasks: desktopicon

[Run]
; The update check, written into the settings by the launcher itself
; (--updates); a silent installation (an update the launcher installs, or
; make_release.py --install) leaves the setting as it is.
Filename: "{app}\{#MyAppExeName}"; Parameters: "--updates on"; Flags: runhidden waituntilterminated skipifsilent; Tasks: checkupdates
Filename: "{app}\{#MyAppExeName}"; Parameters: "--updates off"; Flags: runhidden waituntilterminated skipifsilent; Tasks: not checkupdates
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent
; An update installed by the launcher (src\self_update.rs starts the
; installer with /SILENT /relaunch=1 as it closes): it starts again.
Filename: "{app}\{#MyAppExeName}"; Flags: nowait; Check: Relaunch

[Code]
// The update check as the launcher has it (Settings may have changed it
// since the last installation): off only when its settings say so, so that
// a first installation has it on.
function UpdatesEnabled: Boolean;
var
  Settings: AnsiString;
begin
  Result := True;
  if LoadStringFromFile(ExpandConstant('{userappdata}\{#MyAppName}\settings.json'), Settings) then
    Result := Pos('"check_updates": false', Settings) = 0;
end;

var
  UpdatesTaskSet: Boolean;

// The update check's task set from the setting when its page is first
// shown, not again when the page is reached with Back and Next.
procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpSelectTasks) and not UpdatesTaskSet then
  begin
    UpdatesTaskSet := True;
    if UpdatesEnabled then
      WizardSelectTasks('checkupdates')
    else
      WizardSelectTasks('!checkupdates');
  end;
end;

// Started again after a silent update the launcher asked for; an
// interactive installation offers it on its last page instead.
function Relaunch: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:relaunch|0}') = '1');
end;

// Whether the installed exe can be replaced: Windows refuses to open a
// running program's file for writing.
function ExeIsFree: Boolean;
var
  Exe: String;
  Stream: TFileStream;
begin
  Exe := ExpandConstant('{app}\{#MyAppExeName}');
  Result := not FileExists(Exe);
  if Result then
    Exit;
  try
    Stream := TFileStream.Create(Exe, fmOpenReadWrite or fmShareDenyNone);
    Stream.Free;
    Result := True;
  except
    Result := False;
  end;
end;

// The launcher starts its update as it closes, and its process outlives its
// window by a second or two. The Restart Manager cannot close a program
// without a window, so the exe would still be in use and the silent
// installation would roll back: wait for the process to end first. It is
// done here and not in the launcher so that the versions already released
// update too.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Waited: Integer;
begin
  Result := '';
  if not Relaunch then
    Exit;
  Waited := 0;
  while (Waited < 30000) and not ExeIsFree do
  begin
    Sleep(100);
    Waited := Waited + 100;
  end;
  Log(Format('Waited %d ms for the launcher to end', [Waited]));
end;
