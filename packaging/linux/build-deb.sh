#!/bin/bash
# PressCraft for Linux (Debian, Ubuntu, Linux Mint, Pop!_OS, Raspberry Pi OS 64-bit…): one .deb for
# 64-bit PCs (amd64) and ARM computers (arm64). It carries both programs; when it's installed it
# sees which one the computer needs, keeps that one, removes the other and adds PressCraft to the
# applications menu: target/dist/presscraft_<version>_all.deb.
#
#   packaging/linux/build-deb.sh             builds both programs first
#   packaging/linux/build-deb.sh --no-build  uses the ones already built
#
# Runs on Debian or Ubuntu with Rust, dpkg-deb and, for the ARM64 half on a PC (or the x64 half on
# an ARM computer), the cross compiler: sudo apt install gcc-aarch64-linux-gnu (or
# gcc-x86-64-linux-gnu).
set -euo pipefail
APP="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$APP"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
X64=target/x86_64-unknown-linux-gnu/release/PressCraft
ARM=target/aarch64-unknown-linux-gnu/release/PressCraft

if [ "${1:-}" != "--no-build" ]; then
  rustup target add x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu >/dev/null 2>&1 || true
  # The half for the other processor needs its cross linker (the libraries PressCraft draws with
  # are loaded when it starts, so nothing else is needed to build it).
  if [ "$(uname -m)" = x86_64 ]; then
    export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="${CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER:-aarch64-linux-gnu-gcc}"
  else
    export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="${CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER:-x86_64-linux-gnu-gcc}"
  fi
  cargo build --release --target x86_64-unknown-linux-gnu
  cargo build --release --target aarch64-unknown-linux-gnu
fi
for b in "$X64" "$ARM"; do
  [ -x "$b" ] || { echo "Falta $b: compílalo primero (sin --no-build)." >&2; exit 1; }
done

# The oldest system library (glibc) each program asks for: the package asks for at least that.
glibc_of() { readelf -V "$1" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -n 1; }
GLIBC="$(printf '%s\n%s\n' "$(glibc_of "$X64")" "$(glibc_of "$ARM")" | sort -V | tail -n 1)"

WORK="$APP/target/dist/linux"
ROOT="$WORK/presscraft"
rm -rf "$WORK"
mkdir -p "$ROOT/DEBIAN" "$ROOT/usr/lib/presscraft/amd64" "$ROOT/usr/lib/presscraft/arm64" \
  "$ROOT/usr/share/applications" "$ROOT/usr/share/doc/presscraft"
install -m 755 "$X64" "$ROOT/usr/lib/presscraft/amd64/PressCraft"
install -m 755 "$ARM" "$ROOT/usr/lib/presscraft/arm64/PressCraft"

# The icon at every size of the icon theme, drawn by PressCraft itself (with the program this
# computer can run).
case "$(uname -m)" in aarch64 | arm64) HOST="$ARM" ;; *) HOST="$X64" ;; esac
"$HOST" --write-icons "$WORK/icons"
for n in 16 32 48 64 128 256 512; do
  mkdir -p "$ROOT/usr/share/icons/hicolor/${n}x${n}/apps"
  install -m 644 "$WORK/icons/presscraft-$n.png" "$ROOT/usr/share/icons/hicolor/${n}x${n}/apps/presscraft.png"
done

cat > "$ROOT/usr/share/applications/presscraft.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=PressCraft
GenericName=Ilustración, maquetación y fotografía
GenericName[en]=Illustration, page layout and photo editing
Comment=Dibuja, maqueta publicaciones y retoca fotos (modos Draw, Form y Pixel)
Comment[en]=Draw, lay out publications and retouch photos (Draw, Form and Pixel modes)
Exec=presscraft %F
Icon=presscraft
Terminal=false
StartupWMClass=presscraft
Categories=Graphics;2DGraphics;VectorGraphics;RasterGraphics;Publishing;
MimeType=application/pdf;
Keywords=ilustración;maquetación;fotografía;vector;píxeles;pdf;imprimir;
DESKTOP

cat > "$ROOT/usr/share/doc/presscraft/copyright" <<'COPYRIGHT'
PressCraft
Los iconos de la interfaz son de Lucide (https://lucide.dev), licencia ISC.
COPYRIGHT

SIZE_KB="$(du -sk "$ROOT/usr" | cut -f1)"
cat > "$ROOT/DEBIAN/control" <<CONTROL
Package: presscraft
Version: $VERSION
Section: graphics
Priority: optional
Architecture: all
Installed-Size: $((SIZE_KB / 2))
Depends: libc6 (>= $GLIBC), libgcc-s1, libfontconfig1, libxkbcommon0, libegl1
Recommends: libvulkan1, mesa-vulkan-drivers, libwayland-client0, libxkbcommon-x11-0, libx11-6, libxcursor1, libxrandr2, libxi6, xdg-desktop-portal
Maintainer: PressCraft <packaging@presscraft.invalid>
Description: Ilustración, maquetación y fotografía en una sola app
 PressCraft reúne la ilustración vectorial (Draw), la maquetación de
 publicaciones (Form) y el retoque fotográfico (Pixel) en un mismo documento,
 que guarda en PDF. Este paquete sirve para equipos amd64 y arm64: al
 instalarse conserva solo el programa del procesador del equipo.
CONTROL

# Before unpacking: only amd64 and arm64 computers.
cat > "$ROOT/DEBIAN/preinst" <<'PREINST'
#!/bin/sh
set -e
case "$(dpkg --print-architecture)" in
  amd64 | arm64) ;;
  *)
    echo "PressCraft funciona en equipos amd64 (Intel y AMD de 64 bits) y arm64; este es $(dpkg --print-architecture)." >&2
    exit 1
    ;;
esac
exit 0
PREINST

# After unpacking: keep this computer's program, link it as «presscraft» and refresh the menu.
cat > "$ROOT/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e
if [ "$1" = configure ]; then
  ARCH="$(dpkg --print-architecture)"
  ln -sf "/usr/lib/presscraft/$ARCH/PressCraft" /usr/bin/presscraft
  for other in amd64 arm64; do
    [ "$other" = "$ARCH" ] || rm -f "/usr/lib/presscraft/$other/PressCraft"
  done
  if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications || true; fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true; fi
fi
exit 0
POSTINST

# After removing: the link, and the folders dpkg left because of the program removed above.
cat > "$ROOT/DEBIAN/postrm" <<'POSTRM'
#!/bin/sh
set -e
case "$1" in
  remove | purge)
    rm -f /usr/bin/presscraft
    rmdir /usr/lib/presscraft/amd64 /usr/lib/presscraft/arm64 /usr/lib/presscraft 2>/dev/null || true
    if command -v update-desktop-database >/dev/null 2>&1; then update-desktop-database -q /usr/share/applications || true; fi
    ;;
esac
exit 0
POSTRM
chmod 755 "$ROOT/DEBIAN/preinst" "$ROOT/DEBIAN/postinst" "$ROOT/DEBIAN/postrm"

DEB="$APP/target/dist/presscraft_${VERSION}_all.deb"
rm -f "$DEB"
dpkg-deb --build --root-owner-group "$ROOT" "$DEB" >/dev/null
echo "Listo: $DEB ($(du -h "$DEB" | cut -f1)); pide glibc $GLIBC o posterior."
