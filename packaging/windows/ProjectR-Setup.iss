; Project-RV1 One-Click Multiplayer Installer (Inno Setup 6)
#define MyAppName "Project Rv1"
#define MyAppVersion "1.0.0"
[Setup]
AppName={#MyAppName}
AppVersion={#MyAppVersion}
DefaultDirName={autopf}\ProjectR
OutputBaseFilename=ProjectR-Setup
SetupIconFile=..\..\assets\sprites\icons\ESD_ZeroPoint.svg.ico
WizardSmallImageFile=..\..\assets\sprites\icons\ESD_ZeroPoint.svg
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
Compression=lzma2
[Tasks]
Name: "desktopicon"; Description: "Desktop shortcut"; GroupDescription: "Shortcuts:"
Name: "startmenu"; Description: "Start Menu shortcut"; GroupDescription: "Shortcuts:"
Name: "defender"; Description: "Add Windows Defender exclusion"; GroupDescription: "Windows:"
Name: "firewall"; Description: "Allow firewall ports 3551-3554 and 7777/UDP"; GroupDescription: "Windows:"
Name: "autostart"; Description: "Start local multiplayer host at login"; GroupDescription: "Host:"
[Files]
Source: "..\..\target\release\ProjectR-Launcher.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\release\ProjectR-Backend.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\ProjectR.example.toml"; DestDir: "{app}"; DestName: "ProjectR.toml"
Source: "..\..\assets\sprites\*"; DestDir: "{app}\assets\sprites"; Flags: recursesubdirs
Source: "..\..\target\release\ProjectR_Hook.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\release\ProjectR_GS.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\ProjectR_RootCA.crt"; DestDir: "{app}"; Flags: ignoreversion
[Run]
Filename: "certutil.exe"; Parameters: "-addstore -f Root ""{app}\ProjectR_RootCA.crt"""; Flags: runhidden
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -Command ""Add-MpPreference -ExclusionPath '{app}'"""; Tasks: defender; Flags: runhidden
Filename: "netsh.exe"; Parameters: "advfirewall firewall add rule name=""Project Rv1"" dir=in action=allow protocol=any localport=3551-3554,7777"; Tasks: firewall; Flags: runhidden
Filename: "{app}\ProjectR-Backend.exe"; Description: "Start Project Rv1 host"; Flags: nowait postinstall skipifsilent; Tasks: autostart
[UninstallRun]
Filename: "certutil.exe"; Parameters: "-delstore Root ""Project Rv1 Root CA"""; Flags: runhidden
