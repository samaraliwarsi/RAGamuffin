; build with: iscc /DAppVersion=<version> /DOutputDir=<path> installer.iss
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif
#ifndef DefaultDir
  #define DefaultDir "{autopf}\RAGamuffin"
#endif

[Setup]
AppId={{8F3C2B1A-6D4E-4A7B-9C5D-2E1F0A9B8C7D}
AppName=RAGamuffin
AppVersion={#AppVersion}
AppVerName=RAGamuffin {#AppVersion}
AppPublisher=RAGamuffin
AppPublisherURL=https://github.com/samaraliwarsi/RAGamuffin
AppSupportURL=https://github.com/samaraliwarsi/RAGamuffin/issues
AppUpdatesURL=https://github.com/samaraliwarsi/RAGamuffin/releases
DefaultDirName={#DefaultDir}
DefaultGroupName=RAGamuffin
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
OutputDir={#OutputDir}
OutputBaseFilename=Ragamuffin-{#AppVersion}-setup
SetupIconFile=ui\icon.ico
UninstallDisplayIcon={app}\ragamuffin.exe
Compression=lzma/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
DisableDirPage=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "target\release\ragamuffin.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "target\release\ragamuffin-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\RAGamuffin"; Filename: "{app}\ragamuffin.exe"
Name: "{autoprograms}\Uninstall RAGamuffin"; Filename: "{uninstallexe}"
Name: "{autodesktop}\RAGamuffin"; Filename: "{app}\ragamuffin.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\ragamuffin.exe"; Description: "{cm:LaunchProgram,RAGamuffin}"; Flags: nowait postinstall skipifsilent
