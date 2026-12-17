fn main() {
    let windows = tauri_build::WindowsAttributes::new()
        .app_manifest(include_str!("windows.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to generate Tauri resources");

    // New MinGW-w64 runtimes supply a second RT_MANIFEST (ID 1) via GCC's
    // endfile specs. Keep the combined application manifest, not that fallback.
    if std::env::var("TARGET").unwrap().ends_with("-windows-gnu") {
        let root = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rerun-if-changed=mingw-resources.ld");
        println!("cargo:rustc-link-arg-bin=flowstrap=-T{root}/mingw-resources.ld");
    }
}
