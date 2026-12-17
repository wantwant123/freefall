fn main() {
    // A non-Windows host can type-check the library without a Windows resource compiler.
    #[cfg(windows)]
    tauri_build::build()
}
