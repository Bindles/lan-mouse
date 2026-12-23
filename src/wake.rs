//! Start the mouse service again when the paired PC comes back.
//!
//! On Linux, `lan-mouse-wake.timer` runs `lan-mouse wake` every 30 s. It does
//! nothing while the mouse service runs. After idle shutdown stops the
//! service, it pings the configured peer PCs and starts `lan-mouse.service`
//! as soon as one answers.

use std::process::{Command, Stdio};

use crate::config::{Config, ConfigClient};

/// Probe targets for configured clients: their fixed IPs, or the hostname
/// when no IP is configured. Duplicate targets are removed.
fn peer_targets(clients: &[ConfigClient]) -> Vec<String> {
    let mut targets: Vec<String> = Vec::new();
    for client in clients {
        if client.ips.is_empty() {
            if let Some(host) = client
                .hostname
                .as_deref()
                .map(str::trim)
                .filter(|host| !host.is_empty())
            {
                if !targets.iter().any(|t| t.eq_ignore_ascii_case(host)) {
                    targets.push(host.to_string());
                }
            }
        } else {
            let mut ips: Vec<String> = client.ips.iter().map(ToString::to_string).collect();
            ips.sort();
            for ip in ips {
                if !targets.contains(&ip) {
                    targets.push(ip);
                }
            }
        }
    }
    targets
}

fn ping_ok(target: &str) -> bool {
    Command::new("ping")
        .args(["-n", "-c", "1", "-W", "1", target])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// Do nothing while the mouse service runs; otherwise start it when a
/// configured peer PC answers ping.
pub fn run(config: &Config) -> Result<(), String> {
    if lan_mouse_ipc::is_service_running() {
        return Ok(());
    }
    for target in peer_targets(&config.clients()) {
        if !ping_ok(&target) {
            continue;
        }
        log::info!("peer {target} answers ping; starting Lan Mouse");
        let status = Command::new("systemctl")
            .args(["--user", "start", "lan-mouse.service"])
            .status()
            .map_err(|e| format!("systemctl: {e}"))?;
        if !status.success() {
            return Err("could not start Lan Mouse service".into());
        }
        return Ok(());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lan_mouse_ipc::Position;

    fn client(ips: &[&str], hostname: Option<&str>) -> ConfigClient {
        ConfigClient {
            ips: ips.iter().map(|ip| ip.parse().unwrap()).collect(),
            hostname: hostname.map(str::to_string),
            port: 4242,
            pos: Position::Left,
            active: false,
            enter_hook: None,
            leave_hook: None,
        }
    }

    #[test]
    fn peer_targets_prefer_ips_and_fall_back_to_hostname() {
        let clients = vec![
            client(&["10.0.0.184", "10.0.0.2"], Some("ignored.example")),
            client(&[], Some("asus-pc")),
            client(&[], Some(" ")),
            client(&[], None),
            client(&["10.0.0.184"], None),
            client(&[], Some("ASUS-PC")),
        ];
        assert_eq!(
            peer_targets(&clients),
            vec!["10.0.0.184", "10.0.0.2", "asus-pc"]
        );
        assert!(peer_targets(&[]).is_empty());
    }
}
