; PressCraft for Windows: one installer for every 64-bit PC. It carries PressCraft built for x64
; (Intel and AMD) and for ARM64 (Snapdragon and other ARM PCs), sees which processor the PC has
; and installs only the one made for it. Compiled with Inno Setup 6.3 or later by
; build-installer.ps1 (or the GitHub build), which passes the version:
;   ISCC.exe /DAppVersion=0.2.0 packaging\windows\PressCraft.iss
; Paths are relative to this file; the programs and the icon must be built first.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#define Root "..\.."

[Setup]
AppId={{6E1F3B2C-5A4D-4C8E-9B7A-2D3F1E0C9A51}
AppName=PressCraft
AppVersion={#AppVersion}
AppVerName=PressCraft {#AppVersion}
AppPublisher=PressCraft
AppComments=Ilustración, maquetación y fotografía en una sola app (modos Draw, Form y Pixel)
DefaultDirName={autopf}\PressCraft
DefaultGroupName=PressCraft
DisableProgramGroupPage=yes
; Installs for every user (with the administrator's permission) or, if chosen, only for this one.
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=commandline dialog
; Only 64-bit Windows 10 or 11 on x64 or ARM64; installed as a 64-bit program on both.
ArchitecturesAllowed=x64compatible or arm64
ArchitecturesInstallIn64BitMode=x64compatible or arm64
MinVersion=10.0
OutputDir={#Root}\target\dist
OutputBaseFilename=PressCraft-{#AppVersion}-Windows-Setup
SetupIconFile={#Root}\target\dist\windows\icons\presscraft.ico
UninstallDisplayIcon={app}\PressCraft.exe
UninstallDisplayName=PressCraft
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
; Exactly one of the two programs is installed, as PressCraft.exe.
Source: "{#Root}\target\x86_64-pc-windows-msvc\release\PressCraft.exe"; DestDir: "{app}"; Check: InstallX64; Flags: ignoreversion
Source: "{#Root}\target\aarch64-pc-windows-msvc\release\PressCraft.exe"; DestDir: "{app}"; Check: InstallArm64; Flags: ignoreversion
Source: "{#Root}\target\dist\windows\icons\presscraft.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\PressCraft"; Filename: "{app}\PressCraft.exe"; IconFilename: "{app}\presscraft.ico"; Comment: "Ilustración, maquetación y fotografía"
Name: "{autodesktop}\PressCraft"; Filename: "{app}\PressCraft.exe"; IconFilename: "{app}\presscraft.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\PressCraft.exe"; Description: "{cm:LaunchProgram,PressCraft}"; Flags: nowait postinstall skipifsilent

[Code]
// The PC's own processor decides: ARM64 PCs get the ARM64 build (they could run the x64 one
// only through emulation, more slowly); every other 64-bit PC gets the x64 build.
function InstallArm64: Boolean;
begin
  Result := Is64BitInstallMode and (ProcessorArchitecture = paArm64);
end;

function InstallX64: Boolean;
begin
  Result := Is64BitInstallMode and (ProcessorArchitecture <> paArm64);
end;
