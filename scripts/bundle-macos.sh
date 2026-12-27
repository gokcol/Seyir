#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
cargo build --locked --release

target_dir=${CARGO_TARGET_DIR:-target}
architecture=$(uname -m)
app="dist/macos-$architecture/Seyir.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$target_dir/release/seyir" "$app/Contents/MacOS/Seyir"
install -m 644 packaging/macos/Info.plist "$app/Contents/Info.plist"
install -m 644 packaging/macos/Seyir.icns "$app/Contents/Resources/Seyir.icns"
plist="$app/Contents/Info.plist"
plutil -lint "$plist"
project=$(plutil -extract UTExportedTypeDeclarations.0.UTTypeIdentifier raw "$plist")
if [ "$(plutil -extract 'UTExportedTypeDeclarations.0.UTTypeTagSpecification.public\.filename-extension.0' raw "$plist")" != seyir ] ||
   [ "$(plutil -extract CFBundleDocumentTypes.0.LSItemContentTypes.0 raw "$plist")" != "$project" ] ||
   [ "$(plutil -extract CFBundleDocumentTypes.0.CFBundleTypeRole raw "$plist")" != Editor ]; then
    echo "Missing Seyir project registration" >&2
    exit 1
fi
codesign --force --sign - "$app"
codesign --verify --strict "$app"
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
ditto -c -k --sequesterRsrc --keepParent "$app" "dist/Seyir-$version-macos-$architecture.zip"
sh scripts/bundle-macos-dmg.sh "$app" "dist/Seyir-$version-macos-$architecture.dmg"
