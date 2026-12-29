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
OutputBaseFilename=Rile-{#RileVersion}-Windows-x64-Setup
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
SetupLogging=no

[Dirs]
Name: "{app}\engines"; Flags: setntfscompression

[Files]
Source: "{#Payload}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs sortfilesbyextension sortfilesbyname setntfscompression uninsremovereadonly

[Icons]
Name: "{userprograms}\Rile"; Filename: "{app}\rile-desktop.exe"; Parameters: "--home"; WorkingDir: "{app}"; IconFilename: "{app}\rile.ico"; Comment: "Convert files offline with Rile"

[Run]
Filename: "{app}\rile-desktop.exe"; Parameters: "--engines"; Description: "Open Rile and choose optional engines"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
#include GetEnv("RILE_CLEANUP")

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if FindWindowByClassName('Rile.QuickDrop') <> 0 then
    Result := 'Rile is running. Finish any conversions, right-click its tray icon, choose Quit Rile, then retry.'
  else if FileExists(ExpandConstant('{app}\engines\ENGINES.txt')) and
          not FileExists(ExpandConstant('{app}\engines\packs.json')) then
    Result := 'This folder contains a portable copy. Choose a different folder to keep that copy intact.';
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
      if CompareText(Cmd, '"' + ExpandConstant('{app}\rile-desktop.exe') + '"') = 0 then
        RegDeleteValue(HKCU, RunKey, 'Rile');
end;
