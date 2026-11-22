# PressCraft for Windows: builds it for x64 and for ARM64 and makes one installer that installs the
# right one on each PC: target\dist\PressCraft-<version>-Windows-Setup.exe.
#
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build-installer.ps1           builds first
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build-installer.ps1 -NoBuild  uses the programs already built
#
# Needs Rust, Visual Studio's C++ build tools with the ARM64 component («MSVC … ARM64/ARM64EC build
# tools») and Inno Setup 6.3 or later, whatever folder its version uses («Inno Setup 6», «Inno Setup 7»…);
# if it's missing, the script installs it with winget or Chocolatey, or else from jrsoftware.org.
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

# Inno Setup's compiler (ISCC.exe), whatever version installed it and wherever: «Inno Setup 6»,
# «Inno Setup 7» or any later folder, found on the PATH, where its installer recorded it in
# Windows, and in the program folders. The newest one from 6.3 on is used (6.3 is the first that
# knows ARM64 PCs: x64compatible, arm64).
$MinVersion = [version]'6.3'
# Where this script installs it itself when nothing else can (a folder of the user's).
$OwnInno = Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup (PressCraft)'
$Looked = New-Object System.Collections.Generic.List[string]

function Get-IsccVersion([string]$Path) {
    try {
        $info = (Get-Item $Path).VersionInfo
        foreach ($text in @($info.ProductVersion, $info.FileVersion)) {
            $m = [regex]::Match([string]$text, '\d+(\.\d+){1,3}')
            if ($m.Success) { return [version]$m.Value }
        }
    } catch {}
    return $null
}

function Find-Iscc {
    $found = New-Object System.Collections.Generic.List[string]
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) { $found.Add($cmd.Source) }
    # Where Inno Setup's own installer recorded it (its key is «Inno Setup 6_is1», «Inno Setup 7_is1»...).
    $keys = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall',
            'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall',
            'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall'
    foreach ($k in $keys) {
        if (-not $Looked.Contains("$k\Inno Setup*")) { $Looked.Add("$k\Inno Setup*") }
        Get-ChildItem $k -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -like 'Inno Setup*' } | ForEach-Object {
            $loc = (Get-ItemProperty $_.PSPath -ErrorAction SilentlyContinue).InstallLocation
            if ($loc) { $found.Add((Join-Path $loc 'ISCC.exe')) }
        }
    }
    # Every «Inno Setup…» folder of the program folders (ISCC.exe in it or a level below).
    $roots = @(${env:ProgramFiles(x86)}, $env:ProgramFiles, $env:ProgramW6432, (Join-Path $env:LOCALAPPDATA 'Programs')) | Where-Object { $_ } | Select-Object -Unique
    foreach ($r in $roots) {
        if (-not $Looked.Contains("$r\Inno Setup*")) { $Looked.Add("$r\Inno Setup*") }
        Get-ChildItem -Path $r -Directory -Filter 'Inno Setup*' -ErrorAction SilentlyContinue | ForEach-Object {
            Get-ChildItem -Path $_.FullName -Filter 'ISCC.exe' -Recurse -Depth 1 -ErrorAction SilentlyContinue | ForEach-Object { $found.Add($_.FullName) }
        }
    }
    $best = $null
    $bestVersion = $null
    foreach ($c in ($found | Select-Object -Unique)) {
        if (-not (Test-Path $c)) { continue }
        $v = Get-IsccVersion $c
        if ($v -and $v -lt $MinVersion) {
            Write-Host "Inno Setup $v en $c es anterior a la 6.3: no sirve."
            continue
        }
        # A compiler that doesn't say its version counts, after those that do.
        if (-not $v) { $v = $MinVersion }
        if (-not $best -or $v -gt $bestVersion) {
            $best = $c
            $bestVersion = $v
        }
    }
    if ($best) { Write-Host "Inno Setup $bestVersion`: $best" }
    return $best
}

# Installs Inno Setup: with winget or Chocolatey when there are, or else straight from its makers
# (jrsoftware.org) into a folder of its own.
function Install-InnoSetup {
    if (Get-Command winget -ErrorAction SilentlyContinue) {
        Write-Host 'Instalando Inno Setup con winget...'
        winget install --id JRSoftware.InnoSetup --exact --silent --accept-package-agreements --accept-source-agreements | Out-Host
        if (Find-Iscc) { return }
    }
    if (Get-Command choco -ErrorAction SilentlyContinue) {
        Write-Host 'Instalando Inno Setup con Chocolatey...'
        choco upgrade innosetup -y --no-progress | Out-Host
        if (Find-Iscc) { return }
    }
    Write-Host 'Descargando Inno Setup de jrsoftware.org...'
    $setup = Join-Path $env:TEMP 'innosetup-instalador.exe'
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        Invoke-WebRequest -Uri 'https://jrsoftware.org/download.php/is.exe' -OutFile $setup -UseBasicParsing
        $p = Start-Process -FilePath $setup -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', '/CURRENTUSER', "/DIR=`"$OwnInno`"" -Wait -PassThru
        if ($p.ExitCode -ne 0) { Write-Warning "El instalador de Inno Setup terminó con el código $($p.ExitCode)." }
    } catch {
        Write-Warning "No se pudo descargar o instalar Inno Setup: $($_.Exception.Message)"
    }
}

$Iscc = Find-Iscc
if (-not $Iscc) {
    Install-InnoSetup
    $Iscc = Find-Iscc
    if (-not $Iscc) {
        throw "Falta Inno Setup 6.3 o posterior (se buscó en el PATH y en: $($Looked -join '; ')). Descárgalo de https://jrsoftware.org/isdl.php"
    }
}

& $Iscc "/DAppVersion=$Version" (Join-Path $App 'packaging\windows\PressCraft.iss')
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup no pudo crear el instalador.' }
$Setup = Join-Path $App "target\dist\PressCraft-$Version-Windows-Setup.exe"
Write-Host "Listo: $Setup ($([math]::Round((Get-Item $Setup).Length / 1MB, 1)) MB)"
