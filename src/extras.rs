//! Session "extras" switch, also called Transfer mode.
//!
//! Clipboard sync is always on in basic mode and needs no confirmation. File
//! drag/drop, drag process/window handoff, desk messages and the phone page are
//! all off by default. They turn on only for the current session after explicit
//! confirmation in the Options panel (tap F1) or with `lan-mouse extras on
//! --confirm`. A single click, key press, edge touch or plain `extras on`
//! cannot turn them on. Old `config.toml` values are ignored. The flag lives in
//! `$XDG_RUNTIME_DIR` and disappears on logout or reboot.

use std::fs;
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::process::{Command, Stdio};

use clap::{Args as ClapArgs, ValueEnum};

const EXTRAS_FILE: &str = "lan-mouse-extras";
/// Written only by a confirmed turn-on: "<user> via <source> at <time>".
pub const EXTRAS_BY_FILE: &str = "lan-mouse-extras-by";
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
    /// required to turn Transfer mode and window handoff on
    #[arg(long)]
    pub confirm: bool,
    /// who asked for the change (written to the log)
    #[arg(long, default_value = "command line")]
    pub source: String,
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

/// The user name written to the log when Transfer mode is turned on.
pub fn actor() -> String {
    ["USER", "LOGNAME", "USERNAME"]
        .iter()
        .find_map(|key| {
            std::env::var(key)
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_else(|| "unknown user".to_string())
}

/// Who turned Transfer mode and window handoff on for this session.
pub fn turned_on_by() -> Option<String> {
    fs::read_to_string(flag_path(EXTRAS_BY_FILE))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// True only when the user confirmed turning extras on for this session.
pub fn is_on() -> bool {
    read_flag(EXTRAS_FILE) && turned_on_by().is_some()
}

fn clean_label(value: &str) -> String {
    let cleaned: String = value.chars().filter(|c| !c.is_control()).take(64).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        "unknown source".to_string()
    } else {
        cleaned.to_string()
    }
}

fn turn_on_help() -> String {
    "Window handoff and Transfer mode are OFF. Turning them ON needs explicit confirmation: use Options (F1), or run `lan-mouse extras on --confirm`.".into()
}

/// Remove stale handoff input-block markers (left button, drop tab).
pub fn clear_input_markers() {
    let _ = fs::remove_file(flag_path("lan-mouse-drop"));
    let _ = fs::remove_file(flag_path("lan-mouse-left"));
}

/// Clear Transfer mode, its confirmation record and stale handoff markers.
pub fn clear() {
    write_flag(EXTRAS_FILE, false);
    let _ = fs::remove_file(flag_path(EXTRAS_BY_FILE));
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
        "Window handoff: ON. Transfer mode is ON: files, messages and the phone page are allowed for this session. Clipboard sync is always on."
    } else {
        "Window handoff: OFF. Transfer mode is OFF: files, messages, phone page and handoff are off. Mouse, keyboard and clipboard sharing run."
    }
}

pub fn extras_json(on: bool) -> String {
    serde_json::json!({
        "extras": on,
        "message": extras_message(on),
    })
    .to_string()
}

/// Set the session flag, record who confirmed it, clear stale handoff input
/// markers, and start or stop the handoff service/daemon and mouse sharing tasks.
pub fn apply(on: bool, who: &str, source: &str) {
    let who = clean_label(who);
    let source = clean_label(source);
    clear_input_markers();
    set_flag(on);
    if on {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = fs::write(
            flag_path(EXTRAS_BY_FILE),
            format!("{who} via {source} at {secs}"),
        );
        log::info!("Window handoff and Transfer mode turned ON by {who} via {source}");
    } else {
        let _ = fs::remove_file(flag_path(EXTRAS_BY_FILE));
        log::info!("Window handoff and Transfer mode turned OFF by {who} via {source}");
    }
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
    let who = actor();
    let source = clean_label(&args.source);
    let on = match args.action {
        ExtrasAction::On => {
            if !args.confirm {
                return Err(turn_on_help());
            }
            apply(true, &who, &source);
            true
        }
        ExtrasAction::Off => {
            apply(false, &who, &source);
            false
        }
        ExtrasAction::Toggle => {
            if is_on() {
                apply(false, &who, &source);
                false
            } else {
                if !args.confirm {
                    return Err(turn_on_help());
                }
                apply(true, &who, &source);
                true
            }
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
        assert!(extras_message(true).contains("Window handoff: ON"));
        assert!(extras_message(false).contains("Window handoff: OFF"));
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

    #[test]
    fn turn_on_help_names_the_confirmation() {
        let help = turn_on_help();
        assert!(help.contains("--confirm"));
        assert!(help.contains("F1"));
        assert_eq!(clean_label("  Options\n "), "Options");
        assert_eq!(clean_label("   "), "unknown source");
    }
}
