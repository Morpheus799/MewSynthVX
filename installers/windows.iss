#ifndef BuildProfile
#define BuildProfile "release"
#endif

[Setup]
AppId=Morpheus799.MewSynthVX
AppName=MewSynthVX
AppVersion={#AppNumber}
AppVerName=MewSynthVX {#AppRelease}
VersionInfoVersion={#AppNumber}
VersionInfoProductVersion={#AppNumber}
VersionInfoProductTextVersion={#AppRelease}
AppPublisher=Morpheus799
AppSupportURL=https://github.com/Morpheus799/MewSynthVX
DefaultDirName={commonpf64}\MewSynthVX
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=admin
UsePreviousAppDir=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\branding\app-icon.ico
LicenseFile=..\LICENSE
OutputDir=..\dist
OutputBaseFilename=MewSynthVX-windows-x86_64
Compression=lzma2
SolidCompression=yes
ChangesAssociations=yes
CloseApplications=no
RestartApplications=no

[Types]
Name: full; Description: "Standalone and VST3"
Name: custom; Description: "Custom"; Flags: iscustom

[Components]
Name: standalone; Description: "MewSynthVX standalone"; Types: full
Name: vst3; Description: "VST3 instrument and ARA plug-ins"; Types: full

[Files]
Source: "..\target\{#BuildProfile}\mewsynthvx.exe"; DestDir: "{app}"; DestName: "MewSynthVX.exe"; Components: standalone; Flags: ignoreversion
Source: "..\target\{#BuildProfile}\mewsynthvx-cli.exe"; DestDir: "{app}"; DestName: "MewSynthVX.Cli.exe"; Components: standalone; Flags: ignoreversion
Source: "..\target\{#BuildProfile}\std-resources\*"; DestDir: "{app}\std-resources"; Components: standalone; Flags: ignoreversion recursesubdirs
Source: "..\target\vst3\MewSynthVX Plugin.vst3\*"; DestDir: "{commoncf64}\VST3\MewSynthVX Plugin.vst3"; Components: vst3; Flags: ignoreversion recursesubdirs
Source: "..\target\vst3\MewSynthVX ARA.vst3\*"; DestDir: "{commoncf64}\VST3\MewSynthVX ARA.vst3"; Components: vst3; Flags: ignoreversion recursesubdirs
Source: "..\LICENSE"; DestDir: "{app}"
Source: "..\THIRD-PARTY-NOTICES.txt"; DestDir: "{app}"

[Registry]
; Leave existing handlers and the user's default app choice intact.
Root: HKLM; Subkey: "Software\Classes\.rvp"; ValueType: string; ValueName: ""; ValueData: "MewSynthVX.Project"; Flags: createvalueifdoesntexist; Components: standalone
Root: HKLM; Subkey: "Software\Classes\.rvp\OpenWithProgids"; ValueType: string; ValueName: "MewSynthVX.Project"; ValueData: ""; Flags: uninsdeletevalue; Components: standalone
Root: HKLM; Subkey: "Software\Classes\MewSynthVX.Project"; ValueType: string; ValueData: "MewSynthVX Project"; Flags: uninsdeletekey; Components: standalone
Root: HKLM; Subkey: "Software\Classes\MewSynthVX.Project\DefaultIcon"; ValueType: string; ValueData: """{app}\MewSynthVX.exe"",0"; Components: standalone
Root: HKLM; Subkey: "Software\Classes\MewSynthVX.Project\shell\open\command"; ValueType: string; ValueData: """{app}\MewSynthVX.exe"" ""%1"""; Components: standalone
Root: HKLM; Subkey: "Software\Morpheus799\MewSynthVX\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "MewSynthVX"; Flags: uninsdeletekey; Components: standalone
Root: HKLM; Subkey: "Software\Morpheus799\MewSynthVX\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "MewSynthVX singing synthesis editor"; Components: standalone
Root: HKLM; Subkey: "Software\Morpheus799\MewSynthVX\Capabilities\FileAssociations"; ValueType: string; ValueName: ".rvp"; ValueData: "MewSynthVX.Project"; Components: standalone
Root: HKLM; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "MewSynthVX"; ValueData: "Software\Morpheus799\MewSynthVX\Capabilities"; Flags: uninsdeletevalue; Components: standalone

[INI]
Filename: "{app}\MewSynthVX.install.ini"; Section: "MewSynthVX"; Key: "Distribution"; String: "installer"; Components: standalone

[UninstallDelete]
Type: files; Name: "{app}\MewSynthVX.install.ini"

[Icons]
Name: "{commonprograms}\MewSynthVX"; Filename: "{app}\MewSynthVX.exe"; Components: standalone

[Code]
function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID = wpSelectComponents) and (WizardSelectedComponents(False) = '') then begin
    MsgBox('Select at least one component.', mbInformation, MB_OK);
    Result := False;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Handler: String;
begin
  if CurUninstallStep = usUninstall then
  begin
    if RegQueryStringValue(HKLM, 'Software\Classes\.rvp', '', Handler) then
      if Handler = 'MewSynthVX.Project' then
        RegDeleteValue(HKLM, 'Software\Classes\.rvp', '');
  end;
end;
