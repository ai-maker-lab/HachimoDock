/*
 * [Input] Desktop launch, Claude status line, PetUI command, or debug-only macOS Accessibility probe.
 * [Output] Tauri runtime, PetUI artifact, or Accessibility probe result.
 * [Pos] Native executable entry point for pc/src-tauri.
 * [Sync] If this file changes, update `pc/.folder.md`.
 */

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if pet_manager_tauri_lib::handle_claude_status_line() {
        return;
    }
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--petui")) {
        let args: Vec<_> = args.collect();
        match pet_manager_tauri_lib::run_petui_cli(&args) {
            Ok(output) => println!("{output}"),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return;
    }

    #[cfg(all(target_os = "macos", debug_assertions))]
    {
        let mut args = std::env::args().skip(1);
        let command = args.next();
        if command.as_deref() == Some("--codex-accessibility-dump") {
            match pet_manager_tauri_lib::dump_codex_accessibility_tree() {
                Ok(lines) => {
                    for line in lines {
                        println!("{line}");
                    }
                    return;
                }
                Err(error) => {
                    eprintln!("Codex Accessibility dump failed: {error}");
                    std::process::exit(1);
                }
            }
        }
        if command.as_deref() == Some("--codex-accessibility-probe") {
            let session_id = args.next().unwrap_or_default();
            let title = args.next().unwrap_or_default();
            let cwd = args.next().unwrap_or_default();
            match pet_manager_tauri_lib::run_codex_accessibility_probe(&session_id, &title, &cwd) {
                Ok(()) => {
                    println!("Codex Accessibility probe succeeded");
                    return;
                }
                Err(error) => {
                    eprintln!("Codex Accessibility probe failed: {error}");
                    std::process::exit(1);
                }
            }
        }
        if command.as_deref() == Some("--claude-accessibility-probe") {
            let session_id = args.next().unwrap_or_default();
            let title = args.next().unwrap_or_default();
            let cwd = args.next().unwrap_or_default();
            match pet_manager_tauri_lib::run_claude_accessibility_probe(&session_id, &title, &cwd) {
                Ok(()) => {
                    println!("Claude Accessibility probe succeeded");
                    return;
                }
                Err(error) => {
                    eprintln!("Claude Accessibility probe failed: {error}");
                    std::process::exit(1);
                }
            }
        }
    }
    pet_manager_tauri_lib::run()
}
