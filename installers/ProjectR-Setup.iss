; Project R - Optional Windows installer (Inno Setup 6).
;
; Not needed for normal use: the default path is dist\ProjectR-Windows-PC-Handheld.zip
; with Install-ProjectR.bat (copies to %LOCALAPPDATA%\Programs\Project R, adds shortcuts).
;
; To build a single setup .exe:
;   1. Extract dist\ProjectR-Windows-PC-Handheld.zip so the files land in
;      ..\release_pkg\ (the zip's top folder contents, next to this installers folder).
;   2. Install Inno Setup 6 and run:  ISCC.exe installers\ProjectR-Setup.iss
;   3. Output: ProjectR-Setup-Windows-x64.exe in the repository root.

#define MyAppName "Project R"
#define MyAppVersion "0.31.40"
#define MyAppPublisher "Project R"
#define MyAppExeName "ProjectR-Launcher.exe"

[Setup]
AppId={{7A4E9C21-B6D3-4F8A-9E12-5C8D3B7A0194}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\Project R
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=..\
OutputBaseFilename=ProjectR-Setup-Windows-x64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
UninstallDisplayIcon={app}\{#MyAppExeName}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a &Desktop shortcut"; GroupDescription: "Shortcuts:"

[Files]
Source: "..\release_pkg\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Dirs]
Name: "{app}\ProjectR_Data"

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"
Name: "{group}\Uninstall {#MyAppName}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Launch {#MyAppName} now"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent
