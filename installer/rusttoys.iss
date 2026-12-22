; RustToys Inno Setup 6 Installer Script
; Compile via:
;   ISCC.exe /DMyAppVersion=0.4.0 /DMyOutputBaseFilename=RustToys-v0.4.0-x64-setup installer\rusttoys.iss

#ifndef MyAppVersion
  #define MyAppVersion "0.4.0"
#endif

#ifndef MyOutputBaseFilename
  #define MyOutputBaseFilename "RustToys-v" + MyAppVersion + "-x64-setup"
#endif

#ifndef MySourceExe
  #define MySourceExe "..\target\release\RustToys.exe"
#endif

#ifndef MyOutputDir
  #define MyOutputDir "..\dist"
#endif

#define MyAppName "RustToys"
#define MyAppPublisher "RustToys Contributors"
#define MyAppURL "https://github.com/Aiubg/RustToys"
#define MyAppExeName "RustToys.exe"

[Setup]
AppId={{5127FB93-02E6-462A-9714-93A6E3A46B3C}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}
AppMutex=Local\RustToys_SingleInstance_Mutex
DefaultDirName={autopf}\{#MyAppName}
UsePreviousTasks=no
DisableDirPage=no
DisableProgramGroupPage=yes
LicenseFile=..\LICENSE
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\crates\ui\assets\app.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}
OutputDir={#MyOutputDir}
OutputBaseFilename={#MyOutputBaseFilename}
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
LanguageDetectionMethod=uilanguage
ShowLanguageDialog=no
UsePreviousLanguage=no
CloseApplications=yes
RestartApplications=no
VersionInfoVersion={#MyAppVersion}
VersionInfoProductName={#MyAppName}
VersionInfoCompany={#MyAppPublisher}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "ChineseSimplified.isl"

[CustomMessages]
english.AddToStartMenu=Add RustToys to the Start menu
chinesesimplified.AddToStartMenu=将 RustToys 添加到开始菜单

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "startmenuicon"; Description: "{cm:AddToStartMenu}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#MySourceExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: startmenuicon
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent

[Code]
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  RunKey, Command, InstalledExe: String;
begin
  if CurUninstallStep <> usPostUninstall then Exit;
  RunKey := 'Software\Microsoft\Windows\CurrentVersion\Run';
  if not RegQueryStringValue(HKEY_CURRENT_USER, RunKey, 'RustToys', Command) then Exit;
  InstalledExe := ExpandConstant('{app}\{#MyAppExeName}');
  if CompareText(RemoveQuotes(Command), InstalledExe) <> 0 then Exit;
  if not RegDeleteValue(HKEY_CURRENT_USER, RunKey, 'RustToys') then
    Log('Could not remove the RustToys startup entry');
end;
