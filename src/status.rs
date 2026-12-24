//! Read-only map of this PC: where Lan Mouse is installed, which services
//! run, and how the other PCs are mapped on screen edges.
//!
//! `lan-mouse status` prints a short page for humans.
//! `lan-mouse status --json` prints schema 2 for other apps.
//! It never writes files, needs no running daemon, and returns under 1 s.

use std::{fs, net::UdpSocket, time::Duration};

use futures::StreamExt;
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::config::StatusArgs;
use crate::handoff::{self, HandoffConfig, HandoffTarget};
use lan_mouse_ipc::{ClientConfig, ClientState, FrontendEvent, FrontendRequest, MAX_PEERS};

pub const SCHEMA: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StatusReport {
    pub schema: u32,
    pub version: String,
    pub host: String,
    pub os: String,
    /// public certificate fingerprint of this PC (safe to share)
    #[serde(default)]
    pub self_fingerprint: String,
    pub install: InstallInfo,
    pub services: Services,
    pub peer: Option<Peer>,
    pub peers: Vec<Peer>,
    pub input: LinkInfo,
    /// game mode is on: the mouse and keyboard stay on this PC
    #[serde(default)]
    pub game_mode: bool,
    /// keyboard and mouse sharing is on (off by default; only the switch enables it)
    #[serde(default)]
    pub input_sharing: bool,
    /// flock command door name and loopback port
    #[serde(default)]
    pub door: DoorInfo,
    /// session extras switch (tap F1 for Options or `lan-mouse extras`)
    #[serde(default)]
    pub extras: bool,
    pub data_link: DataLink,
    pub transfer: TransferInfo,
    pub handoff: HandoffInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct DoorInfo {
    pub name: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InstallInfo {
    pub exe: Option<String>,
    pub config: Option<String>,
    pub cert: Option<String>,
    pub handoff_config: Option<String>,
    pub download_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Services {
    pub mouse_active: bool,
    pub handoff_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Peer {
    pub name: Option<String>,
    pub ip: Option<String>,
    /// screen edge of this PC where the peer sits: left, right, top or bottom
    pub edge: String,
    pub active: bool,
    pub connected: bool,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LinkInfo {
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DataLink {
    pub connected: bool,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TransferInfo {
    pub enabled: bool,
    pub clipboard: bool,
    pub files: bool,
    pub auto_limit_mb: u64,
    pub download_dir: Option<String>,
    /// live transfer tracking is not reported yet (idle until LM-02 events)
    pub state: String,
    pub direction: Option<String>,
    pub items: u64,
    pub bytes: u64,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HandoffInfo {
    /// a viewer or sender process is running now
    pub active: bool,
    pub title: Option<String>,
    pub peer: Option<String>,
    pub edge: String,
    pub allow: Vec<String>,
    pub offer_port: u16,
    /// one target per edge for up to 2 peers (PC3-02)
    #[serde(default)]
    pub targets: Vec<HandoffTarget>,
}

pub async fn run(config: &Config, args: StatusArgs) -> Result<(), String> {
    let report = collect(config).await;
    if args.json {
        let json = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        println!("{json}");
    } else {
        print_human(&report);
    }
    Ok(())
}

async fn collect(config: &Config) -> StatusReport {
    let exe = crate::current_exe().ok().map(|p| p.display().to_string());
    let config_path = config.config_path().to_path_buf();
    let handoff_path = handoff::config_path(config);
    let handoff_cfg = read_handoff(&handoff_path);

    let mouse_active = lan_mouse_ipc::is_service_running();
    let handoff_active = UdpSocket::bind(("0.0.0.0", handoff_cfg.offer_port)).is_err();

    let (enumerated, game_mode) = if mouse_active {
        (enumerate().await, query_game_mode().await.unwrap_or(false))
    } else {
        (None, false)
    };
    let mut peers = match enumerated {
        Some(list) => peers_from_daemon(list),
        None => peers_from_config(config),
    };
    peers.sort_by(|a, b| a.edge.cmp(&b.edge));
    peers.truncate(MAX_PEERS);

    let input_connected = peers.iter().any(|p| p.connected);
    let peer = peers
        .iter()
        .find(|p| p.connected)
        .or_else(|| peers.iter().find(|p| p.active))
        .or_else(|| peers.first())
        .cloned();

    let download_dir = config
        .download_dir()
        .unwrap_or_else(crate::share::default_download_dir);
    let handoff_targets = handoff::resolve_targets(config, &handoff_cfg, None).unwrap_or_default();
    let handoff_peer = handoff::resolve_peer(config, &handoff_cfg, None)
        .ok()
        .or_else(|| handoff_targets.first().map(|t| t.peer.clone()));
    let handoff_edge = handoff_targets
        .first()
        .map(|t| t.edge.clone())
        .unwrap_or_else(|| handoff::resolve_edge(config, &handoff_cfg));
    let extras_on = crate::extras::is_on();
    let clipboard = config.clipboard_enabled();
    let files = crate::extras::allowed(config.file_transfer_enabled());
    let door = config.door_settings();

    StatusReport {
        schema: SCHEMA,
        version: env!("CARGO_PKG_VERSION").to_string(),
        host: handoff::local_name(),
        os: std::env::consts::OS.to_string(),
        self_fingerprint: crate::discover::cert_fingerprint(config.config_path()),
        install: InstallInfo {
            exe,
            config: Some(config_path.display().to_string()),
            cert: Some(config.cert_path().display().to_string()),
            handoff_config: Some(handoff_path.display().to_string()),
            download_dir: Some(download_dir.display().to_string()),
        },
        services: Services {
            mouse_active,
            handoff_active,
        },
        peer,
        peers,
        input: LinkInfo {
            connected: input_connected,
        },
        game_mode,
        input_sharing: config.input_sharing_enabled(),
        door: DoorInfo {
            name: door.name,
            port: door.port,
        },
        extras: extras_on,
        data_link: DataLink {
            connected: input_connected,
            port: config.port(),
        },
        transfer: TransferInfo {
            enabled: clipboard || files,
            clipboard,
            files,
            auto_limit_mb: config.file_auto_limit() >> 20,
            download_dir: Some(download_dir.display().to_string()),
            state: "idle".into(),
            direction: None,
            items: 0,
            bytes: 0,
            path: None,
        },
        handoff: HandoffInfo {
            active: handoff_session_running(),
            title: None,
            peer: handoff_peer,
            edge: handoff_edge,
            allow: handoff_cfg.allow.clone(),
            offer_port: handoff_cfg.offer_port,
            targets: handoff_targets,
        },
    }
}

fn read_handoff(path: &std::path::Path) -> HandoffConfig {
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(cfg) = toml::from_str::<HandoffConfig>(&text) {
            return cfg;
        }
    }
    HandoffConfig::default()
}

fn peers_from_config(config: &Config) -> Vec<Peer> {
    config
        .clients()
        .into_iter()
        .map(|c| {
            let mut ips: Vec<String> = c.ips.iter().map(|i| i.to_string()).collect();
            ips.sort();
            Peer {
                name: c.hostname,
                ip: ips.first().cloned(),
                edge: c.pos.to_string(),
                active: c.active,
                connected: false,
                port: c.port,
            }
        })
        .collect()
}

fn peers_from_daemon(list: Vec<(u64, ClientConfig, ClientState)>) -> Vec<Peer> {
    list.into_iter()
        .map(|(_handle, c, s)| {
            let mut ips: Vec<String> = c
                .fix_ips
                .iter()
                .chain(s.ips.iter())
                .map(|i| i.to_string())
                .collect();
            ips.sort();
            ips.dedup();
            Peer {
                name: c.hostname,
                ip: ips.first().cloned(),
                edge: c.pos.to_string(),
                active: s.active,
                connected: s.alive || s.active_addr.is_some(),
                port: c.port,
            }
        })
        .collect()
}

/// Ask the running mouse daemon for the live client list. Short timeouts keep
/// the command fast even when the daemon is busy.
async fn enumerate() -> Option<Vec<(u64, ClientConfig, ClientState)>> {
    let (mut rx, mut tx) = tokio::time::timeout(
        Duration::from_millis(600),
        lan_mouse_ipc::connect_async(Some(Duration::from_millis(300))),
    )
    .await
    .ok()?
    .ok()?;
    tx.request(FrontendRequest::Enumerate()).await.ok()?;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(500);
    loop {
        let ev = tokio::time::timeout_at(deadline, rx.next())
            .await
            .ok()??
            .ok()?;
        if let FrontendEvent::Enumerate(list) = ev {
            return Some(list);
        }
    }
}

/// Ask the running mouse daemon whether game mode is on.
async fn query_game_mode() -> Option<bool> {
    let (mut rx, mut tx) = tokio::time::timeout(
        Duration::from_millis(600),
        lan_mouse_ipc::connect_async(Some(Duration::from_millis(300))),
    )
    .await
    .ok()?
    .ok()?;
    tx.request(FrontendRequest::SetGameMode(None)).await.ok()?;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(500);
    let mut last = None;
    let mut quiet_until = None;
    loop {
        let until = quiet_until.unwrap_or(deadline);
        tokio::select! {
            _ = tokio::time::sleep_until(until) => break,
            event = rx.next() => match event {
                Some(Ok(FrontendEvent::GameMode(on))) => {
                    last = Some(on);
                    quiet_until = Some(tokio::time::Instant::now() + Duration::from_millis(50));
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => break,
            },
        }
    }
    last
}

fn handoff_session_running() -> bool {
    #[cfg(target_os = "linux")]
    {
        if let Ok(dir) = fs::read_dir("/proc") {
            for entry in dir.flatten() {
                let Ok(bytes) = fs::read(entry.path().join("cmdline")) else {
                    continue;
                };
                if bytes.is_empty() {
                    continue;
                }
                let text = String::from_utf8_lossy(&bytes).replace('\0', " ");
                if text.contains("lan-mouse")
                    && (text.contains("handoff view") || text.contains("handoff send"))
                {
                    return true;
                }
            }
        }
        false
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn peer_label(p: &Peer) -> String {
    let name = p.name.as_deref().unwrap_or("unknown");
    let ips: Vec<String> = p.ip.iter().cloned().collect();
    let name = crate::switch::display_name(name, &ips);
    match p.ip.as_deref() {
        Some(ip) => format!("{name} ({ip})"),
        None => name,
    }
}

fn connection_summary(r: &StatusReport) -> String {
    let connected = r
        .peers
        .iter()
        .find(|p| p.connected)
        .or_else(|| r.peer.as_ref().filter(|p| p.connected));
    if let Some(p) = connected {
        return format!(
            "Connection: CONNECTED - {} on {} edge",
            peer_label(p),
            p.edge
        );
    }
    if r.input.connected || r.data_link.connected {
        return "Connection: CONNECTED".into();
    }
    if !r.services.mouse_active {
        return "Connection: NOT CONNECTED - mouse sharing is stopped. Run: lan-mouse start".into();
    }
    if let Some(p) = r.peers.first().or(r.peer.as_ref()) {
        return format!(
            "Connection: NOT CONNECTED - waiting for {} on {} edge",
            peer_label(p),
            p.edge
        );
    }
    "Connection: NOT CONNECTED - no other PC configured".into()
}

fn print_human(r: &StatusReport) {
    println!("Lan Mouse {} on {} ({})", r.version, r.host, r.os);
    println!("{}", connection_summary(r));
    println!(
        "Mouse sharing: {}",
        if r.services.mouse_active {
            "running"
        } else {
            "stopped - run: lan-mouse start"
        }
    );
    println!(
        "Input sharing: {}",
        if r.input_sharing {
            "ON - keyboard and mouse can move between PCs"
        } else {
            "OFF - keyboard and mouse stay on this PC (turn on: lan-mouse input on)"
        }
    );
    println!(
        "Flock door: {} on 127.0.0.1:{} (commands: ping, name, load)",
        r.door.name, r.door.port
    );
    println!(
        "Window handoff: {}",
        if r.extras {
            "ON - run: lan-mouse start to return to basics"
        } else {
            "OFF"
        }
    );
    println!(
        "Extras: {}",
        if r.extras {
            "on - run: lan-mouse start to return to basics"
        } else {
            "off - Transfer mode and window handoff are off; clipboard stays on"
        }
    );
    if r.services.handoff_active || r.handoff.active {
        println!("Handoff: running - run: lan-mouse start to stop window handoff");
    }
    println!("PC map (port {})", r.data_link.port);
    if r.peers.is_empty() {
        println!("  no other PC configured");
    }
    for p in &r.peers {
        let mut flags = Vec::new();
        if p.active {
            flags.push("active");
        }
        if p.connected {
            flags.push("connected");
        }
        println!(
            "  [{}] {} {} (port {})",
            p.edge,
            peer_label(p),
            if flags.is_empty() {
                "idle".to_string()
            } else {
                flags.join(" ")
            },
            p.port
        );
    }
    println!(
        "Clipboard: {}   Files: {}   Game mode: {}",
        if r.transfer.clipboard { "on" } else { "off" },
        if r.transfer.files { "on" } else { "off" },
        if r.game_mode { "on" } else { "off" }
    );
    if let Some(exe) = &r.install.exe {
        println!("Exe: {exe}");
    }
    if let Some(cfg) = &r.install.config {
        println!("Config: {cfg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_two_shape_is_stable() {
        let report = StatusReport {
            schema: SCHEMA,
            version: "0.11.0".into(),
            host: "pc".into(),
            os: "linux".into(),
            self_fingerprint: "aa:bb".into(),
            install: InstallInfo {
                exe: Some("/usr/bin/lan-mouse".into()),
                config: Some("/home/u/.config/lan-mouse/config.toml".into()),
                cert: Some("/home/u/.config/lan-mouse/lan-mouse.pem".into()),
                handoff_config: Some("/home/u/.config/lan-mouse/handoff.toml".into()),
                download_dir: Some("/home/u/Downloads/Lan Mouse".into()),
            },
            services: Services {
                mouse_active: true,
                handoff_active: true,
            },
            peer: Some(Peer {
                name: Some("other".into()),
                ip: Some("10.0.0.2".into()),
                edge: "left".into(),
                active: true,
                connected: true,
                port: 4242,
            }),
            peers: vec![],
            input: LinkInfo { connected: true },
            game_mode: true,
            input_sharing: false,
            door: DoorInfo {
                name: "asus".into(),
                port: 4250,
            },
            extras: false,
            data_link: DataLink {
                connected: true,
                port: 4242,
            },
            transfer: TransferInfo {
                enabled: true,
                clipboard: true,
                files: true,
                auto_limit_mb: 2048,
                download_dir: Some("/home/u/Downloads/Lan Mouse".into()),
                state: "idle".into(),
                direction: None,
                items: 0,
                bytes: 0,
                path: None,
            },
            handoff: HandoffInfo {
                active: false,
                title: None,
                peer: Some("10.0.0.2".into()),
                edge: "left".into(),
                allow: vec!["*freebuff*".into()],
                offer_port: 4243,
                targets: vec![HandoffTarget {
                    peer: "10.0.0.2".into(),
                    name: "other".into(),
                    edge: "left".into(),
                }],
            },
        };
        let v: serde_json::Value = serde_json::to_value(&report).unwrap();
        assert_eq!(v["schema"], 2);
        assert_eq!(v["version"], "0.11.0");
        assert_eq!(v["self_fingerprint"], "aa:bb");
        assert_eq!(v["services"]["mouse_active"], true);
        assert_eq!(v["services"]["handoff_active"], true);
        assert_eq!(v["install"]["exe"], "/usr/bin/lan-mouse");
        assert_eq!(v["peer"]["name"], "other");
        assert_eq!(v["peer"]["ip"], "10.0.0.2");
        assert_eq!(v["peer"]["edge"], "left");
        assert_eq!(v["input"]["connected"], true);
        assert_eq!(v["game_mode"], true);
        assert_eq!(v["input_sharing"], false);
        assert_eq!(v["door"]["name"], "asus");
        assert_eq!(v["door"]["port"], 4250);
        assert_eq!(v["extras"], false);
        assert_eq!(v["data_link"]["connected"], true);
        assert_eq!(v["transfer"]["state"], "idle");
        assert_eq!(v["handoff"]["allow"][0], "*freebuff*");
        assert_eq!(v["handoff"]["offer_port"], 4243);
        assert_eq!(v["handoff"]["targets"][0]["edge"], "left");
        assert_eq!(v["handoff"]["targets"][0]["peer"], "10.0.0.2");
        // round trip for other apps that parse it back
        let back: StatusReport = serde_json::from_value(v).unwrap();
        assert_eq!(back.schema, 2);
        assert!(back.game_mode);
        assert_eq!(back.handoff.targets.len(), 1);
    }
    #[test]
    fn connection_summary_is_clear() {
        let mut report = StatusReport::default();
        report.services.mouse_active = true;
        report.peers = vec![Peer {
            name: Some("ASUS-TUF-Z790".into()),
            ip: Some("10.0.0.184".into()),
            edge: "left".into(),
            active: true,
            connected: true,
            port: 4242,
        }];
        report.input.connected = true;
        assert_eq!(
            connection_summary(&report),
            "Connection: CONNECTED - pon (10.0.0.184) on left edge"
        );
        report.peers[0].connected = false;
        report.input.connected = false;
        assert!(
            connection_summary(&report).starts_with("Connection: NOT CONNECTED - waiting for pon")
        );
        report.services.mouse_active = false;
        assert!(connection_summary(&report).contains("lan-mouse start"));
    }
}
