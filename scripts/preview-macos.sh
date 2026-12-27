#!/bin/sh
# Build a test app without registering it as a Finder image handler.
set -eu
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
preview=1
SEYIR_PREVIEW_NUMBER="$preview" cargo build --locked --release --features preview
source_plist=packaging/macos/Info.plist
version=$(plutil -extract CFBundleShortVersionString raw "$source_plist")
series=${version%.*}
name="Seyir $series Preview $preview"
app="dist/development/Mac Previews/$name.app"
plist="$app/Contents/Info.plist"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "${CARGO_TARGET_DIR:-target}/release/seyir" "$app/Contents/MacOS/Seyir"
install -m 644 packaging/macos/Seyir.icns "$app/Contents/Resources/Seyir.icns"
install -m 644 "$source_plist" "$plist"
plutil -remove CFBundleDocumentTypes "$plist"
plutil -remove UTExportedTypeDeclarations "$plist"
plutil -replace CFBundleIdentifier -string "io.github.gokcol.seyir.preview$(echo "$series" | tr -d .)b$preview" "$plist"
plutil -replace CFBundleName -string "$name" "$plist"
plutil -replace CFBundleDisplayName -string "$name" "$plist"
plutil -lint "$plist"
codesign --force --options runtime --sign - "$app"
codesign --verify --strict --deep --verbose=2 "$app"
ditto -c -k --keepParent "$app" "${app%.app}.zip"
printf '%s\n' "$app"
