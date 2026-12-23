; Inno Setup 6 script for Hórreo. Compile with ISCC, defines on the command line:
;   ISCC.exe /DAppVersion=0.1.0-rc.1 /DSourceExe=C:\path\horreo.exe /DOutputDir=C:\out horreo.iss
;   AppVersion  full version, may carry a pre-release suffix (X.Y.Z or X.Y.Z-rc.1)
;   SourceExe   path to the release horreo.exe
;   OutputDir   folder for horreo-<version>-windows-x86_64-setup.exe (default: .\Output)
; The LICENSE and the icon are found relative to this file (repo root and crates/horreo-app).
; This file keeps its UTF-8 byte order mark: without it Inno Setup reads the accents wrong.

#ifndef AppVersion
  #error Pass /DAppVersion=<version>
#endif
#ifndef SourceExe
  #error Pass /DSourceExe=<path to horreo.exe>
#endif
#ifndef OutputDir
  #define OutputDir "Output"
#endif

; VersionInfoVersion must be numeric: keep X.Y.Z, drop any "-prerelease", append ".0".
#define NumericVersion Copy(AppVersion, 1, Pos("-", AppVersion + "-") - 1)

#define AppName "Hórreo"
#define AppExe "horreo.exe"
#define AppId "codes.tanis.horreo"
#define AppGuid "A38EF935-38CF-4BC2-BCEA-E70125D1F2A6"
#define Publisher "Estanislao Pérez Nartallo"
#define AppURL "https://github.com/tanisperez/horreo"

