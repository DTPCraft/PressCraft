#!/bin/bash
# PressCraft for the Mac: builds it for Apple Silicon and for Intel, joins both into one universal
# app (each Mac runs the half made for its processor by itself) and puts it in a disk image with a
# shortcut to Applications: target/dist/PressCraft-<version>-macOS.dmg.
#
#   packaging/macos/build-dmg.sh             builds both versions first
#   packaging/macos/build-dmg.sh --no-build  uses the ones already built
#
# Signing: with APPLE_SIGNING_IDENTITY (a "Developer ID Application: …" certificate in the
# keychain) the app is signed with it; otherwise it gets an ad-hoc signature, which every Mac
# needs to open it at all, and macOS asks once before opening it (README.md, «Instaladores»).
set -euo pipefail
APP="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$APP"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
ARM=target/aarch64-apple-darwin/release/PressCraft
INTEL=target/x86_64-apple-darwin/release/PressCraft

if [ "${1:-}" != "--no-build" ]; then
  for t in aarch64-apple-darwin x86_64-apple-darwin; do
    rustup target add "$t" >/dev/null 2>&1 || true
    cargo build --release --target "$t"
  done
fi
for b in "$ARM" "$INTEL"; do
  [ -x "$b" ] || { echo "Falta $b: compílalo primero (sin --no-build)." >&2; exit 1; }
done

WORK="$APP/target/dist/macos"
rm -rf "$WORK"
BUNDLE="$WORK/PressCraft.app"
mkdir -p "$BUNDLE/Contents/MacOS" "$BUNDLE/Contents/Resources"

# One program with both processors inside.
lipo -create -output "$BUNDLE/Contents/MacOS/PressCraft" "$ARM" "$INTEL"
echo "Programa universal: $(lipo -archs "$BUNDLE/Contents/MacOS/PressCraft")"

# The icon, drawn by PressCraft itself at every size the Mac uses (it writes the .icns too:
# `iconutil` refuses every icon set on macOS 26).
ICONS="$WORK/icons"
"$BUNDLE/Contents/MacOS/PressCraft" --write-icons "$ICONS"
cp "$ICONS/presscraft.icns" "$BUNDLE/Contents/Resources/PressCraft.icns"

cat > "$BUNDLE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>app.presscraft</string>
  <key>CFBundleName</key><string>PressCraft</string>
  <key>CFBundleDisplayName</key><string>PressCraft</string>
  <key>CFBundleExecutable</key><string>PressCraft</string>
  <key>CFBundleIconFile</key><string>PressCraft</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleDevelopmentRegion</key><string>es</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
  <key>LSMinimumSystemVersion</key><string>10.15</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$BUNDLE/Contents/Info.plist" >/dev/null

if [ -n "${APPLE_SIGNING_IDENTITY:-}" ]; then
  codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$BUNDLE"
  echo "Firmada con: $APPLE_SIGNING_IDENTITY"
else
  codesign --force --sign - "$BUNDLE"
  echo "Firma local (ad hoc): macOS preguntará una vez antes de abrirla."
fi
codesign --verify --strict "$BUNDLE"

# The disk image: the app and a shortcut to Applications, to drag it there.
STAGE="$WORK/dmg"
mkdir -p "$STAGE"
cp -R "$BUNDLE" "$STAGE/"
ln -s /Applications "$STAGE/Aplicaciones"
DMG="$APP/target/dist/PressCraft-$VERSION-macOS.dmg"
rm -f "$DMG"
made=0
# hdiutil sometimes answers «Resource busy» for a moment (it happens on GitHub's Macs): retry.
for attempt in 1 2 3; do
  if hdiutil create -volname "PressCraft $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG" >/dev/null 2>"$WORK/hdiutil.log"; then
    made=1
    break
  fi
  sleep 3
done
if [ "$made" = 0 ]; then
  # Where disk images can't be attached (some sandboxes answer «Device not configured»): the file
  # system is written straight into an image, which is then compressed.
  echo "hdiutil create no pudo ($(tail -n 1 "$WORK/hdiutil.log")); se crea con makehybrid."
  hdiutil makehybrid -hfs -hfs-volume-name "PressCraft $VERSION" -default-volume-name "PressCraft $VERSION" -o "$WORK/raw.dmg" "$STAGE" >/dev/null
  hdiutil convert "$WORK/raw.dmg" -format UDZO -o "$DMG" >/dev/null
  rm -f "$WORK/raw.dmg"
fi
echo "Listo: $DMG ($(du -h "$DMG" | cut -f1))"
