#!/bin/bash
# Aplikasi macOS dalam dua .dmg terpisah, Apple Silicon dan Intel, supaya unduhannya kecil
set -euo pipefail
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=11.0
cargo build --release --locked --target aarch64-apple-darwin --target x86_64-apple-darwin
t=$(mktemp -d); app="$t/isi/Synaptic Code.app/Contents"; mkdir -p "$app/MacOS" "$app/Resources" "$t/i.iconset" dist
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon.png --out "$t/i.iconset/icon_${s}x$s.png" >/dev/null
  sips -z $((s*2)) $((s*2)) assets/icon.png --out "$t/i.iconset/icon_${s}x$s@2x.png" >/dev/null
done
iconutil -c icns "$t/i.iconset" -o "$app/Resources/icon.icns"
cat > "$app/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Synaptic Code</string>
<key>CFBundleDisplayName</key><string>Synaptic Code</string>
<key>CFBundleIdentifier</key><string>id.synapticai.code</string>
<key>CFBundleExecutable</key><string>synaptic-code</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$v</string>
<key>CFBundleVersion</key><string>$v</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSLocalNetworkUsageDescription</key><string>Untuk mengendalikan agent di komputer lain, atau dikendalikan dari sana, lewat WiFi yang sama.</string>
</dict></plist>
P
ln -s /Applications "$t/isi/Applications"
for x in aarch64:apple-silicon x86_64:intel; do
  cp "target/${x%%:*}-apple-darwin/release/synaptic-code" "$app/MacOS/synaptic-code"
  codesign --force --deep -s - "$t/isi/Synaptic Code.app"
  hdiutil create -quiet -ov -volname "Synaptic Code" -srcfolder "$t/isi" -format ULMO "dist/SynapticCode-$v-mac-${x#*:}.dmg"
done
rm -rf "$t"