[Setup]
; Never change this GUID, it identifies the installed app for upgrades and the uninstaller.
; The doubled brace is Inno's escape for a literal one.
AppId={{{#AppGuid}}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#Publisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
AppUpdatesURL={#AppURL}
VersionInfoVersion={#NumericVersion}.0
VersionInfoProductVersion={#NumericVersion}.0
VersionInfoCompany={#Publisher}
VersionInfoDescription={#AppName} setup
VersionInfoProductName={#AppName}
; Per user install, no UAC. Everything below is written for the current user only.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Horreo
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Explorer reads its menus again.
ChangesAssociations=yes
; The PATH task changes the user environment: tell running programs (new terminals) about it.
ChangesEnvironment=yes
; The updater runs the installer silently while Hórreo may be open: close it through the
; Restart Manager, never ask for a reboot, and relaunch from [Run].
CloseApplications=yes
RestartApplications=no
SetupIconFile=..\..\crates\horreo-app\assets\horreo.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
OutputDir={#OutputDir}
OutputBaseFilename=horreo-{#AppVersion}-windows-x86_64-setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

; The languages of Hórreo that Inno Setup ships. It has no Galician.
[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"

[CustomMessages]
english.WinE=Use Hórreo as the file manager: Win+E and the folders of other applications
spanish.WinE=Usar Hórreo como gestor de archivos: Win+E y las carpetas de otras aplicaciones
italian.WinE=Usare Hórreo come gestore di file: Win+E e le cartelle di altre applicazioni
english.SignInAgain=Sign out of Windows and in again to apply the change of Win+E.
spanish.SignInAgain=Cierre la sesión de Windows y vuelva a entrar para aplicar el cambio de Win+E.
italian.SignInAgain=Uscire da Windows e accedere di nuovo per applicare la modifica di Win+E.
english.AddToPath=Add horreo to the PATH (run "horreo folder" or "horreo ." from a terminal)
spanish.AddToPath=Añadir horreo al PATH (ejecutar "horreo carpeta" o "horreo ." desde una terminal)
italian.AddToPath=Aggiungere horreo al PATH (eseguire "horreo cartella" o "horreo ." da un terminale)
english.ContextMenu=Add "Open in Hórreo" to the Explorer menu of folders and disks
spanish.ContextMenu=Añadir "Abrir en Hórreo" al menú del Explorador en carpetas y discos
italian.ContextMenu=Aggiungere "Apri in Hórreo" al menu di Esplora file di cartelle e dischi
english.OpenIn=Open in Hórreo
spanish.OpenIn=Abrir en Hórreo
italian.OpenIn=Apri in Hórreo
english.Integration=Integration:
spanish.Integration=Integración:
italian.Integration=Integrazione:

; Nothing is taken over from Explorer unless the user asks for it.
[Tasks]
Name: "wine"; Description: "{cm:WinE}"; GroupDescription: "{cm:Integration}"; Flags: unchecked
Name: "contextmenu"; Description: "{cm:ContextMenu}"; GroupDescription: "{cm:Integration}"
Name: "addtopath"; Description: "{cm:AddToPath}"; GroupDescription: "{cm:Integration}"
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\NOTICE"; DestDir: "{app}"; Flags: ignoreversion

; The app sets the explicit AppUserModelID codes.tanis.horreo, so the shortcuts must carry the
; same one or taskbar pinning and grouping break.
[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "{#AppId}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; AppUserModelID: "{#AppId}"; Tasks: desktopicon

[Registry]
; The user PATH, only when Hórreo is not on it yet; [Code] removes it on uninstall.
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Tasks: addtopath; Check: NeedsAddPath(ExpandConstant('{app}'))
; "Open in Hórreo" on folders, on the background of an open folder and on disks.
Root: HKCU; Subkey: "Software\Classes\Directory\shell\horreo"; ValueType: string; ValueName: ""; ValueData: "{cm:OpenIn}"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\shell\horreo"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#AppExe},0"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\horreo\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%V"""; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\horreo"; ValueType: string; ValueName: ""; ValueData: "{cm:OpenIn}"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\horreo"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#AppExe},0"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\horreo\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%V"""; Tasks: contextmenu
; The path of a disk ends in a backslash, which would escape the closing quote: "C:\\." is safe.
Root: HKCU; Subkey: "Software\Classes\Drive\shell\horreo"; ValueType: string; ValueName: ""; ValueData: "{cm:OpenIn}"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Drive\shell\horreo"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#AppExe},0"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Drive\shell\horreo\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%V\."""; Tasks: contextmenu

; Interactively, a checkbox on the last page. Silent installs (winget) do not launch Hórreo,
; except when the in-app updater asks for it with /relaunch=1.
[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#AppExe}"; Flags: nowait; Check: RelaunchRequested

[Code]
const
  EnvironmentKey = 'Environment';
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{{#AppGuid}}_is1';
  { The process that opens Hórreo with Win+E starts with the session. The app writes the value and
    the rest of the change (horreo-desktop/src/shortcut.rs): here it is only asked to. }
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  WinEValue = 'HorreoShortcut';
  { The command that opens folders (horreo-desktop/src/folders.rs), with its own option. }
  FolderKey = 'Software\Classes\Folder\shell\';
  FolderOption = '--from-windows';

var
  Upgrade, TasksShown, WasFileManager, WinEChanged: Boolean;

function RelaunchRequested: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:relaunch|0}') = '1');
end;

{ Whether Win+E opens Hórreo now. }
function WinEIsOurs: Boolean;
begin
  Result := RegValueExists(HKEY_CURRENT_USER, RunKey, WinEValue);
end;

{ Whether Hórreo opens the folders of the other applications now. }
function FolderIsOurs(Verb: string): Boolean;
var
  Command: string;
begin
  Result := RegQueryStringValue(HKEY_CURRENT_USER, FolderKey + Verb + '\command', '', Command)
    and (Pos(FolderOption, Command) > 0);
end;

{ Whether Hórreo has anything of the file manager. }
function HasAny: Boolean;
begin
  Result := WinEIsOurs or FolderIsOurs('open') or FolderIsOurs('explore');
end;

{ Whether it has all of it. With only a part, the option shows unchecked, and checking it puts back
  what is missing. }
function IsFileManager: Boolean;
begin
  Result := WinEIsOurs and FolderIsOurs('open') and FolderIsOurs('explore');
end;

{ Runs the installed Hórreo without a window. }
procedure RunHorreo(Option: string; Wait: TExecWait);
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\{#AppExe}')) then
    Exec(ExpandConstant('{app}\{#AppExe}'), Option, '', SW_HIDE, Wait, Code);
end;

procedure SetFileManager(Enable: Boolean);
begin
  WinEChanged := Enable <> WinEIsOurs;
  if Enable then
    RunHorreo('--file-manager=on', ewWaitUntilTerminated)
  else if HasAny then
    RunHorreo('--file-manager=off', ewWaitUntilTerminated);
end;

{ Without its program, a command left behind would keep Windows from opening any folder. }
procedure ReturnFolder(Verb: string);
begin
  if FolderIsOurs(Verb) then
    RegDeleteKeyIncludingSubkeys(HKEY_CURRENT_USER, FolderKey + Verb);
end;

function InitializeSetup: Boolean;
begin
  Upgrade := RegKeyExists(HKEY_CURRENT_USER, UninstallKey);
  WasFileManager := IsFileManager;
  Result := True;
end;

{ An upgrade shows how things are now: they may have changed in Settings since the last install. }
procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpFinished) and WinEChanged then
  begin
    WizardForm.FinishedLabel.Caption := WizardForm.FinishedLabel.Caption + #13#10#13#10
      + CustomMessage('SignInAgain');
    { The label does not grow by itself: room for a blank line and two of text. }
    WizardForm.FinishedLabel.Height := WizardForm.FinishedLabel.Height + ScaleY(48);
    WizardForm.RunList.Top := WizardForm.RunList.Top + ScaleY(48);
  end;
  if (CurPageID <> wpSelectTasks) or TasksShown then
    exit;
  TasksShown := True;
  if Upgrade then
  begin
    if WasFileManager then
      WizardSelectTasks('wine')
    else
      WizardSelectTasks('!wine');
  end;
end;

{ The process of Win+E has the program open. }
function PrepareToInstall(var NeedsRestart: Boolean): string;
begin
  RunHorreo('--shortcut-listener=stop', ewWaitUntilTerminated);
  Result := '';
end;

{ An upgrade that does not change the option leaves things as they are: in Settings, Win+E and the
  folders are two switches. A silent one, as the in-app updater runs it, never changes it. }
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep <> ssPostInstall then
    exit;
  if not Upgrade
    or (not WizardSilent and (WizardIsTaskSelected('wine') <> WasFileManager)) then
    SetFileManager(WizardIsTaskSelected('wine'))
  else if WinEIsOurs then
    RunHorreo('--shortcut-listener', ewNoWait);
end;

{ Whether Dir is missing from the user PATH, compared without case and trailing backslash. }
function NeedsAddPath(Dir: string): Boolean;
var
  Path: string;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, EnvironmentKey, 'Path', Path) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(RemoveBackslashUnlessRoot(Dir)) + ';',
    ';' + Uppercase(Path) + ';') = 0;
end;

{ Removes the install folder from the user PATH when Hórreo is uninstalled. }
procedure RemovePath(Dir: string);
var
  Path, Upper, Entry: string;
  Index: Integer;
begin
  if not RegQueryStringValue(HKEY_CURRENT_USER, EnvironmentKey, 'Path', Path) then
    exit;
  { Upper is Path with a ';' in front, so a match at Index there starts at Index - 1 in Path:
    the ';' before the folder, or nothing when the folder is the first entry. }
  Entry := ';' + Uppercase(RemoveBackslashUnlessRoot(Dir));
  Upper := ';' + Uppercase(Path);
  Index := Pos(Entry + ';', Upper + ';');
  if Index = 0 then
    exit;
  if Index > 1 then
    Delete(Path, Index - 1, Length(Entry))
  else
  begin
    { The first entry: the folder without a ';' before it, then the ';' after it, if any. }
    Delete(Path, 1, Length(Entry) - 1);
    if (Length(Path) > 0) and (Path[1] = ';') then
      Delete(Path, 1, 1);
  end;
  RegWriteExpandStringValue(HKEY_CURRENT_USER, EnvironmentKey, 'Path', Path);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  { While the program is still there. Also when it was turned on in Settings. }
  if CurUninstallStep = usUninstall then
    SetFileManager(False);
  if CurUninstallStep = usPostUninstall then
  begin
    ReturnFolder('open');
    ReturnFolder('explore');
    RemovePath(ExpandConstant('{app}'));
  end;
end;
