#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--smoke-test") {
        if let Err(e) = freefall_desktop::smoke() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    freefall_desktop::builder()
        .run(tauri::generate_context!())
        .expect("Freefall desktop");
}
