#!/bin/sh
# Build a release binary and wrap it in dist/Zorganic.app (no signing).
set -eu
cd "$(dirname "$0")/.."
cargo build --release
VERSION=$(grep '^version' Cargo.toml | head -1 | cut -d'"' -f2)
APP=dist/Zorganic.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp target/release/zorganic "$APP/Contents/MacOS/zorganic"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Zorganic</string>
  <key>CFBundleDisplayName</key><string>Zorganic</string>
  <key>CFBundleIdentifier</key><string>com.zorganic.spatialfs</string>
  <key>CFBundleExecutable</key><string>zorganic</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST
echo "Built $APP (v$VERSION) — open with: open $APP"
