# Seyir for the Mac App Store

The Store edition shares Seyir’s viewer, toolbar and translations. The default build and the direct-download packaging scripts retain GitHub updates. The Store scripts disable the default updater feature, enable `mac-app-store` and use the system App Sandbox. The Store build has no network entitlement.

## Build and test locally

Run these commands from the repository root on a Mac with Xcode and the Rust toolchain.

```sh
scripts/bundle-macos-store.sh
scripts/test-macos-store.sh
```

For a stable local identity across rebuilds, set `SEYIR_LOCAL_SIGN_IDENTITY` to the fingerprint of a valid local development or Developer ID Application signing identity before running both scripts. Otherwise the scripts sign ad hoc. The preview is for local testing only.

The preview is at `dist/mac-app-store/local/Seyir Store Preview.app`. It uses the bundle ID `io.github.gokcol.seyir.store.local`, an isolated container and no Finder document registrations. The scripts leave `/Applications/Seyir.app` alone. The signed test harness has its own bundle ID and exercises the regular viewer tests, denial of access to an external test file, bookmark resolution across two processes, editing, transfers and Trash/Undo on disposable files.

## Check the system picker with a test folder

1. Open a single image from a new folder with at least two images. Confirm the picture opens without a request for broader access.
2. Press an arrow key and cancel the folder picker. The original image should remain visible. Try again and select the containing folder. Check arrow navigation, Quick Grid and the filmstrip.
3. Star the folder. Quit, relaunch and open the folder from Favourites. Quit again and reopen a recent photo. Test a removable drive after disconnecting and reconnecting it.
4. Use copies to test Save As in a new folder, Duplicate, Rename, Copy to a favourite, Move and Trash/Undo. Check that a conflicting name is protected. Check print preview and Copy and Open Bediz, which uses the clipboard in this edition.
5. Open About Seyir and verify Privacy & Support, What’s new and the Mac App Store update source. Confirm there is no manual update check or GitHub link. The privacy page is bundled for offline use. The build stages the same page and logo in `dist/mac-app-store/pages/` for GitHub Pages. Review the English copy and contact address before publishing. Use the published page’s `#privacy` and `#support` anchors in App Store Connect.

## Distribution packaging

Use the registered production identifier, a matching Mac App Store distribution provisioning profile and the Apple Distribution and Mac Installer Distribution signing identities. Set `SEYIR_STORE_BUNDLE_ID`, `SEYIR_STORE_PROFILE`, `SEYIR_STORE_SIGN_IDENTITY` and `SEYIR_STORE_INSTALLER_IDENTITY`, then run `scripts/bundle-macos-store.sh distribution`. This produces a signed installer in `dist/mac-app-store/distribution/` and does not upload it. Production packaging retains the image document types from the base plist. Verify Finder opening and the actual installer through TestFlight before submitting for review.

See Apple’s [file access documentation](https://developer.apple.com/documentation/security/accessing-files-from-the-macos-app-sandbox), [Mac packaging guide](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution) and [App Review Guidelines](https://developer.apple.com/app-store/review/guidelines/).
