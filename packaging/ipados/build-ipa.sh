#!/bin/bash
# PressCraft for iPhone and iPad (ARM64, iOS and iPadOS 15 or later), from a Mac with Xcode: the
# app package target/dist/PressCraft-<version>-iOS.ipa.
#
#   packaging/ipados/build-ipa.sh             builds it first
#   packaging/ipados/build-ipa.sh --no-build  uses the program already built
#
# It carries an ad-hoc signature: AltStore, Sideloadly or TrollStore install it on an iPhone or
# iPad, and Xcode or Apple Configurator with an Apple account (the free one works for your own
# devices); the App Store needs Apple's developer account.
set -euo pipefail
APP="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$APP"
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null 2>&1 || { echo "No encuentro Rust (cargo). Instálalo desde https://rustup.rs" >&2; exit 1; }
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
TARGET=aarch64-apple-ios
BIN="target/$TARGET/release/PressCraft"
# The oldest system it opens on, the same for the program and for its Info.plist.
IPHONEOS_DEPLOYMENT_TARGET="$(/usr/libexec/PlistBuddy -c 'Print :MinimumOSVersion' packaging/ipados/Info.plist)"
export IPHONEOS_DEPLOYMENT_TARGET

if [ "${1:-}" != "--no-build" ]; then
  xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1 || { echo "Falta el SDK de iPhone y iPad: instala Xcode." >&2; exit 1; }
  rustup target add "$TARGET" >/dev/null 2>&1 || true
  cargo build --release --target "$TARGET"
fi
[ -f "$BIN" ] || { echo "Falta $BIN: compílalo primero (sin --no-build)." >&2; exit 1; }

WORK="$APP/target/dist/ios"
rm -rf "$WORK"
BUNDLE="$WORK/Payload/PressCraft.app"
mkdir -p "$BUNDLE"
cp "$BIN" "$BUNDLE/PressCraft"
chmod 755 "$BUNDLE/PressCraft"
cp packaging/ipados/Info.plist "$BUNDLE/Info.plist"
# iOS wants up to three numbers here (0.3.0, not 0.3.0-beta).
NUMBER="${VERSION%%[-+]*}"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $NUMBER" -c "Set :CFBundleVersion $NUMBER" "$BUNDLE/Info.plist"
plutil -lint "$BUNDLE/Info.plist" >/dev/null
printf 'APPL????' > "$BUNDLE/PkgInfo"
# The icon at the sizes its Info.plist names (iPhone 60 points at 2x and 3x, iPad 76 and 83.5
# points at 2x), scaled by macOS from PressCraft's own icon (`PressCraft --write-icons` draws it:
# presscraft-ios-1024.png, kept here as AppIcon-1024.png).
for spec in "120 AppIcon60x60@2x.png" "180 AppIcon60x60@3x.png" "152 AppIcon76x76@2x~ipad.png" "167 AppIcon83.5x83.5@2x~ipad.png"; do
  set -- $spec
  sips -z "$1" "$1" packaging/ipados/AppIcon-1024.png --out "$BUNDLE/$2" >/dev/null
done

codesign --force --sign - "$BUNDLE"
codesign --verify --strict "$BUNDLE"

IPA="$APP/target/dist/PressCraft-$VERSION-iOS.ipa"
rm -f "$IPA"
(cd "$WORK" && zip -qry "$IPA" Payload)
echo "Listo: $IPA ($(du -h "$IPA" | cut -f1))"
