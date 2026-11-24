#!/bin/sh
# Builds GrytRS.app: the release binary, the voice helper next to it, and the Info.plist macOS
# reads permission prompts from. Usage: scripts/bundle-mac.sh <gryt-voice> [identity] [out dir] [profile]
# With a provisioning profile for chat.gryt.rs.mac the app may read Gryt's seed from iCloud Keychain.
set -eu
voice=${1:?path to a built gryt-voice}
identity=${2:-}
out=${3:-target/bundle}
profile=${4:-}
root=$(cd "$(dirname "$0")/.." && pwd)
app="$out/GrytRS.app"

cargo build --release -p gryt-desktop --manifest-path "$root/Cargo.toml"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/target/release/gryt-desktop" "$app/Contents/MacOS/gryt-desktop"
cp "$voice" "$app/Contents/MacOS/gryt-voice"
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
for lib in $(otool -L "$app/Contents/MacOS/gryt-desktop" | awk '/\/opt\/homebrew\//{print $1}'); do
  name=$(basename "$lib")
  cp "$lib" "$app/Contents/Frameworks/$name"
  chmod u+w "$app/Contents/Frameworks/$name"
  install_name_tool -id "@rpath/$name" "$app/Contents/Frameworks/$name"
  install_name_tool -change "$lib" "@executable_path/../Frameworks/$name" "$app/Contents/MacOS/gryt-desktop"
  [ -n "$identity" ] && codesign --force --options runtime -s "$identity" "$app/Contents/Frameworks/$name"
done
if otool -L "$app/Contents/MacOS/gryt-desktop" | grep -q /opt/homebrew/; then
  echo "still linked against Homebrew" >&2
  exit 1
fi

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
  codesign --force --options runtime --entitlements "$root/scripts/entitlements.mac.plist" -s "$identity" "$app/Contents/MacOS/gryt-voice"
  codesign --force --options runtime --entitlements "$entitlements" -s "$identity" "$app"
fi
echo "$app"
