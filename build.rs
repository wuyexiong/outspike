fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    #[cfg(windows)]
    embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    // WIN-BC-02: gpui_platform_windows::load_icon() loads integer resource ID 1 (PCWSTR(1)).
    // WIN-BC-01: Do NOT call set_manifest(); gpui 0.3.0 already embeds 1 RT_MANIFEST.
    res.set_icon_with_id("assets/icon.ico", "1");
    res.set("ProductName", "Outspike");
    res.set(
        "FileDescription",
        "Native GPU-accelerated YouTube outlier scout and teardown studio",
    );
    res.set("LegalCopyright", "Copyright (c) 2026 Outspike Contributors");
    if let Err(err) = res.compile() {
        panic!("failed to compile Windows icon/version resources: {err}");
    }
}
