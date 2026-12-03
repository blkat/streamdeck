; Installateur Windows de Streamdeck (Inno Setup 6).
; Ne pas compiler à la main : scripts\prepare-release.ps1 remplit dist\Streamdeck\
; puis appelle ISCC avec /DMyAppVersion=… .
;
; - Installation pour l'utilisateur seul, sans droits administrateur :
;   programme dans %LOCALAPPDATA%\Programs\Streamdeck (yt-dlp peut s'y mettre à jour).
; - Données (base, sons, images, réglages) dans %APPDATA%\Streamdeck : elles
;   survivent à une mise à jour ou une réinstallation.
; - Désinstallation depuis Paramètres Windows → Applications ; elle propose de
;   supprimer aussi les données (non par défaut).

#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif
#define MyAppName "Streamdeck"
#define MyAppExeName "sd-rs.exe"
#define MyDataDir "{userappdata}\Streamdeck"

[Setup]
; Identifiant fixe : une nouvelle version remplace l'ancienne au lieu de s'installer à côté.
AppId={{761F423F-6373-4C6A-BFB4-5F274CA5407E}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
VersionInfoVersion={#MyAppVersion}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
SetupIconFile=..\ui\icons\app.ico
OutputDir=..\dist
OutputBaseFilename=Streamdeck-{#MyAppVersion}-installation
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Ferme l'appli si elle tourne pendant une mise à jour.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\dist\Streamdeck\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; yt-dlp se met à jour tout seul : la version téléchargée n'est pas connue de l'installateur.
Type: filesandordirs; Name: "{app}\tools"

[CustomMessages]
french.DeleteData=Supprimer aussi vos sons, images et réglages ?%n%nIls sont dans %1.%nRépondez Non pour les garder (réinstallation, autre version…).
english.DeleteData=Also delete your sounds, images and settings?%n%nThey are in %1.%nAnswer No to keep them (reinstall, another version…).

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if (CurUninstallStep = usPostUninstall) and not UninstallSilent then
  begin
    DataDir := ExpandConstant('{#MyDataDir}');
    if DirExists(DataDir) then
      if MsgBox(FmtMessage(CustomMessage('DeleteData'), [DataDir]), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
        DelTree(DataDir, True, True, True);
  end;
end;
