#!/bin/sh
# A separate Cargo target, staging area and application identity for local QA.
# Never install over the direct build or register another image handler in Finder.
set -eu
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=14.0
export CARGO_TARGET_DIR="$PWD/target/mac-app-store"
store=packaging/macos/store
case ${1:-local} in
    local)
        name='Seyir Store Preview'
        bundle=io.github.gokcol.seyir.store.local
        signing=${SEYIR_LOCAL_SIGN_IDENTITY:--}
        dest=dist/mac-app-store/local
        ;;
    distribution)
        name=Seyir
        bundle=${SEYIR_STORE_BUNDLE_ID:?Set the registered bundle ID}
        signing=${SEYIR_STORE_SIGN_IDENTITY:?Set the Apple Distribution signing identity}
        : "${SEYIR_STORE_INSTALLER_IDENTITY:?Set the Mac Installer Distribution identity}"
        : "${SEYIR_STORE_PROFILE:?Set the Mac App Store distribution profile path}"
        dest=dist/mac-app-store/distribution
        ;;
    *) echo 'Usage: scripts/bundle-macos-store.sh [local|distribution]' >&2; exit 2 ;;
esac

python3 scripts/cargo-macos-store.py build --locked --release --no-default-features --features mac-app-store
scripts/check-macos-store-imports.sh "$CARGO_TARGET_DIR/release/seyir"
mkdir -p "$dest"
work=$(mktemp -d "$dest/build.XXXXXX")
trap 'rm -rf "$work"' EXIT
app="$work/$name.app"
plist="$app/Contents/Info.plist"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install -m 755 "$CARGO_TARGET_DIR/release/seyir" "$app/Contents/MacOS/Seyir"
install -m 644 packaging/macos/Info.plist "$plist"
install -m 644 packaging/macos/Seyir.icns "$store/PrivacyInfo.xcprivacy" "$app/Contents/Resources/"
mkdir -p "$app/Contents/Resources/Support" dist/mac-app-store/pages
install -m 644 assets/seyir.png "$store/index.html" "$app/Contents/Resources/Support/"
install -m 644 assets/seyir.png "$store/index.html" dist/mac-app-store/pages/
plutil -replace CFBundleIdentifier -string "$bundle" "$plist"
plutil -replace CFBundleName -string "$name" "$plist"
plutil -replace CFBundleDisplayName -string "$name" "$plist"
plutil -insert LSApplicationCategoryType -string public.app-category.photography "$plist"
entitlements="$work/Seyir.entitlements"
cp "$store/Seyir.entitlements" "$entitlements"
if [ "${1:-local}" = local ]; then
    plutil -remove CFBundleDocumentTypes "$plist"
else
    security cms -D -i "$SEYIR_STORE_PROFILE" -o "$work/profile.plist"
    team=$(plutil -extract TeamIdentifier.0 raw "$work/profile.plist")
    appid=$(/usr/libexec/PlistBuddy -c 'Print :Entitlements:com.apple.application-identifier' "$work/profile.plist")
    [ "${appid#*.}" = "$bundle" ] || { echo "Store profile and bundle ID do not match" >&2; exit 1; }
    /usr/libexec/PlistBuddy -c "Add :com.apple.application-identifier string $appid" "$entitlements"
    /usr/libexec/PlistBuddy -c "Add :com.apple.developer.team-identifier string $team" "$entitlements"
    install -m 644 "$SEYIR_STORE_PROFILE" "$app/Contents/embedded.provisionprofile"
fi
plutil -lint "$plist" "$entitlements" "$app/Contents/Resources/PrivacyInfo.xcprivacy"
codesign --force --options runtime --timestamp=none --entitlements "$entitlements" --sign "$signing" "$app"
codesign --verify --strict --deep --verbose=2 "$app"
codesign -d --xml --entitlements - "$app" > "$work/signed.plist"
for key in app-sandbox files.user-selected.read-write files.bookmarks.app-scope print; do
    [ "$(/usr/libexec/PlistBuddy -c "Print :com.apple.security.$key" "$work/signed.plist")" = true ] || exit 1
done
if LC_ALL=C grep -aqF 'api.github.com/repos/gokcol/Seyir' "$app/Contents/MacOS/Seyir"; then
    echo "Unexpected GitHub updater in Mac App Store build" >&2
    exit 1
fi
if [ "${1:-local}" = distribution ]; then
    version=$(plutil -extract CFBundleShortVersionString raw "$plist")
    pkg="$dest/Seyir-$version.pkg"
    productbuild --component "$app" /Applications --sign "$SEYIR_STORE_INSTALLER_IDENTITY" "$pkg"
    pkgutil --check-signature "$pkg"
    printf '%s\n' "$pkg"
else
    # Replace only a previous generated preview in this dedicated output directory.
    if [ -d "$dest/$name.app" ]; then
        old_id=$(plutil -extract CFBundleIdentifier raw "$dest/$name.app/Contents/Info.plist")
        [ "$old_id" = "$bundle" ] || { echo "Unrelated app in preview directory" >&2; exit 1; }
        mv "$dest/$name.app" "$work/previous.bundle"
    fi
    if ! mv "$app" "$dest/$name.app"; then
        if [ -d "$work/previous.bundle" ]; then mv "$work/previous.bundle" "$dest/$name.app"; fi
        exit 1
    fi
    printf '%s\n' "$dest/$name.app"
fi
