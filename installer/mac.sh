#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
case "$(uname -m)" in
  x86_64) arch=Intel ;;
  arm64) arch=AppleSilicon ;;
  *) exit 1 ;;
esac
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
contents="$stage/SketchDown.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources" dist
cp target/release/sketch-down "$contents/MacOS/sketch-down"
cp LICENSE "$contents/Resources/LICENSE.txt"
if [ -f dist/THIRD-PARTY.txt ]; then cp dist/THIRD-PARTY.txt "$contents/Resources/"; fi
ln -s /Applications "$stage/Applications"
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>sketch-down</string>
<key>CFBundleIdentifier</key><string>local.sketch-down</string>
<key>CFBundleName</key><string>SketchDown</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$contents/Info.plist"
lipo -verify_arch "$(uname -m)" "$contents/MacOS/sketch-down"
codesign --force --sign - "$stage/SketchDown.app"
codesign --verify --strict "$stage/SketchDown.app"
dmg="dist/SketchDown-$arch.dmg"
hdiutil create -ov -volname "SketchDown $version" -srcfolder "$stage" -format UDZO "$dmg"
hdiutil verify "$dmg"
