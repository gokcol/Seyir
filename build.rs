fn main() {
    println!("cargo:rerun-if-changed=build.rs");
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
