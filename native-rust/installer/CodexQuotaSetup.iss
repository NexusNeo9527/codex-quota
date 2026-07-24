#define AppName "Codex 额度"
#define AppVersion "2.0.3"
#define AppExeName "Codex Quota Native 2.0.3.exe"

[Setup]
AppId={{B7FCD3A6-7D36-4CA1-BF1F-9DF7B790E9FC}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Codex 额度
DefaultDirName={localappdata}\Programs\CodexQuota
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\..\installer
OutputBaseFilename=CodexQuotaSetup-{#AppVersion}
SetupIconFile=..\assets\app-icon.ico
UninstallDisplayIcon={app}\{#AppExeName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "..\..\release-native\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\release-native\chrome-extension\*"; DestDir: "{app}\chrome-extension"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "INSTALLATION.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"; IconFilename: "{app}\{#AppExeName}"
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"; WorkingDir: "{app}"
Name: "{group}\卸载 {#AppName}"; Filename: "{uninstallexe}"

[Run]
Filename: "{app}\{#AppExeName}"; Description: "启动 {#AppName}"; Flags: nowait postinstall skipifsilent
