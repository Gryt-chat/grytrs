#!/bin/sh
# Builds GrytRS.app: the release binary, the voice helper next to it, and the Info.plist macOS
# reads permission prompts from. Usage: scripts/bundle-mac.sh <gryt-voice> [identity] [out dir] [profile]
# With a provisioning profile for chat.gryt.rs.mac the app may read Gryt's seed from iCloud Keychain.
# With NOTARY_KEY (an App Store Connect .p8), NOTARY_KEY_ID and NOTARY_ISSUER set, a Developer ID
# build is notarized and stapled, with a DMG to install from and what the updater takes next to it: a
# .tar.xz, and a zip for apps up to 1.1. Needs xz 5.4 for its arm64 filter.
set -eu
voice=${1:?path to a built gryt-voice}
identity=${2:-}
out=${3:-target/bundle}
profile=${4:-}
root=$(cd "$(dirname "$0")/.." && pwd)
# Apple's timestamp server now and then answers with a clock error; a second try goes through.
sign() {
  codesign --force --options runtime --timestamp "$@" || { sleep 5; codesign --force --options runtime --timestamp "$@"; } || { sleep 15; codesign --force --options runtime --timestamp "$@"; }
}
app="$out/GrytRS.app"

cargo build --profile app -p gryt-desktop -p gryt-helper --manifest-path "$root/Cargo.toml"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/target/app/gryt-desktop" "$app/Contents/MacOS/gryt-desktop"
# The app is arm64 only, and the voice helper is built for both.
lipo "$voice" -thin arm64 -output "$app/Contents/MacOS/gryt-voice" 2>/dev/null || cp "$voice" "$app/Contents/MacOS/gryt-voice"
cp "$root/target/app/gryt-helper" "$app/Contents/MacOS/gryt-helper"
# Crash reports then say "gryt-desktop + N". With the copy kept here: atos -o symbols/gryt-desktop -offset $(printf %x N)
mkdir -p "$out/symbols"
for bin in "$app/Contents/MacOS"/*; do
  cp "$bin" "$out/symbols/"
  strip "$bin"
done
# The Dock wants Apple's rounded square, which the Electron app's icon-macos.png already is.
icons=$(mktemp -d)/AppIcon.iconset
mkdir -p "$icons"
for size in 16 32 128 256 512; do
  sips -z $size $size "$root/crates/gryt-desktop/assets/icon-macos.png" --out "$icons/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) "$root/crates/gryt-desktop/assets/icon-macos.png" --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/AppIcon.icns"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/crates/gryt-desktop/Cargo.toml" | head -1)

# The id stays chat.gryt.rs.mac so permissions granted to earlier builds carry over. The usage
# strings are the Electron app's, from electron-builder.yml.
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>chat.gryt.rs.mac</string>
  <key>CFBundleName</key><string>GrytRS</string>
  <key>CFBundleDisplayName</key><string>GrytRS</string>
  <key>CFBundleExecutable</key><string>gryt-desktop</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.social-networking</string>
  <key>CFBundleURLTypes</key><array><dict><key>CFBundleURLName</key><string>Gryt</string><key>CFBundleURLSchemes</key><array><string>gryt</string></array></dict></array>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Gryt Chat uses your microphone for voice chat.</string>
  <key>NSCameraUsageDescription</key><string>Gryt Chat uses your camera for video chat.</string>
  <key>NSAudioCaptureUsageDescription</key><string>Gryt Chat can capture audio when you choose to share your screen.</string>
  <key>NSScreenCaptureUsageDescription</key><string>Gryt Chat lets you share your screen.</string>
  <key>NSLocalNetworkUsageDescription</key><string>Connect to a Gryt server on this network.</string>
</dict>
</plist>
PLIST

# Homebrew's libdav1d, which image links for AVIF. A tester has no Homebrew, and the hardened
# runtime won't load a library signed by anyone else, so it ships inside and is signed with the app.
mkdir -p "$app/Contents/Frameworks"
for bin in gryt-desktop; do
  for lib in $(otool -L "$app/Contents/MacOS/$bin" | awk '/\/opt\/homebrew\//{print $1}'); do
    name=$(basename "$lib")
    if [ ! -e "$app/Contents/Frameworks/$name" ]; then
      cp "$lib" "$app/Contents/Frameworks/$name"
      chmod u+w "$app/Contents/Frameworks/$name"
      install_name_tool -id "@rpath/$name" "$app/Contents/Frameworks/$name"
      [ -n "$identity" ] && sign -s "$identity" "$app/Contents/Frameworks/$name"
    fi
    install_name_tool -change "$lib" "@executable_path/../Frameworks/$name" "$app/Contents/MacOS/$bin"
  done
  if otool -L "$app/Contents/MacOS/$bin" | grep -q /opt/homebrew/; then
    echo "$bin still linked against Homebrew" >&2
    exit 1
  fi
done

# The keychain group is only allowed with a profile that grants it; without one macOS won't launch the app.
entitlements="$root/scripts/entitlements.mac.plist"
if [ -n "$profile" ]; then
  cp "$profile" "$app/Contents/embedded.provisionprofile"
  entitlements=$(mktemp -d)/entitlements.plist
  cat > "$entitlements" <<ENT
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>com.apple.security.device.audio-input</key><true/>
    <key>com.apple.security.device.camera</key><true/>
    <key>com.apple.application-identifier</key><string>8883W2XTQ8.chat.gryt.rs.mac</string>
    <key>com.apple.developer.team-identifier</key><string>8883W2XTQ8</string>
    <key>keychain-access-groups</key><array><string>8883W2XTQ8.chat.gryt.app</string></array>
</dict>
</plist>
ENT
fi
if [ -n "$identity" ]; then
  sign --entitlements "$root/scripts/entitlements.mac.plist" -s "$identity" "$app/Contents/MacOS/gryt-voice"
  sign -s "$identity" "$app/Contents/MacOS/gryt-helper"
  sign --entitlements "$entitlements" -s "$identity" "$app"
fi

if [ -n "${NOTARY_KEY:-}" ]; then
  zip="$out/GrytRS-$version-mac-arm64.zip"
  rm -f "$zip"
  ditto -c -k --keepParent "$app" "$zip"
  xcrun notarytool submit "$zip" --key "$NOTARY_KEY" --key-id "${NOTARY_KEY_ID:?}" --issuer "${NOTARY_ISSUER:?}" --wait
  xcrun stapler staple "$app"
  # Zipped again, so the copy handed out carries the ticket and opens offline.
  rm -f "$zip"
  ditto -c -k --keepParent "$app" "$zip"
  echo "$zip"
  "$root/scripts/tar-xz.sh" "$app" "$out/GrytRS-$version-mac-arm64.tar.xz"
  # The DMG is what people install from, like the Electron app's: drag GrytRS into Applications.
  dmg="$out/GrytRS-$version-mac-arm64.dmg"
  stage=$(mktemp -d)/GrytRS
  mkdir -p "$stage"
  ditto "$app" "$stage/GrytRS.app"
  ln -s /Applications "$stage/Applications"
  rm -f "$dmg"
  # hdiutil now and then fails with "Resource busy" on CI runners; a second try goes through.
  hdiutil create -volname GrytRS -srcfolder "$stage" -fs HFS+ -format ULMO -ov "$dmg" || { sleep 10; hdiutil create -volname GrytRS -srcfolder "$stage" -fs HFS+ -format ULMO -ov "$dmg"; }
  sign -s "$identity" "$dmg"
  xcrun notarytool submit "$dmg" --key "$NOTARY_KEY" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER" --wait
  xcrun stapler staple "$dmg"
  echo "$dmg"
fi
echo "$app"
