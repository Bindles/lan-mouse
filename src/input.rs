//! Input sharing switch: keyboard and mouse control between PCs.
//!
//! It is OFF by default. The switch file lives next to `config.toml` and is
//! named `input-sharing`. A missing file means OFF. Only the explicit switch
//! (`lan-mouse input on`, or the **Start Lan Mouse** launcher which runs
//! `lan-mouse start`) writes `1`. The daemon then uses the real capture and
//! emulation backends; while OFF it uses the dummy backends, so links and the
//! command door run but no key press or pointer move ever leaves this PC.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::config::{Config, InputAction, InputArgs};

pub const SWITCH_FILE: &str = "input-sharing";

pub fn switch_path(config_path: &Path) -> PathBuf {
    config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(SWITCH_FILE)
}

pub fn is_on_at(config_path: &Path) -> bool {
    fs::read_to_string(switch_path(config_path))
        .map(|text| {
            matches!(
                text.trim().to_ascii_lowercase().as_str(),
                "1" | "on" | "true" | "yes"
            )
        })
        .unwrap_or(false)
}

pub fn write_switch(config: &Config, on: bool) -> Result<(), String> {
    let path = switch_path(config.config_path());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    fs::write(&path, if on { "1\n" } else { "0\n" })
        .map_err(|e| format!("write {}: {e}", path.display()))
}

pub fn message(on: bool) -> &'static str {
    if on {
        "Input sharing: ON. Keyboard and mouse can move between PCs (release keys: lan-mouse keys)."
    } else {
        "Input sharing: OFF. Keyboard and mouse stay on this PC. Run `lan-mouse input on` or click Start Lan Mouse to turn it on."
    }
}

pub fn json(on: bool) -> String {
    serde_json::json!({
        "input_sharing": on,
        "message": message(on),
    })
    .to_string()
}

fn reload_service(config: &Config) -> Result<(), String> {
    if !lan_mouse_ipc::is_service_running() {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        let status = Command::new("systemctl")
            .args(["--user", "restart", "lan-mouse.service"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("systemctl: {e}"))?;
        if !status.success() {
            return Err("could not restart Lan Mouse service".into());
        }
    }
    #[cfg(windows)]
    {
        crate::handoff::windows::restart_mouse_daemon(config.config_path())?;
    }
    #[cfg(not(windows))]
    {
        let _ = config;
    }
    Ok(())
}

pub fn run(config: &Config, args: InputArgs) -> Result<(), String> {
    match args.action {
        InputAction::On => {
            write_switch(config, true)?;
            log::info!("input sharing turned ON by lan-mouse input on");
            reload_service(config)?;
        }
        InputAction::Off => {
            write_switch(config, false)?;
            log::info!("input sharing turned OFF by lan-mouse input off");
            reload_service(config)?;
        }
        InputAction::Status => {}
    }
    let on = is_on_at(config.config_path());
    if args.json {
        println!("{}", json(on));
    } else {
        println!("{}", message(on));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_defaults_off_and_reads_flags() {
        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-input-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("config.toml");
        assert!(!is_on_at(&cfg));
        fs::write(switch_path(&cfg), "1\n").unwrap();
        assert!(is_on_at(&cfg));
        fs::write(switch_path(&cfg), "0\n").unwrap();
        assert!(!is_on_at(&cfg));
        fs::write(switch_path(&cfg), "on\n").unwrap();
        assert!(is_on_at(&cfg));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn messages_name_the_switch() {
        assert!(message(false).contains("OFF"));
        assert!(message(false).contains("input on"));
        assert!(message(true).contains("ON"));
        let parsed: serde_json::Value = serde_json::from_str(&json(false)).unwrap();
        assert_eq!(parsed["input_sharing"], false);
    }
}
