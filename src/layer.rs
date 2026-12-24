//! Hidden layer watcher: keeps the Lan Mouse daemon running for the flock.
//!
//! Started at login by a hidden launcher (`wscript` + a `.vbs` file, or a
//! systemd user unit). It checks the local IPC every 5 s and starts the
//! daemon with no window when it is down. It never turns input sharing on:
//! the daemon reads the `input-sharing` switch, which defaults to OFF.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::config::Config;

pub fn watch(config: &Config) -> Result<(), String> {
    let config_path = config.config_path().to_path_buf();
    log::info!("layer watcher started: {:?}", config_path);
    loop {
        if !lan_mouse_ipc::is_service_running() {
            #[cfg(windows)]
            {
                crate::handoff::windows::start_mouse_daemon(&config_path);
            }
            #[cfg(not(windows))]
            {
                let exe = crate::current_exe().map_err(|e| format!("current exe: {e}"))?;
                let _ = Command::new(exe)
                    .arg("--config")
                    .arg(&config_path)
                    .arg("daemon")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            while !lan_mouse_ipc::is_service_running() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(200));
            }
            if lan_mouse_ipc::is_service_running() {
                log::info!("layer daemon is up");
            } else {
                log::warn!("layer daemon did not answer yet; retrying");
            }
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}
