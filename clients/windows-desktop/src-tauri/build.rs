fn main() {
    // Only native builds need Win32 resources. During a cross-check tell
    // generate_context! which platform to expand without running windres.
    #[cfg(windows)]
    tauri_build::build();
    #[cfg(not(windows))]
    println!(
        "cargo:rustc-env=TAURI_ENV_TARGET_TRIPLE={}",
        std::env::var("TARGET").unwrap()
    );
}
