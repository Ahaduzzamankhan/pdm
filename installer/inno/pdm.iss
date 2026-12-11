; PDM — Public Download Manager
; Inno Setup script (restored for the 0.2.1 release; the custom GPUI
; installer remains in-tree but is not shipped for now).
;
; Build (from repo root):
;   ISCC.exe /DAppVersion=0.2.1 /DStageDir=<abs stage dir> installer\inno\pdm.iss
; The stage dir must contain: pdm.exe, pdm-native-host.exe, pdm-cli.exe, README.md, LICENSE.

#ifndef AppVersion
  #define AppVersion "0.0.0-dev"
#endif
#ifndef StageDir
  #define StageDir "stage-inno"
#endif

[Setup]
; Keep AppId stable across versions — it identifies this app to Windows
; for upgrades and uninstall.
AppId={{8F3E2A5C-7B1D-4E6A-9C2F-3D5A8B0E1F47}
AppName=PDM
AppVersion={#AppVersion}
AppVerName=PDM {#AppVersion}
AppPublisher=Ahaduzzaman Khan
AppPublisherURL=https://github.com/Ahaduzzamankhan/pdm
AppSupportURL=https://github.com/Ahaduzzamankhan/pdm/issues
DefaultDirName={localappdata}\Programs\PDM
DefaultGroupName=PDM
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible or arm64
ArchitecturesInstallIn64BitMode=x64compatible or arm64
MinVersion=10.0
OutputDir=Output
OutputBaseFilename=pdm-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\pdm.exe

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\pdm.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\pdm-native-host.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\pdm-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\README.md"; DestDir: "{app}"
Source: "{#StageDir}\LICENSE"; DestDir: "{app}"

[Icons]
Name: "{group}\PDM"; Filename: "{app}\pdm.exe"
Name: "{autodesktop}\PDM"; Filename: "{app}\pdm.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\pdm.exe"; Description: "{cm:LaunchProgram,PDM}"; Flags: nowait postinstall skipifsilent
