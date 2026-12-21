; Inno Setup script for Sloppify: a normal Windows setup wizard. Put sloppify.exe next to this file, then compile it with
; Inno Setup (the release workflow does this and publishes sloppify-setup.exe). The wizard also installs ffmpeg and yt-dlp with winget.
[Setup]
AppName=Sloppify
AppVersion=0.4.2
DefaultDirName={autopf}\Sloppify
DefaultGroupName=Sloppify
OutputBaseFilename=sloppify-setup
Compression=lzma2
SolidCompression=yes
SetupIconFile=..\assets\sloppify.ico
UninstallDisplayIcon={app}\sloppify.exe
PrivilegesRequired=lowest
ChangesAssociations=yes

[Files]
Source: "sloppify.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Sloppify"; Filename: "{app}\sloppify.exe"
Name: "{group}\Sloppify Server"; Filename: "{app}\sloppify.exe"; Parameters: "--serve"
Name: "{autodesktop}\Sloppify"; Filename: "{app}\sloppify.exe"; Tasks: desktopicon

[Tasks]
Name: "deps"; Description: "Install ffmpeg and yt-dlp (video backgrounds and the youtube downloader) using winget"
Name: "desktopicon"; Description: "Put a shortcut on the desktop"; Flags: unchecked

; double-clicking a .zcfg profile opens it in Sloppify
[Registry]
Root: HKCU; Subkey: "Software\Classes\.zcfg"; ValueType: string; ValueName: ""; ValueData: "Sloppify.Profile"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\Sloppify.Profile"; ValueType: string; ValueName: ""; ValueData: "Sloppify profile"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Sloppify.Profile\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\sloppify.exe,0"
Root: HKCU; Subkey: "Software\Classes\Sloppify.Profile\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\sloppify.exe"" ""%1"""

[Run]
Filename: "winget.exe"; Parameters: "install -e --id Gyan.FFmpeg --accept-source-agreements --accept-package-agreements --silent"; StatusMsg: "Installing ffmpeg..."; Flags: runhidden waituntilterminated; Tasks: deps; Check: HasWinget
Filename: "winget.exe"; Parameters: "install -e --id yt-dlp.yt-dlp --accept-source-agreements --accept-package-agreements --silent"; StatusMsg: "Installing yt-dlp..."; Flags: runhidden waituntilterminated; Tasks: deps; Check: HasWinget
Filename: "{app}\sloppify.exe"; Description: "Start Sloppify"; Flags: nowait postinstall skipifsilent

[Code]
function HasWinget: Boolean;
var
  code: Integer;
begin
  // winget ships with Windows 10 1809+ and Windows 11; without it the app still works, just without those two tools
  Result := Exec(ExpandConstant('{cmd}'), '/c winget --version', '', SW_HIDE, ewWaitUntilTerminated, code) and (code = 0);
end;
