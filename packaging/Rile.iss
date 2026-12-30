; Compile via build_setup.py, which provides a private, verified staging tree.
#define RileVersion GetEnv("RILE_VERSION")
#define Payload GetEnv("RILE_PAYLOAD")
#define OutDir GetEnv("RILE_DIST")

[Setup]
AppId=Kimo10000.Rile
AppName=Rile
AppVersion={#RileVersion}
AppVerName=Rile {#RileVersion}
AppPublisher=Rile
AppPublisherURL=https://github.com/kimo10000/Rile
AppSupportURL=https://github.com/kimo10000/Rile/issues
AppUpdatesURL=https://github.com/kimo10000/Rile/releases
DefaultDirName={localappdata}\Programs\Rile
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#OutDir}
OutputBaseFilename={#GetEnv("RILE_NAME")}
VersionInfoVersion={#RileVersion}.0
VersionInfoDescription=Rile for Windows
SetupIconFile={#Payload}\rile.ico
UninstallDisplayIcon={app}\rile.ico
UninstallDisplayName=Rile
WizardStyle=modern
Compression=lzma2/max
LZMAUseSeparateProcess=yes
LZMADictionarySize=65536
LZMANumBlockThreads=2
SolidCompression=yes
DiskSpanning=no
CloseApplications=yes
RestartApplications=no
ChangesEnvironment=no
ChangesAssociations=yes
SetupLogging=no

[Dirs]
Name: "{app}\engines"; Flags: setntfscompression

[Files]
#if GetEnv("RILE_DELTA_FILES") != ""
#include GetEnv("RILE_DELTA_FILES")
#else
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs sortfilesbyextension sortfilesbyname setntfscompression uninsremovereadonly
#endif

[Icons]
Name: "{userprograms}\Rile"; Filename: "{app}\rile-desktop.exe"; Parameters: "--home"; WorkingDir: "{app}"; IconFilename: "{app}\rile.ico"; Comment: "Convert files offline with Rile"

[Registry]
; One local COM activation receives the entire file selection. Only the
; installer owns this verb and class. Portable copies do not register them.
Root: HKCU; Subkey: "Software\Classes\*\shell\Rile.Convert"; ValueType: string; ValueName: ""; ValueData: "Convert with Rile"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\*\shell\Rile.Convert"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\rile.ico"""
Root: HKCU; Subkey: "Software\Classes\*\shell\Rile.Convert"; ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"
Root: HKCU; Subkey: "Software\Classes\*\shell\Rile.Convert\DropTarget"; ValueType: string; ValueName: "CLSID"; ValueData: "{{5D72D13F-719D-44C0-B2A2-B27D0C2D570C}"
Root: HKCU; Subkey: "Software\Classes\CLSID\{{5D72D13F-719D-44C0-B2A2-B27D0C2D570C}"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\CLSID\{{5D72D13F-719D-44C0-B2A2-B27D0C2D570C}\LocalServer32"; ValueType: string; ValueName: ""; ValueData: """{app}\rile-desktop.exe"" --explorer"

[Run]
; This entry waits for the migration before either Home launch below.
Filename: "{app}\rile-desktop.exe"; Parameters: "--migrate-startup"; WorkingDir: "{app}"; Check: MigrateStartup
Filename: "{app}\rile-desktop.exe"; Parameters: "--home"; Description: "Open Rile"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\rile-desktop.exe"; Parameters: "--home"; WorkingDir: "{app}"; Flags: nowait; Check: RestartAfterUpdate

[UninstallDelete]
#include GetEnv("RILE_CLEANUP")

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  InstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\Kimo10000.Rile_is1';

var
  HadLegacyStartup: Boolean;

// Inspect the previous installation before Setup changes its version.
// Match only this account's exact, quoted, argument-free tray command.
procedure CurStepChanged(CurStep: TSetupStep);
var
  Folder, Version, Cmd: String;
  Previous, Target: Int64;
begin
  if CurStep = ssInstall then begin
    HadLegacyStartup :=
      RegQueryStringValue(HKCU, InstallKey, 'InstallLocation', Folder) and
      (CompareText(AddBackslash(Folder), AddBackslash(ExpandConstant('{app}'))) = 0) and
      RegQueryStringValue(HKCU, InstallKey, 'DisplayVersion', Version) and
      StrToVersion(Version, Previous) and StrToVersion('{#RileVersion}', Target) and
      (ComparePackedVersion(Previous, Target) < 0) and
      RegQueryStringValue(HKCU, RunKey, 'Rile', Cmd) and
      (CompareText(Cmd, '"' + ExpandConstant('{app}\rile-desktop.exe') + '"') = 0);
  end;
end;

function MigrateStartup(): Boolean;
begin
  // [Run] executes only after installation succeeds. The new launcher
  // rechecks both the command and Windows approval before changing anything.
  Result := HadLegacyStartup;
end;

function RestartAfterUpdate(): Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:RILEUPDATE|0}') = '1') and
            (ExpandConstant('{param:NOLAUNCH|0}') <> '1');
end;

#if GetEnv("RILE_DELTA_FILES") != ""
// Rebuild into Setup's private staging directory. Only the regular [Files]
// step can change the installation, so standard Setup rollback still applies.
function ApplyDelta(Flags: Int64; Source, Patch, Output: String): LongBool;
  external 'ApplyDeltaW@{sys}\msdelta.dll stdcall delayload';

procedure CheckSource(const Rel, Expected: String);
var
  Original: String;
begin
  Original := ExpandConstant('{app}\') + Rel;
  if not FileExists(Original) or
     (CompareText(GetSHA256OfFile(Original), Expected) <> 0) then
    RaiseException('Original file missing or changed: ' + Rel);
end;

procedure StageChange(const Rel, Id, Expected: String);
var
  Original, Patch, Temp: String;
begin
  Original := ExpandConstant('{app}\') + Rel;
  Patch := ExpandConstant('{tmp}\') + Id + '.delta';
  Temp := ExpandConstant('{tmp}\') + Id + '.new';
  if FileExists(Temp) then DeleteFile(Temp);
  ExtractTemporaryFile(Id + '.delta');
  if not ApplyDelta(0, Original, Patch, Temp) then
    RaiseException('Cannot apply update to ' + Rel);
  if CompareText(GetSHA256OfFile(Temp), Expected) <> 0 then
    RaiseException('Reconstructed file verification failed: ' + Rel);
end;

function PrepareChanges(): String;
var
  Installed: String;
begin
  Result := '';
  try
    if not RegQueryStringValue(HKCU, InstallKey, 'DisplayVersion', Installed) or (Installed <> '{#GetEnv("RILE_BASE")}') then
      RaiseException('Installed version mismatch');
#include GetEnv("RILE_DELTA_CODE")
  except
    Log(GetExceptionMessage);
    Result := 'This update needs the original Rile v{#GetEnv("RILE_BASE")} files. ' +
      'No files were replaced. Use the full installer from ' +
      'https://github.com/kimo10000/Rile/releases/tag/v{#RileVersion} to install or repair Rile.';
  end;
end;
#endif

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Attempt: Integer;
begin
  if ExpandConstant('{param:RILEUPDATE|0}') = '1' then
    for Attempt := 1 to 150 do begin
      if FindWindowByClassName('Rile.QuickDrop') = 0 then
        break;
      Sleep(100);
    end;
  Result := '';
  if FindWindowByClassName('Rile.QuickDrop') <> 0 then
    Result := 'Rile is running. Finish any conversions, right-click its tray icon, choose Quit Rile, then retry.'
  else if FileExists(ExpandConstant('{app}\engines\ENGINES.txt')) and
          not FileExists(ExpandConstant('{app}\engines\packs.json')) then
    Result := 'This folder contains a portable copy. Choose a different folder to keep that copy intact.';
#if GetEnv("RILE_DELTA_FILES") != ""
  if Result = '' then Result := PrepareChanges();
#endif
end;

function InitializeUninstall(): Boolean;
begin
  Result := FindWindowByClassName('Rile.QuickDrop') = 0;
  if not Result then
    SuppressibleMsgBox('Right-click the Rile tray icon, choose Quit Rile, then uninstall again.', mbInformation, MB_OK, IDOK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Cmd: String;
begin
  if CurUninstallStep = usUninstall then
    if RegQueryStringValue(HKCU, RunKey, 'Rile', Cmd) then
      if (CompareText(Cmd, '"' + ExpandConstant('{app}\rile-desktop.exe') + '"') = 0) or
         (CompareText(Cmd, '"' + ExpandConstant('{app}\rile-desktop.exe') + '" --startup') = 0) then
        RegDeleteValue(HKCU, RunKey, 'Rile');
end;
