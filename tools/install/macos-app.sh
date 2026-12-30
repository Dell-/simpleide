#!/usr/bin/env bash
# Packs the built program as "Simple IDE.app": macOS starts a program that lies in no app through Terminal. The workflow
# "Release" runs this on macOS.
#   tools/install/macos-app.sh <folder with the built files> <zip to write> <file>...
# The files lie together in Contents/MacOS, where the program updates itself like one in any other folder. So Info.plist
# names no version: it would stay the first one.
set -euo pipefail
usage="usage: macos-app.sh <built folder> <zip> <file>..."
built=${1:?$usage}
zip=${2:?$usage}
shift 2
(($#)) || { echo "$usage" >&2; exit 2; }
work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/app.XXXXXX")
trap 'rm -rf "$work"' EXIT
app="$work/Simple IDE.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for file; do cp "$built/$file" "$app/Contents/MacOS/"; done
cp LICENSE NOTICE "$app/Contents/Resources/"
# The drawing goes along: it holds the licence of the icon's glyph.
icon=crates/frame/icon
cp "$icon/icon.svg" "$icon/macos.icns" "$app/Contents/Resources/"
iconutil -c iconset -o "$work/read.iconset" "$icon/macos.icns"
# The usage texts: Apple requires them of an app that uses these, and macOS counts a terminal's programs as the app.
cat >"$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>simple-ide</string>
  <key>CFBundleIconFile</key><string>macos</string>
  <key>CFBundleIdentifier</key><string>io.github.dell-.simpleide</string>
  <key>CFBundleName</key><string>Simple IDE</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppleEventsUsageDescription</key><string>A program in a terminal of Simple IDE wants to control another app.</string>
  <key>NSCameraUsageDescription</key><string>A program in a terminal of Simple IDE wants to use the camera.</string>
  <key>NSMicrophoneUsageDescription</key><string>A program in a terminal of Simple IDE wants to use the microphone.</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
# Signed by nobody ("-"): without any seal macOS calls a downloaded app damaged and offers no way to open it.
# A helper first: the seal of the app takes in what it holds.
for file; do [[ $file == simple-ide ]] || codesign --force --sign - "$app/Contents/MacOS/$file"; done
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" "$zip"
