#ifndef AppVersion
  #error AppVersion is required
#endif
#ifndef AppExePath
  #define AppExePath "..\target\release\Atmosphere.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif
#ifndef OutputBaseFilename
  #define OutputBaseFilename "Atmosphere-v" + AppVersion + "-windows-x64-setup"
#endif

[Setup]
AppId={{8E5F2B9A-6D41-4A1E-9C35-3A2F7B8E9D01}
AppName=Atmosphere Desktop
AppVersion={#AppVersion}
AppPublisher=Atmosphere Desktop
AppPublisherURL=https://github.com/VirgoooooX/Atmosphere-Desktop
DefaultDirName={localappdata}\Programs\Atmosphere Desktop
DisableDirPage=no
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
SetupIconFile=..\assets\Atmosphere.ico
UninstallDisplayIcon={app}\Atmosphere.exe
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Additional icons:"
Name: "startup"; Description: "Start Atmosphere Desktop automatically with Windows"; GroupDescription: "Startup:"; Flags: unchecked

[Dirs]
Name: "{app}\scenes"; Permissions: users-modify

[Files]
Source: "{#AppExePath}"; DestName: "migrate.exe"; Flags: dontcopy
Source: "{#AppExePath}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Atmosphere Desktop"; Filename: "{app}\Atmosphere.exe"
Name: "{autodesktop}\Atmosphere Desktop"; Filename: "{app}\Atmosphere.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "AtmosphereDesktop"; ValueData: """{app}\Atmosphere.exe"""; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "{app}\Atmosphere.exe"; Description: "Launch Atmosphere Desktop"; Flags: nowait postinstall

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  OldExe: String;
  ExitCode: Integer;
begin
  Result := '';
  OldExe := ExpandConstant('{app}\Atmosphere.exe');
  if FileExists(OldExe) then begin
    try
      ExtractTemporaryFile('migrate.exe');
      if not ExecAsOriginalUser(ExpandConstant('{tmp}\migrate.exe'),
        '--migrate-mountain "' + OldExe + '"', '', SW_HIDE, ewWaitUntilTerminated, ExitCode)
        or (ExitCode <> 0) then Log('Offline scene recovery deferred');
    except
      Log('Unable to start offline scene recovery');
    end;
  end;
end;
