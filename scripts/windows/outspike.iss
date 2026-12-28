; Outspike Windows Per-User Installer Script (Inno Setup 6)
; Invoked via: ISCC.exe /DMyAppVersion=0.1.0 /DMyTarget=x86_64-pc-windows-msvc scripts\windows\outspike.iss

#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif
#ifndef MyTarget
  #define MyTarget "x86_64-pc-windows-msvc"
#endif

#if Pos("aarch64", MyTarget) > 0
  #define MyArch "arm64"
#else
  #define MyArch "x64compatible"
#endif

[Setup]
AppId={{8F4C2E91-7B3A-4D6E-9C15-A2E8F1D4B630}}
AppName=Outspike
AppVersion={#MyAppVersion}
AppVerName=Outspike {#MyAppVersion}
AppPublisher=Outspike Contributors
AppPublisherURL=https://github.com/wuyexiong/outspike
AppSupportURL=https://github.com/wuyexiong/outspike/issues
AppUpdatesURL=https://github.com/wuyexiong/outspike/releases
DefaultDirName={autopf}\Outspike
DefaultGroupName=Outspike
AllowNoIcons=yes
LicenseFile=..\..\LICENSE-MIT
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
SetupIconFile=..\..\assets\icon.ico
UninstallDisplayIcon={app}\outspike.exe
OutputDir=..\..\dist
OutputBaseFilename=Outspike-{#MyTarget}-Setup
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
MinVersion=10.0.17763
ArchitecturesAllowed={#MyArch}
ArchitecturesInstallIn64BitMode={#MyArch}

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\..\target\{#MyTarget}\release\outspike.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\{#MyTarget}\release\outspike-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-MIT"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE-APACHE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Outspike"; Filename: "{app}\outspike.exe"
Name: "{autodesktop}\Outspike"; Filename: "{app}\outspike.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\outspike.exe"; Description: "{cm:LaunchProgram,Outspike}"; Flags: nowait postinstall skipifsilent
