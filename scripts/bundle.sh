#!/bin/sh
# Build target/release/screenfreeze.app, a menu-bar-only app bundle.
# The bundle gives macOS a stable identity for the Screen Recording permission.
set -e
cd "$(dirname "$0")/.."
cargo build --release
APP=target/release/screenfreeze.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp target/release/screenfreeze "$APP/Contents/MacOS/screenfreeze"
VERSION=$(grep '^version' Cargo.toml | head -1 | cut -d'"' -f2)
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>screenfreeze</string>
  <key>CFBundleDisplayName</key><string>screenfreeze</string>
  <key>CFBundleIdentifier</key><string>com.cominvent.screenfreeze</string>
  <key>CFBundleExecutable</key><string>screenfreeze</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --sign - "$APP"
echo "Built $APP"
