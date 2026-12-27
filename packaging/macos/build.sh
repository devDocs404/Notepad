#!/usr/bin/env bash
# Builds the macOS package of the new app: dist/next/Notepad-next-<version>-macos-universal.dmg,
# for Apple and Intel processors. Needs macOS with the Xcode command line tools, and cargo.
#
# Without these variables the app is signed for this computer only; elsewhere macOS then warns about it:
#   MACOS_SIGN_IDENTITY   "Developer ID Application: Name (TEAMID)", from the keychain
#   MACOS_NOTARY_PROFILE  what `xcrun notarytool store-credentials` saved; needs MACOS_SIGN_IDENTITY
# Usage: packaging/macos/build.sh
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."
. packaging/common.sh
trap 'echo "packaging/macos/build.sh failed in line $LINENO" >&2' ERR
identity=${MACOS_SIGN_IDENTITY:-}
notary=${MACOS_NOTARY_PROFILE:-}
if [ -n "$notary" ] && [ -z "$identity" ]; then
  echo "MACOS_NOTARY_PROFILE needs MACOS_SIGN_IDENTITY: Apple only takes signed apps" >&2
  exit 1
fi

export MACOSX_DEPLOYMENT_TARGET=11.0
slices=()
for t in aarch64-apple-darwin x86_64-apple-darwin; do
  rustup target add $t
  cargo build --release --locked -p np-desktop --target $t
  slices+=("$target/$t/release/notepad-next")
done

mkdir -p "$dist"
dmg=$dist/Notepad-next-$version-macos-universal.dmg
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# ---- the app
app=$work/dmg/Notepad.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create "${slices[@]}" -output "$app/Contents/MacOS/notepad-next"
lipo "$app/Contents/MacOS/notepad-next" -verify_arch arm64 x86_64
sed "s/@VERSION@/$version/; s/@MACOS@/$MACOSX_DEPLOYMENT_TARGET/" packaging/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
cp LICENSE "$app/Contents/Resources/LICENSE.txt"

icons=$work/Notepad.iconset
mkdir "$icons"
icon_png "$work/icon.png"
for size in 16 32 128 256; do
  sips -z $size $size "$work/icon.png" --out "$icons/icon_${size}x$size.png" >/dev/null
  # For Retina screens; the picture has no more than 256 pixels.
  if [ $size -lt 256 ]; then
    sips -z $((size * 2)) $((size * 2)) "$work/icon.png" --out "$icons/icon_${size}x$size@2x.png" >/dev/null
  fi
done
iconutil --convert icns "$icons" --output "$app/Contents/Resources/Notepad.icns"

if [ -n "$identity" ]; then
  codesign --force --options runtime --timestamp --sign "$identity" "$app"
else
  codesign --force --sign - "$app"
fi
codesign --verify --strict --verbose "$app"

# ---- the disk image
ln -s /Applications "$work/dmg/Applications"
rm -f "$dmg"
hdiutil create -volname Notepad -srcfolder "$work/dmg" -format UDZO "$dmg"
if [ -n "$identity" ]; then
  codesign --timestamp --sign "$identity" "$dmg"
fi
if [ -n "$notary" ]; then
  xcrun notarytool submit "$dmg" --keychain-profile "$notary" --wait
  # Fails when Apple refused the app.
  xcrun stapler staple "$dmg"
fi
ls -l "$dmg"
