#!/bin/sh
# Makes Sloppify.app (and Sloppify.dmg) from a built binary.
#   macos/build-app.sh path/to/sloppify [output-folder]
# The binary can be a universal one (see the lipo line in the README).
set -e
BIN="${1:?usage: build-app.sh path/to/sloppify [output-folder]}"
OUT="${2:-.}"
HERE="$(cd "$(dirname "$0")" && pwd)"
APP="$OUT/Sloppify.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/sloppify"
chmod +x "$APP/Contents/MacOS/sloppify"
cp "$HERE/Info.plist" "$APP/Contents/Info.plist"
cp "$HERE/../assets/sloppify.icns" "$APP/Contents/Resources/sloppify.icns"
# a signature (even a free "ad-hoc" one) is required for the app to start on Apple Silicon
codesign --force --deep --sign - "$APP" || echo "codesign not available: the app may not start on Apple Silicon"
hdiutil create -volname Sloppify -srcfolder "$APP" -ov -format UDZO "$OUT/Sloppify.dmg"
echo "made $APP and $OUT/Sloppify.dmg"
