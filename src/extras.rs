//! Session "extras" switch, also called Transfer mode.
//!
//! Clipboard sync, file drag/drop, drag process/window handoff, desk messages
//! and the phone page are all off by default. They turn on only for the current
//! session in the Options panel (tap F1) or with `lan-mouse extras on`. Old
//! `config.toml` values cannot turn them on. The flag lives in
//! `$XDG_RUNTIME_DIR` and disappears on logout or reboot.

use std::fs;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};

use clap::{Args as ClapArgs, ValueEnum};

const EXTRAS_FILE: &str = "lan-mouse-extras";
/// Written as "1" while F1 is held and "0" after release. The handoff watcher
/// reads it so a window is sent only when F1 is held on purpose.
pub const F1_HELD_FILE: &str = "lan-mouse-f1";
/// Nonce for the current F1 press.
pub const F1_DOWN_FILE: &str = "lan-mouse-f1-down";
/// Nonce after this press was consumed by a hold (or by an F1+drag gesture).
pub const F1_FIRED_FILE: &str = "lan-mouse-f1-fired";

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum ExtrasAction {
    On,
    Off,
    Toggle,
    Status,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct ExtrasArgs {
    /// on, off, toggle or status (default: toggle)
    #[arg(value_enum, default_value = "toggle")]
    pub action: ExtrasAction,
    /// print machine-readable JSON for scripts and other apps
    #[arg(long)]
    pub json: bool,
}

fn flag_path(name: &str) -> PathBuf {
    crate::runtime_state_path(name)
}

fn read_flag(name: &str) -> bool {
    fs::read_to_string(flag_path(name))
        .map(|s| s.trim() == "1")
        .unwrap_or(false)
}

fn write_flag(name: &str, on: bool) {
    let _ = fs::write(flag_path(name), if on { "1" } else { "0" });
}

/// True when the user turned extras on for this session.
pub fn is_on() -> bool {
    read_flag(EXTRAS_FILE)
}

/// Remove stale handoff input-block markers (left button, drop tab).
pub fn clear_input_markers() {
    let _ = fs::remove_file(flag_path("lan-mouse-drop"));
    let _ = fs::remove_file(flag_path("lan-mouse-left"));
}

/// Clear Transfer mode and stale handoff markers (left button, drop tab).
pub fn clear() {
    write_flag(EXTRAS_FILE, false);
    clear_input_markers();
}

fn set_flag(on: bool) {
    write_flag(EXTRAS_FILE, on);
}

/// True when a feature is allowed for these two switches. Kept pure for tests.
/// An old config value never turns an optional feature on.
pub fn allowed_with(_configured: bool, session_on: bool) -> bool {
    session_on
}

/// True when a feature is allowed: only while Transfer mode is on for this session.
pub fn allowed(configured: bool) -> bool {
    allowed_with(configured, is_on())
}

/// True when window handoff / file drag may run.
pub fn handoff_allowed(_config: &crate::config::Config) -> bool {
    is_on()
}

pub fn extras_message(on: bool) -> &'static str {
    if on {
        "Transfer mode on. Clipboard, file drag, window handoff, desk messages and the phone page are allowed for this session."
    } else {
        "Transfer mode off. Only mouse and keyboard sharing work."
    }
}

pub fn extras_json(on: bool) -> String {
    serde_json::json!({
        "extras": on,
        "message": extras_message(on),
    })
    .to_string()
}

/// Set the session flag, clear stale handoff input markers, and start or stop
/// the handoff service/daemon and the mouse daemon's sharing tasks to match.
pub fn apply(on: bool) {
    clear_input_markers();
    set_flag(on);
    sync_handoff_service(on);
    reload_mouse_service();
}

/// Restart the mouse daemon so clipboard/file/message sharing and the phone page
/// start or stop with the Transfer mode flag.
fn reload_mouse_service() {
    if !lan_mouse_ipc::is_service_running() {
        return;
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("systemctl")
            .args(["--user", "restart", "lan-mouse.service"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        if let Ok(path) = crate::config::default_config_path() {
            if let Err(e) = crate::handoff::windows::restart_mouse_daemon(&path) {
                log::warn!("could not restart mouse daemon: {e}");
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn handoff_unit_installed() -> bool {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    base.is_some_and(|dir| dir.join("systemd/user/lan-mouse-handoff.service").is_file())
}

fn sync_handoff_service(on: bool) {
    #[cfg(target_os = "linux")]
    {
        if !handoff_unit_installed() {
            return;
        }
        if on {
            // Do not start the handoff watcher when the mouse daemon is off.
            if !lan_mouse_ipc::is_service_running() {
                return;
            }
            let _ = Command::new("systemctl")
                .args(["--user", "start", "lan-mouse-handoff.service"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        } else {
            let _ = Command::new("systemctl")
                .args(["--user", "stop", "lan-mouse-handoff.service"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    #[cfg(windows)]
    {
        let Ok(path) = crate::config::default_config_path() else {
            return;
        };
        if on {
            // Do not start the handoff watcher when the mouse daemon is off.
            if !lan_mouse_ipc::is_service_running() {
                return;
            }
            if let Err(e) = crate::handoff::windows::sync_handoff_daemon(&path, true) {
                log::warn!("could not start handoff daemon: {e}");
            }
        } else if let Err(e) = crate::handoff::windows::sync_handoff_daemon(&path, false) {
            log::warn!("could not stop handoff daemon: {e}");
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = on;
    }
}

/// Desktop notification; a failed notification never breaks the hotkey.
pub fn notify(title: &str, body: &str) {
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("notify-send")
            .args(["-a", "Lan Mouse", title, body])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(target_os = "linux"))]
    {
        log::info!("{title}: {body}");
    }
}

pub fn run(args: ExtrasArgs) -> Result<(), String> {
    let on = match args.action {
        ExtrasAction::On => {
            apply(true);
            true
        }
        ExtrasAction::Off => {
            apply(false);
            false
        }
        ExtrasAction::Toggle => {
            let on = !is_on();
            apply(on);
            on
        }
        ExtrasAction::Status => is_on(),
    };
    if args.json {
        println!("{}", extras_json(on));
    } else {
        println!("{}", extras_message(on));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_and_json_follow_state() {
        assert!(extras_message(true).contains("Transfer mode on"));
        assert!(extras_message(false).contains("Only mouse and keyboard"));
        let on: serde_json::Value = serde_json::from_str(&extras_json(true)).unwrap();
        assert_eq!(on["extras"], true);
        assert_eq!(on["message"], extras_message(true));
        let off: serde_json::Value = serde_json::from_str(&extras_json(false)).unwrap();
        assert_eq!(off["extras"], false);
    }

    #[test]
    fn features_are_off_until_opted_in() {
        assert!(!allowed_with(false, false));
        assert!(!allowed_with(true, false));
        assert!(allowed_with(false, true));
        assert!(allowed_with(true, true));
    }
}
