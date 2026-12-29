fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/macos/Info.plist");
    // One build number for the Mac bundle, Windows and the release notes.
    let plist = include_str!("packaging/macos/Info.plist");
    let (_, value) = plist
        .split_once("<key>CFBundleVersion</key>")
        .expect("CFBundleVersion");
    let build: u64 = value
        .trim_start()
        .strip_prefix("<string>")
        .and_then(|s| s.split_once("</string>"))
        .and_then(|(n, _)| n.parse().ok())
        .expect("numeric Seyir build");
    println!("cargo:rustc-env=SEYIR_BUILD={build}");
    println!("cargo:rustc-check-cfg=cfg(mac_app_store)");
    if std::env::var_os("CARGO_FEATURE_MAC_APP_STORE").is_some()
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
    {
        println!("cargo:rustc-cfg=mac_app_store");
    }
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=packaging/windows/seyir.rc");
        println!("cargo:rerun-if-changed=packaging/windows/Seyir.ico");
        embed_resource::compile("packaging/windows/seyir.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Could not embed the Seyir executable icon");
    }
}
