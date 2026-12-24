pub mod bus;
mod capture;
pub mod capture_test;
pub mod center;
pub mod client;
pub mod config;
mod connect;
mod crypto;
pub mod desk;
pub mod discover;
mod dns;
pub mod door;
mod emulation;
pub mod emulation_test;
pub mod extras;
pub mod game;
pub mod handoff;
pub mod helper;
pub mod hotkey;
pub mod input;
pub mod install;
pub mod keys;
pub mod layer;
mod listen;
pub mod options;
pub mod phone;
pub mod service;
mod share;
pub mod start;
pub mod status;
pub mod switch;
#[cfg(target_os = "linux")]
pub mod wake;
#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
pub mod windows_service;

/// Path for small runtime state files shared between the services.
/// They live in `$XDG_RUNTIME_DIR` and disappear on logout.
pub fn runtime_state_path(name: &str) -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(name)
}

/// Path to this executable. On Linux, a service that is still running after
/// the file on disk was replaced sees `/proc/self/exe` ending in
/// " (deleted)". Spawning that path fails with ENOENT, so fall back to the
/// real path at the same location when it exists again.
pub fn current_exe() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    if exe.exists() {
        return Ok(exe);
    }
    if let Some(text) = exe.to_str() {
        if let Some(stripped) = text.strip_suffix(" (deleted)") {
            let real = std::path::PathBuf::from(stripped);
            if real.exists() {
                return Ok(real);
            }
        }
    }
    Ok(exe)
}
