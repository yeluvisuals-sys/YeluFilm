; Installatieprogramma voor YeluFilm (Inno Setup 6, https://jrsoftware.org/isinfo.php).
; Installeert voor de hele computer in C:\Program Files\YeluFilm.
;
; Bouwen: ISCC.exe /DAppVersion=0.1.0 /DSourceDir=..\..\dist\YeluFilm packaging\windows\installer.iss
; Het resultaat komt in dist\YeluFilm-Setup-<versie>.exe.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\YeluFilm"
#endif

[Setup]
AppId={{B4D1C9E2-57A8-4F63-9A0E-2C7F61D83B15}
AppName=YeluFilm
AppVersion={#AppVersion}
AppVerName=YeluFilm {#AppVersion}
AppPublisher=YeluFilm
DefaultDirName={autopf}\YeluFilm
DisableDirPage=yes
DefaultGroupName=YeluFilm
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\dist
OutputBaseFilename=YeluFilm-Setup-{#AppVersion}
SetupIconFile=..\..\assets\app-icon\yelufilm.ico
UninstallDisplayIcon={app}\yelufilm.exe
UninstallDisplayName=YeluFilm
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes
; vraagt om YeluFilm te sluiten als het nog open staat, zodat niet-bewaard werk veilig is
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "nl"; MessagesFile: "compiler:Languages\Dutch.isl"

[Tasks]
Name: "desktopicon"; Description: "Snelkoppeling op het bureaublad maken"; GroupDescription: "Extra:"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\YeluFilm"; Filename: "{app}\yelufilm.exe"
Name: "{autodesktop}\YeluFilm"; Filename: "{app}\yelufilm.exe"; Tasks: desktopicon

[Registry]
; .fcproj-projecten openen met YeluFilm
Root: HKA; Subkey: "Software\Classes\.fcproj"; ValueType: string; ValueName: ""; ValueData: "YeluFilm.Project"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\YeluFilm.Project"; ValueType: string; ValueName: ""; ValueData: "YeluFilm-project"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\YeluFilm.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\yelufilm.exe,0"
Root: HKA; Subkey: "Software\Classes\YeluFilm.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\yelufilm.exe"" ""%1"""

[Run]
Filename: "{app}\yelufilm.exe"; Description: "YeluFilm nu starten"; Flags: nowait postinstall skipifsilent
