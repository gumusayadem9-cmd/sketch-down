#ifndef AppVersion
#error AppVersion must be supplied by the build
#endif
[Setup]
AppId=SketchDown.Desktop
AppName=SketchDown
AppVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\SketchDown
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\SketchDown.exe
OutputDir=..\dist
OutputBaseFilename=SketchDown-Setup-x64
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
ChangesAssociations=yes

[Languages]
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"

[Files]
Source: "..\dist\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\target\release\sketch-down.exe"; DestDir: "{app}"; DestName: "SketchDown.exe"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\SketchDown"; Filename: "{app}\SketchDown.exe"
Name: "{userdesktop}\SketchDown"; Filename: "{app}\SketchDown.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Classes\.skd\OpenWithProgids"; ValueType: string; ValueName: "SketchDown.Model"; ValueData: ""; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\SketchDown.Model"; ValueType: string; ValueData: "SketchDown Model"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SketchDown.Model\shell\open\command"; ValueType: string; ValueData: """{app}\SketchDown.exe"" ""%1"""

[Run]
Filename: "{app}\SketchDown.exe"; Description: "{cm:LaunchProgram,SketchDown}"; Flags: postinstall nowait skipifsilent
