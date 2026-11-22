# PressCraft for Windows: builds it for x64 and for ARM64 and makes one installer that installs the
# right one on each PC: target\dist\PressCraft-<version>-Windows-Setup.exe.
#
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build-installer.ps1           builds first
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build-installer.ps1 -NoBuild  uses the programs already built
#
# Needs Rust, Visual Studio's C++ build tools with the ARM64 component («MSVC … ARM64/ARM64EC build
# tools») and Inno Setup 6.3 or later (it installs Inno Setup with winget or Chocolatey if missing).
param([switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$App = (Resolve-Path "$PSScriptRoot\..\..").Path
Set-Location $App
$Version = ([regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"')).Groups[1].Value
$Targets = 'x86_64-pc-windows-msvc', 'aarch64-pc-windows-msvc'

if (-not $NoBuild) {
    foreach ($t in $Targets) {
        rustup target add $t | Out-Null
        cargo build --release --target $t
        if ($LASTEXITCODE -ne 0) { throw "No se pudo compilar para $t" }
    }
}
foreach ($t in $Targets) {
    if (-not (Test-Path "target\$t\release\PressCraft.exe")) { throw "Falta target\$t\release\PressCraft.exe: compílalo primero (sin -NoBuild)." }
}

# The icon, drawn by PressCraft itself. The x64 build runs on every 64-bit PC (on ARM64 ones,
# emulated). PressCraft is a window program, so Start-Process waits for it explicitly.
$Icons = Join-Path $App 'target\dist\windows\icons'
New-Item -ItemType Directory -Force $Icons | Out-Null
$p = Start-Process -FilePath (Join-Path $App 'target\x86_64-pc-windows-msvc\release\PressCraft.exe') -ArgumentList '--write-icons', "`"$Icons`"" -Wait -PassThru -NoNewWindow
if ($p.ExitCode -ne 0 -or -not (Test-Path "$Icons\presscraft.ico")) { throw 'No se pudieron escribir los iconos.' }

function Find-Iscc {
    $candidates = @(
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    )
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) { $candidates = @($cmd.Source) + $candidates }
    foreach ($c in $candidates) {
        if ($c -and (Test-Path $c)) {
            # 6.3 is the first that knows ARM64 PCs (x64compatible, arm64).
            try {
                $v = [version](Get-Item $c).VersionInfo.ProductVersion.Split(' ')[0]
                if ($v -ge [version]'6.3') { return $c }
            } catch {
                return $c
            }
        }
    }
    return $null
}
$Iscc = Find-Iscc
if (-not $Iscc) {
    Write-Host 'Instalando Inno Setup...'
    if (Get-Command winget -ErrorAction SilentlyContinue) {
        winget install --id JRSoftware.InnoSetup --exact --silent --accept-package-agreements --accept-source-agreements | Out-Null
    } elseif (Get-Command choco -ErrorAction SilentlyContinue) {
        choco upgrade innosetup -y --no-progress | Out-Null
    }
    $Iscc = Find-Iscc
    if (-not $Iscc) { throw 'Falta Inno Setup 6.3 o posterior: descárgalo de https://jrsoftware.org/isdl.php' }
}

& $Iscc "/DAppVersion=$Version" (Join-Path $App 'packaging\windows\PressCraft.iss')
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup no pudo crear el instalador.' }
$Setup = Join-Path $App "target\dist\PressCraft-$Version-Windows-Setup.exe"
Write-Host "Listo: $Setup ($([math]::Round((Get-Item $Setup).Length / 1MB, 1)) MB)"
