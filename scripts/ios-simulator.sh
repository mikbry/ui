#!/usr/bin/env bash
# Run an example of `mikui` in the iPhone Simulator (#1478). It needs a Mac with
# Xcode, an installed iOS Simulator runtime and the Rust target
# `aarch64-apple-ios-sim`. Nothing is signed for a phone.
#
#   scripts/ios-simulator.sh [example] [device]
#
# `example` is `counter` unless given. `device` is the name or the id of a
# simulated iPhone; without it, one that is already booted is used.
set -euo pipefail

example=${1:-counter}
device=${2:-booted}
target=aarch64-apple-ios-sim
id=com.example.mikui.${example//_/-}
cd "$(dirname "$0")/.."

# Scenes need iOS 13; the rest is what current Xcode versions still build for.
export IPHONEOS_DEPLOYMENT_TARGET=15.0
cargo build --locked -p mikui --example "$example" --target "$target"

out=${CARGO_TARGET_DIR:-target}/$target/debug
app=$out/bundle/$example.app
mkdir -p "$app"
cp "$out/examples/$example" "$app/$example"
# The scene delegate comes from code, so the manifest names none. Without a
# launch screen the system shows the application in a small, scaled window.
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>$example</string>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleName</key><string>$example</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>MinimumOSVersion</key><string>$IPHONEOS_DEPLOYMENT_TARGET</string>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UILaunchScreen</key><dict/>
  <key>UIApplicationSceneManifest</key>
  <dict><key>UIApplicationSupportsMultipleScenes</key><false/></dict>
  <key>UISupportedInterfaceOrientations</key>
  <array>
    <string>UIInterfaceOrientationPortrait</string>
    <string>UIInterfaceOrientationLandscapeLeft</string>
    <string>UIInterfaceOrientationLandscapeRight</string>
  </array>
</dict>
</plist>
PLIST

if [ "$device" != booted ]; then
  # Fails when it is booted already.
  xcrun simctl boot "$device" 2>/dev/null || true
  xcrun simctl bootstatus "$device"
fi
xcrun simctl install "$device" "$app"
xcrun simctl launch --terminate-running-process "$device" "$id"
