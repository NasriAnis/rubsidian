; The Windows installer, made with Inno Setup by .github/workflows/build.yml, which passes Version and Files.
; Updates run it too, with /SILENT /update=1 (see src/update.rs).
[Setup]
; Never change this: it is how a new version finds the old one.
AppId={{6E0B6C0B-53B5-4C43-9F0E-6B1B0C9A7D52}
AppName=Rubsidian
AppVersion={#Version}
AppPublisher=Nasri Anis
AppPublisherURL=https://github.com/NasriAnis/rubsidian
; For this user only, so nobody has to be an administrator, also not for updates.
PrivilegesRequired=lowest
DefaultDirName={autopf}\Rubsidian
DisableProgramGroupPage=yes
DisableDirPage=auto
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=assets\logo\rubsidian.ico
UninstallDisplayIcon={app}\rubsidian.exe
UninstallDisplayName=Rubsidian
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
OutputDir=.
; Asks other open windows of Rubsidian to close. They save on the way out.
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Files}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Rubsidian"; Filename: "{app}\rubsidian.exe"
Name: "{autodesktop}\Rubsidian"; Filename: "{app}\rubsidian.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rubsidian.exe"; Description: "{cm:LaunchProgram,Rubsidian}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\rubsidian.exe"; Flags: nowait; Check: IsUpdate

[Code]
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

{ The program that started this update is still ending. Its file can be written to once it is gone. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Tries: Integer;
  Free: Boolean;
  Stream: TFileStream;
begin
  Result := '';
  if not IsUpdate or not FileExists(ExpandConstant('{app}\rubsidian.exe')) then
    Exit;
  Free := False;
  for Tries := 1 to 50 do
  begin
    try
      Stream := TFileStream.Create(ExpandConstant('{app}\rubsidian.exe'), fmOpenReadWrite);
      Stream.Free;
      Free := True;
    except
    end;
    if Free then
      Break;
    Sleep(200);
  end;
end;
