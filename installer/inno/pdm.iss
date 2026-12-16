; PDM Inno Setup (per-user). Stage dir: pdm.exe, pdm-native-host.exe,
; pdm-cli.exe, README.md, LICENSE. Build via ISCC /DAppVersion /DStageDir.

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
CloseApplications=yes
CloseApplicationsFilter=pdm.exe,pdm-native-host.exe
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "addtopath"; Description: "Add pdm-cli to PATH (per-user)"; GroupDescription: "{cm:AdditionalIcons}"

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

[Code]

function SendTimeout(hWnd: HWND; Msg: UINT; wParam: UINT_PTR; lParam: string; fuFlags: UINT; uTimeout: UINT; var OutResult: DWORD_PTR): DWORD_PTR;
  external 'SendMessageTimeoutW@user32.dll stdcall';

procedure BroadcastPathChange;
var
  Res: DWORD_PTR;
begin
  SendTimeout(HWND_BROADCAST, $001A, 0, 'Environment', 2, 5000, Res);
end;

function ModifyUserPath(AddEntry: Boolean): Boolean;
var
  Current: string;
  Rest: string;
  Part: string;
  I: Integer;
  Rebuilt: string;
  Found: Boolean;
  AppDir: string;
begin
  Result := False;
  AppDir := ExpandConstant('{app}');
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Current) then
    Current := '';
  Rebuilt := '';
  Found := False;
  Rest := Current;
  while Rest <> '' do
  begin
    I := Pos(';', Rest);
    if I = 0 then
    begin
      Part := Rest;
      Rest := '';
    end
    else
    begin
      Part := Copy(Rest, 1, I - 1);
      Rest := Copy(Rest, I + 1, Length(Rest) - I);
    end;
    Part := Trim(Part);
    if CompareText(Part, AppDir) = 0 then
      Found := True
    else if Part <> '' then
    begin
      if Rebuilt <> '' then
        Rebuilt := Rebuilt + ';';
      Rebuilt := Rebuilt + Part;
    end;
  end;
  if AddEntry and not Found then
  begin
    if Rebuilt <> '' then
      Rebuilt := Rebuilt + ';';
    Rebuilt := Rebuilt + AppDir;
  end;
  if RegWriteStringValue(HKCU, 'Environment', 'Path', Rebuilt) then
  begin
    Result := True;
    BroadcastPathChange;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM pdm.exe /IM pdm-native-host.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Sleep(300);
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    ModifyUserPath(True);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    ModifyUserPath(False);
end;
