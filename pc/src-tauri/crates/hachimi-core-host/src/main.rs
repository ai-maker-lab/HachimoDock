//! Standalone tray owner. No JS server, WebView or device connection is
//! required to start it. The shared host creates a renderer only on demand.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    if pet_manager_tauri_lib::handle_claude_status_line() {
        return;
    }
    match std::env::args_os().nth(1).as_deref().and_then(|v| v.to_str()) {
        Some("--version") => println!("hachimi-core {}", pet_manager_tauri_lib::client_version()),
        Some("--help") => println!("hachimi-core [--show | --version]\nStart in the tray or open the management window of the running core."),
        Some("--show") => pet_manager_tauri_lib::run_standalone(true),
        None if std::env::args_os().len() == 1 => pet_manager_tauri_lib::run_standalone(false),
        _ => {
            eprintln!("Unsupported core option. See --help.");
            std::process::exit(2);
        }
    }
}
