; Installateur Windows de Brickmind (Inno Setup 6 ou 7).
; Compiler : iscc installer\brickmind.iss  (après cargo build --release)
; Version : iscc /DAppVersion=1.2.3 installer\brickmind.iss

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{2A66C67A-0499-4CEC-B3B6-1EFECB4EB9F2}
AppName=Brickmind
AppVersion={#AppVersion}
AppPublisher=Brickmind
DefaultDirName={autopf}\Brickmind
DefaultGroupName=Brickmind
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=Brickmind-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\Brickmind.exe
UninstallDisplayName=Brickmind

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "rojo"; Description: "Installer Rojo (via winget)"; GroupDescription: "Outils externes :"
Name: "ffmpeg"; Description: "Installer ffmpeg (via winget)"; GroupDescription: "Outils externes :"

[Files]
Source: "..\target\release\roblox-ia.exe"; DestDir: "{app}"; DestName: "Brickmind.exe"; Flags: ignoreversion

[Icons]
Name: "{group}\Brickmind"; Filename: "{app}\Brickmind.exe"
Name: "{group}\Désinstaller Brickmind"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Brickmind"; Filename: "{app}\Brickmind.exe"; Tasks: desktopicon

[Run]
Filename: "{cmd}"; Parameters: "/c winget install --id Rojo.Rojo -e --silent --accept-package-agreements --accept-source-agreements"; StatusMsg: "Installation de Rojo (winget)…"; Flags: runhidden waituntilterminated; Tasks: rojo; Check: WingetDisponible
Filename: "{cmd}"; Parameters: "/c winget install --id Gyan.FFmpeg -e --silent --accept-package-agreements --accept-source-agreements"; StatusMsg: "Installation de ffmpeg (winget)…"; Flags: runhidden waituntilterminated; Tasks: ffmpeg; Check: WingetDisponible
Filename: "{app}\Brickmind.exe"; Description: "Lancer Brickmind"; Flags: nowait postinstall skipifsilent

[Code]
var
  WingetTeste: Boolean;
  WingetPresent: Boolean;

function WingetDisponible(): Boolean;
var
  ResultCode: Integer;
begin
  if not WingetTeste then
  begin
    WingetTeste := True;
    WingetPresent := (FileSearch('winget.exe', GetEnv('PATH')) <> '') or
      (FileExists(ExpandConstant('{localappdata}\Microsoft\WindowsApps\winget.exe'))) or
      (Exec(ExpandConstant('{cmd}'), '/c where winget', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0));
  end;
  Result := WingetPresent;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Msg: String;
begin
  if (CurStep = ssPostInstall) and not WingetDisponible() then
  begin
    Msg := '';
    if WizardIsTaskSelected('rojo') then
      Msg := Msg + '- Rojo : https://github.com/rojo-rbx/rojo/releases' + #13#10;
    if WizardIsTaskSelected('ffmpeg') then
      Msg := Msg + '- ffmpeg : https://www.gyan.dev/ffmpeg/builds/' + #13#10;
    if Msg <> '' then
      SuppressibleMsgBox('winget est introuvable sur ce PC : les outils n''ont pas pu être installés automatiquement.' + #13#10 +
        'Installez-les à la main :' + #13#10 + Msg, mbInformation, MB_OK, IDOK);
  end;
end;
