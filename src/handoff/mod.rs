//! Window handoff: move a running window's view to the other PC, type into it
//! there, and send it back with one click. The process stays on its own PC.

use std::{
    collections::HashMap,
    env, fs,
    net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    time::Duration,
};

use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use lan_mouse_ipc::MAX_PEERS;

#[cfg(target_os = "linux")]
pub mod linux;
pub mod proto;
mod tls;
#[cfg(windows)]
pub mod windows;

pub const DEFAULT_OFFER_PORT: u16 = 4243;
/// How long a sender waits for the other PC to open the handoff viewer.
pub(crate) const VIEWER_WAIT: Duration = Duration::from_secs(15);
/// How long a sender keeps a window ready after the viewer drops.
pub(crate) const RECONNECT_WAIT: Duration = Duration::from_secs(15);
/// How often the watchers check whether the other PC is still there.
pub(crate) const IDLE_CHECK: Duration = Duration::from_secs(30);

#[derive(Args, Debug, Clone, Eq, PartialEq)]
pub struct HandoffArgs {
    #[command(subcommand)]
    pub command: HandoffCommand,
}

#[derive(Subcommand, Debug, Clone, Eq, PartialEq)]
pub enum HandoffCommand {
    /// Run the receiver and the key-held edge watcher
    Daemon {
        /// IP or hostname of the other PC
        #[arg(long)]
        peer: Option<String>,
    },
    /// Receive offers from the other PC and open the viewer window
    Serve,
    /// Watch for an authorized window dragged to the peer-facing screen edge with F1 held
    Watch {
        /// IP or hostname of the other PC
        #[arg(long)]
        peer: Option<String>,
    },
    /// Send an authorized window to the other PC now
    Send {
        /// Window class, process name or title substring
        #[arg(long)]
        window: Option<String>,
        /// Hyprland window address (Linux) or HWND (Windows)
        #[arg(long)]
        address: Option<String>,
        /// IP or hostname of the other PC
        #[arg(long)]
        peer: Option<String>,
    },
    /// Viewer process, started by the other PC's offer
    #[command(hide = true)]
    View {
        /// source address:port
        target: String,
    },
    /// List windows and show which ones are authorized
    List,
    /// Show the handoff config file path and contents
    Config,
    /// Start any missing Lan Mouse services and exit
    Ensure,
    /// Windows only: install this exe to C:\Apps\Lan Mouse and restart the daemons
    Update {
        /// Path to the new exe (default: the running exe)
        #[arg(long)]
        from: Option<PathBuf>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HandoffConfig {
    /// Process names / window classes allowed to be handed off. `*` wildcards work.
    pub allow: Vec<String>,
    /// IP of the other PC. If unset, the first Lan Mouse client IP is used.
    pub peer_ip: Option<String>,
    /// UDP port for offers.
    pub offer_port: u16,
    /// Screen edge facing the other PC: left, right, top or bottom.
    /// If unset, the Lan Mouse client position is used.
    pub edge: Option<String>,
    /// JPEG quality, 1-100.
    pub jpeg_quality: u8,
    /// Maximum capture frames per second.
    pub max_fps: u32,
}

impl Default for HandoffConfig {
    fn default() -> Self {
        Self {
            allow: vec![
                "codebuff-freebuff-desktop".into(),
                "org.omarchy.freebuff".into(),
                "freebuff".into(),
                "*freebuff*.exe".into(),
                "freebuff.exe".into(),
                "buffdeck".into(),
                // Terminals on Linux.
                "foot".into(),
                "alacritty".into(),
                "kitty".into(),
                "org.wezfurlong.wezterm".into(),
                "wezterm".into(),
                "com.mitchellh.ghostty".into(),
                "ghostty".into(),
                "org.gnome.terminal".into(),
                "gnome-terminal-server".into(),
                "konsole".into(),
                "xterm".into(),
                // Terminals on Windows.
                "windowsterminal.exe".into(),
                "openconsole.exe".into(),
                "conhost.exe".into(),
                "cmd.exe".into(),
                "powershell.exe".into(),
                "pwsh.exe".into(),
                "wezterm-gui.exe".into(),
                "alacritty.exe".into(),
                "mintty.exe".into(),
            ],
            peer_ip: None,
            offer_port: DEFAULT_OFFER_PORT,
            edge: None,
            jpeg_quality: 82,
            max_fps: 20,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffTarget {
    /// IP or host name of the PC on this edge
    pub peer: String,
    /// display name of the PC
    pub name: String,
    /// screen edge of this PC: left, right, top or bottom
    pub edge: String,
}

#[derive(Clone)]
pub struct Auth {
    pub cert_path: PathBuf,
    pub authorized: HashMap<String, String>,
}

impl Auth {
    pub fn from_config(config: &Config) -> Self {
        Self {
            cert_path: config.cert_path().to_path_buf(),
            authorized: config.authorized_fingerprints(),
        }
    }
}

pub fn config_path(config: &Config) -> PathBuf {
    config
        .config_path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("handoff.toml")
}

pub fn load_config(config: &Config) -> HandoffConfig {
    let path = config_path(config);
    if let Ok(text) = fs::read_to_string(&path) {
        match toml::from_str::<HandoffConfig>(&text) {
            Ok(cfg) => return cfg,
            Err(e) => log::warn!("{}: {e}; using defaults", path.display()),
        }
    }
    let cfg = HandoffConfig::default();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(text) = toml::to_string_pretty(&cfg) {
        let _ = fs::write(&path, text);
    }
    cfg
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            mark = ti;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn is_allowed(allow: &[String], names: &[&str]) -> bool {
    allow.iter().any(|pattern| {
        let pattern = pattern.trim();
        !pattern.is_empty() && names.iter().any(|name| glob_match(pattern, name))
    })
}

fn lan_mouse_value(config: &Config) -> Option<toml::Value> {
    let text = fs::read_to_string(config.config_path()).ok()?;
    toml::from_str::<toml::Value>(&text).ok()
}

pub fn resolve_peer(
    config: &Config,
    cfg: &HandoffConfig,
    cli: Option<&str>,
) -> Result<String, String> {
    if let Some(peer) = cli.map(str::to_owned).or_else(|| cfg.peer_ip.clone()) {
        if !peer.trim().is_empty() {
            return Ok(peer.trim().to_string());
        }
    }
    if let Some(value) = lan_mouse_value(config) {
        if let Some(clients) = value.get("clients").and_then(|c| c.as_array()) {
            for client in clients {
                if let Some(ips) = client.get("ips").and_then(|i| i.as_array()) {
                    for ip in ips {
                        if let Some(s) = ip.as_str() {
                            if let Ok(addr) = s.parse::<IpAddr>() {
                                if !addr.is_loopback() {
                                    return Ok(addr.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Err("no peer IP: set peer_ip in handoff.toml, pass --peer, or add a Lan Mouse client".into())
}

fn valid_edge(value: &str) -> Option<String> {
    let edge = value.trim().to_lowercase();
    matches!(edge.as_str(), "left" | "right" | "top" | "bottom").then_some(edge)
}

pub fn resolve_edge(config: &Config, cfg: &HandoffConfig) -> String {
    if let Some(edge) = cfg.edge.as_ref().and_then(|e| valid_edge(e)) {
        return edge;
    }
    if let Some(value) = lan_mouse_value(config) {
        if let Some(clients) = value.get("clients").and_then(|c| c.as_array()) {
            for client in clients {
                if let Some(p) = client
                    .get("position")
                    .and_then(|p| p.as_str())
                    .and_then(valid_edge)
                {
                    return p;
                }
            }
        }
    }
    if cfg!(windows) {
        "right".into()
    } else {
        "left".into()
    }
}

/// Resolve one handoff target per configured client edge (up to 2 peers).
/// Old `peer_ip` and `edge` fields work as the default when no client covers
/// that edge, so existing single-peer configs keep working.
pub fn resolve_targets(
    config: &Config,
    cfg: &HandoffConfig,
    cli: Option<&str>,
) -> Result<Vec<HandoffTarget>, String> {
    let mut targets: Vec<HandoffTarget> = Vec::new();
    if let Some(peer) = cli.map(str::trim).filter(|p| !p.is_empty()) {
        targets.push(HandoffTarget {
            peer: peer.to_string(),
            name: peer.to_string(),
            edge: resolve_edge(config, cfg),
        });
        return Ok(targets);
    }
    Ok(targets_from_value(lan_mouse_value(config).as_ref(), cfg))
}

/// Pure mapping from the Lan Mouse `clients` array to one handoff target per
/// edge. Kept separate from config file I/O so tests cover the edge mapping.
fn targets_from_value(value: Option<&toml::Value>, cfg: &HandoffConfig) -> Vec<HandoffTarget> {
    let mut targets: Vec<HandoffTarget> = Vec::new();
    if let Some(clients) = value
        .and_then(|v| v.get("clients"))
        .and_then(|c| c.as_array())
    {
        for client in clients {
            let Some(edge) = client
                .get("position")
                .and_then(|p| p.as_str())
                .and_then(valid_edge)
            else {
                continue;
            };
            if targets.iter().any(|t| t.edge == edge) {
                continue;
            }
            let Some(peer) = client
                .get("ips")
                .and_then(|i| i.as_array())
                .and_then(|ips| {
                    ips.iter().filter_map(|ip| ip.as_str()).find_map(|s| {
                        let addr = s.parse::<IpAddr>().ok()?;
                        (!addr.is_loopback()).then_some(s.to_string())
                    })
                })
            else {
                continue;
            };
            let name = client
                .get("hostname")
                .and_then(|h| h.as_str())
                .filter(|h| !h.is_empty())
                .unwrap_or(&peer)
                .to_string();
            targets.push(HandoffTarget { peer, name, edge });
            if targets.len() >= MAX_PEERS {
                break;
            }
        }
    }
    if let Some(peer_ip) = cfg
        .peer_ip
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let edge = cfg.edge.as_deref().and_then(valid_edge).unwrap_or_else(|| {
            if cfg!(windows) {
                "right".into()
            } else {
                "left".into()
            }
        });
        if !targets.iter().any(|t| t.edge == edge) && targets.len() < MAX_PEERS {
            targets.push(HandoffTarget {
                peer: peer_ip.to_string(),
                name: peer_ip.to_string(),
                edge,
            });
        }
    }
    targets
}

pub fn local_name() -> String {
    env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| env::var("COMPUTERNAME").ok())
        .or_else(|| {
            fs::read_to_string("/proc/sys/kernel/hostname")
                .ok()
                .map(|s| s.trim().to_string())
        })
        .unwrap_or_else(|| "unknown".into())
}

pub fn run(args: HandoffArgs, config: &Config) -> Result<(), String> {
    let cfg = load_config(config);
    let auth = Auth::from_config(config);
    match args.command {
        HandoffCommand::List => {
            #[cfg(target_os = "linux")]
            return linux::list_windows(&cfg);
            #[cfg(windows)]
            return windows::list_windows(&cfg);
            #[allow(unreachable_code)]
            Ok(())
        }
        HandoffCommand::Config => {
            println!("config: {}", config_path(config).display());
            println!("{}", toml::to_string_pretty(&cfg).unwrap_or_default());
            println!("peer: {:?}", resolve_peer(config, &cfg, None).ok());
            println!("edge: {}", resolve_edge(config, &cfg));
            for target in resolve_targets(config, &cfg, None).unwrap_or_default() {
                println!(
                    "target: {} ({}) on {}",
                    target.name, target.peer, target.edge
                );
            }
            Ok(())
        }
        HandoffCommand::Ensure => {
            #[cfg(target_os = "linux")]
            return linux::ensure(config);
            #[cfg(windows)]
            return windows::ensure(config, &cfg);
            #[allow(unreachable_code)]
            Ok(())
        }
        HandoffCommand::Update { from } => {
            #[cfg(windows)]
            return windows::update(config, from.as_deref());
            #[cfg(not(windows))]
            {
                let _ = from;
                return Err(
                    "handoff update is for Windows; on Linux use: lan-mouse update-on <pc>".into(),
                );
            }
            #[allow(unreachable_code)]
            Ok(())
        }
        HandoffCommand::Send {
            window,
            address,
            peer,
        } => {
            if window.is_none() && address.is_none() {
                return Err(
                    "choose a window with --window or --address; Lan Mouse never sends the active window by itself"
                        .into(),
                );
            }
            if !crate::extras::handoff_allowed(config) {
                return Err(handoff_off_message());
            }
            let peer = match peer.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
                Some(peer) => peer.to_string(),
                None => resolve_targets(config, &cfg, None)?
                    .into_iter()
                    .next()
                    .map(|t| t.peer)
                    .ok_or_else(|| "no handoff target configured".to_string())?,
            };
            #[cfg(target_os = "linux")]
            return linux::send_window(&cfg, &auth, peer, window, address);
            #[cfg(windows)]
            return windows::send_window(&cfg, &auth, peer, window, address);
            #[allow(unreachable_code)]
            Ok(())
        }
        HandoffCommand::View { target } => {
            #[cfg(target_os = "linux")]
            return linux::run_viewer(&auth, &target);
            #[cfg(windows)]
            return windows::run_viewer(&auth, &target);
            #[allow(unreachable_code)]
            Ok(())
        }
        HandoffCommand::Serve => {
            if !crate::extras::handoff_allowed(config) {
                return Err(handoff_off_message());
            }
            let config_path = config.config_path().to_path_buf();
            #[cfg(target_os = "linux")]
            return linux::serve(&cfg, &config_path);
            #[cfg(windows)]
            return windows::serve(&cfg, &config_path);
            #[allow(unreachable_code)]
            Ok(())
        }
        HandoffCommand::Watch { peer } => {
            if !crate::extras::handoff_allowed(config) {
                return Err(handoff_off_message());
            }
            let targets = resolve_targets(config, &cfg, peer.as_deref())?;
            if targets.is_empty() {
                return Err(resolve_peer(config, &cfg, None)
                    .err()
                    .unwrap_or_else(|| "no handoff target configured".to_string()));
            }
            let config_path = config.config_path().to_path_buf();
            #[cfg(target_os = "linux")]
            return linux::watch(
                &cfg,
                &config_path,
                targets,
                config.handoff_enabled(),
                config.port(),
                config.idle_shutdown_hours(),
            );
            #[cfg(windows)]
            return windows::watch(
                &cfg,
                &config_path,
                targets,
                config.port(),
                config.idle_shutdown_hours(),
            );
            #[allow(unreachable_code)]
            Ok(())
        }
        HandoffCommand::Daemon { peer } => {
            if !crate::extras::handoff_allowed(config) {
                return Err(handoff_off_message());
            }
            let targets = resolve_targets(config, &cfg, peer.as_deref())?;
            if targets.is_empty() {
                return Err(resolve_peer(config, &cfg, None)
                    .err()
                    .unwrap_or_else(|| "no handoff target configured".to_string()));
            }
            let serve_cfg = cfg.clone();
            let serve_config_path = config.config_path().to_path_buf();
            std::thread::Builder::new()
                .name("handoff-serve".into())
                .spawn(move || {
                    loop {
                        #[cfg(target_os = "linux")]
                        let res = linux::serve(&serve_cfg, &serve_config_path);
                        #[cfg(windows)]
                        let res = windows::serve(&serve_cfg, &serve_config_path);
                        #[cfg(any(target_os = "linux", windows))]
                        {
                            if let Err(e) = res {
                                log::error!("handoff serve: {e}");
                                std::thread::sleep(std::time::Duration::from_secs(3));
                            } else {
                                break;
                            }
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            let config_path = config.config_path().to_path_buf();
            #[cfg(target_os = "linux")]
            return linux::watch(
                &cfg,
                &config_path,
                targets,
                config.handoff_enabled(),
                config.port(),
                config.idle_shutdown_hours(),
            );
            #[cfg(windows)]
            return windows::watch(
                &cfg,
                &config_path,
                targets,
                config.port(),
                config.idle_shutdown_hours(),
            );
            #[allow(unreachable_code)]
            Ok(())
        }
    }
}

fn handoff_off_message() -> String {
    "window handoff and file drag are off. Tap F1, turn on Transfer mode in Options, or set handoff = true in config.toml."
        .into()
}

fn target_ips(targets: &[HandoffTarget], port: u16) -> Vec<IpAddr> {
    let mut ips = Vec::new();
    for target in targets {
        if let Ok(ip) = target.peer.parse::<IpAddr>() {
            ips.push(ip);
            continue;
        }
        if let Ok(addrs) = (target.peer.as_str(), port).to_socket_addrs() {
            let all: Vec<IpAddr> = addrs.map(|a| a.ip()).collect();
            if let Some(ip) = all.iter().find(|ip| ip.is_ipv4()).or_else(|| all.first()) {
                ips.push(*ip);
            }
        }
    }
    ips.sort();
    ips.dedup();
    ips
}

/// True when at least one configured peer answers on the handoff offer port
/// or accepts a TCP connection on the mouse port.
pub(crate) fn peer_contact(targets: &[HandoffTarget], offer_port: u16, mouse_port: u16) -> bool {
    let ips = target_ips(targets, mouse_port);
    if ips.is_empty() {
        return false;
    }
    if !crate::discover::probe(offer_port, &ips, Duration::from_millis(400)).is_empty() {
        return true;
    }
    ips.iter().any(|ip| {
        TcpStream::connect_timeout(
            &SocketAddr::new(*ip, mouse_port),
            Duration::from_millis(300),
        )
        .is_ok()
    })
}

/// Check that the other PC is running handoff before touching a window.
pub(crate) fn preflight_peer(cfg: &HandoffConfig, peer: &str) -> Result<(), String> {
    let addrs: Vec<SocketAddr> = (peer, cfg.offer_port)
        .to_socket_addrs()
        .map_err(|e| format!("resolve {peer}: {e}"))?
        .collect();
    let Some(ip) = addrs
        .iter()
        .map(|a| a.ip())
        .find(|ip| ip.is_ipv4())
        .or_else(|| addrs.first().map(|a| a.ip()))
    else {
        return Err(format!("no address for {peer}; window stays on this PC"));
    };
    if crate::discover::probe(cfg.offer_port, &[ip], Duration::from_millis(700)).is_empty() {
        return Err(format!(
            "{peer} is not reachable (is Lan Mouse handoff running there?). Window stays on this PC."
        ));
    }
    Ok(())
}

/// A window handoff starts only when F1 is held on purpose. A plain drag to
/// the edge keeps the window on this PC so a window is never sent by mistake.
#[allow(dead_code)]
fn should_handoff(
    f1_held: bool,
    moved_recently: bool,
    inside: bool,
    already_triggered: bool,
    ready: bool,
) -> bool {
    f1_held && moved_recently && inside && !already_triggered && ready
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_requires_f1_held() {
        assert!(!should_handoff(false, true, true, false, true));
        assert!(should_handoff(true, true, true, false, true));
        assert!(!should_handoff(true, false, true, false, true));
        assert!(!should_handoff(true, true, false, false, true));
        assert!(!should_handoff(true, true, true, true, true));
        assert!(!should_handoff(true, true, true, false, false));
    }

    #[test]
    fn edge_to_peer_mapping_uses_client_position() {
        let value: toml::Value = toml::from_str(
            r#"
[[clients]]
hostname = "left-pc"
ips = ["10.0.0.2"]
position = "Left"

[[clients]]
hostname = "right-pc"
ips = ["10.0.0.3"]
position = "right"

[[clients]]
hostname = "extra-pc"
ips = ["10.0.0.4"]
position = "bottom"
"#,
        )
        .unwrap();
        let cfg = HandoffConfig::default();
        let targets = targets_from_value(Some(&value), &cfg);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].edge, "left");
        assert_eq!(targets[0].peer, "10.0.0.2");
        assert_eq!(targets[0].name, "left-pc");
        assert_eq!(targets[1].edge, "right");
        assert_eq!(targets[1].peer, "10.0.0.3");
    }

    #[test]
    fn old_peer_fields_work_as_default_edge() {
        let value: toml::Value = toml::from_str(
            r#"
[[clients]]
hostname = "left-pc"
ips = ["10.0.0.2"]
position = "left"
"#,
        )
        .unwrap();
        let cfg = HandoffConfig {
            peer_ip: Some("10.0.0.9".into()),
            edge: Some("top".into()),
            ..HandoffConfig::default()
        };
        let targets = targets_from_value(Some(&value), &cfg);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].edge, "left");
        assert_eq!(targets[1].edge, "top");
        assert_eq!(targets[1].peer, "10.0.0.9");
    }

    #[test]
    fn old_peer_fields_still_fill_missing_config() {
        let cfg = HandoffConfig {
            peer_ip: Some("10.0.0.9".into()),
            edge: Some("right".into()),
            ..HandoffConfig::default()
        };
        let targets = targets_from_value(None, &cfg);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].peer, "10.0.0.9");
        assert_eq!(targets[0].edge, "right");
    }
}
