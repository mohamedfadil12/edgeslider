// No console window in release builds; debug builds keep one for logging.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() {
    if let Err(e) = win::run() {
        eprintln!("edge-slider: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("edge-slider runs on Windows only. Build with --target x86_64-pc-windows-gnu.");
}
