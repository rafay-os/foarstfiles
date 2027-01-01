[Setup]
AppName=FrostFiles
AppVersion=0.1.0
DefaultDirName={localappdata}\Programs\FrostFiles
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=output
OutputBaseFilename=FrostFiles-setup
Compression=lzma2
SolidCompression=yes
UninstallDisplayIcon={app}\frostfiles.exe

[Files]
Source: "target\release\frostfiles.exe"; DestDir: "{app}"; Flags: ignoreversion


[Icons]
Name: "{userprograms}\FrostFiles"; Filename: "{app}\frostfiles.exe"

[Run]
Filename: "{app}\frostfiles.exe"; Description: "Run FrostFiles now"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im frostfiles.exe"; Flags: runhidden; RunOnceId: "StopFrostFiles"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im frostfiles.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;
