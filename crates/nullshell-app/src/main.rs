#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "platform/windows/mod.rs"]
mod windows_app;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows_app::run()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "NullShell requires Windows 10 x64. For an offline layout sample, run cargo run --example preview."
    );
    std::process::ExitCode::FAILURE
}
