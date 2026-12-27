#!/bin/sh
# Exercise real App Sandbox enforcement in a disposable, separately identified
# test app. No user images, stored Seyir preferences or account access needed.
set -eu
cd "$(dirname "$0")/.."
mkdir -p dist/mac-app-store target
work=$(mktemp -d "$PWD/dist/mac-app-store/tests.XXXXXX")
export SEYIR_TEST_CANARY="$(mktemp "$PWD/target/seyir-denied.XXXXXX")"
trap 'rm -rf "$work"; rm -f "$SEYIR_TEST_CANARY"' EXIT
printf '%s\n' 'outside-sandbox' > "$SEYIR_TEST_CANARY"
cargo test --locked --no-default-features --features mac-app-store --bin seyir --no-run --message-format=json > "$work/build.json"
binary=$(python3 -c 'import json,sys
for line in sys.stdin:
    msg=json.loads(line)
    if msg.get("executable") and msg.get("target",{}).get("name")=="seyir":
        print(msg["executable"])' < "$work/build.json")
app="$work/Seyir Store Tests.app"
exe="$app/Contents/MacOS/Seyir"
mkdir -p "$app/Contents/MacOS"
install -m 755 "$binary" "$exe"
plist="$app/Contents/Info.plist"
cp packaging/macos/Info.plist "$plist"
plutil -remove CFBundleDocumentTypes "$plist"
plutil -remove UTExportedTypeDeclarations "$plist"
plutil -replace CFBundleIdentifier -string io.github.gokcol.seyir.store.tests "$plist"
plutil -replace CFBundleName -string "Seyir Store Tests" "$plist"
codesign --force --options runtime --timestamp=none --entitlements packaging/macos/store/Seyir.entitlements --sign "${SEYIR_LOCAL_SIGN_IDENTITY:--}" "$app"
codesign --verify --strict "$app"
# Exercise the ordinary viewer suite inside the same OS restrictions, too.
"$exe" --quiet
for phase in save reopen; do
    echo "Testing sandbox phase $phase"
    SEYIR_TEST_PHASE=$phase "$exe" --ignored --exact mac_store::tests::signed_container_round_trip --nocapture
    grep -qx 'outside-sandbox' "$SEYIR_TEST_CANARY"
done
# The existing native integration test creates a unique disposable image and
# restores it, including a check that Undo never overwrites an occupied name.
"$exe" --ignored --exact file_ops::tests::native_trash_and_undo_preserve_file_and_refuse_collision --nocapture
"$exe" --ignored --exact viewer::files::group::tests::group_trash_and_undo_restore_a_selection_in_one_step --nocapture
