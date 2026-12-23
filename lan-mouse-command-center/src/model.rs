//! Pure data and command helpers for the Lan Mouse Command Center.
//!
//! These functions merge the local device report (`lan-mouse center`), the
//! live link state (`lan-mouse status --json`) and the LAN PC list
//! (`lan-mouse discover --json`) into one desk view. No network or UI code
//! lives here, so the merge rules have plain unit tests.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use lan_mouse_center::power::{HelperReply, PowerPc};
use lan_mouse_center::{CenterReport, format_bytes};
use serde::Deserialize;

/// Largest note, in bytes, the PC bus accepts for a message.
pub const MAX_NOTE_BYTES: usize = 4096;

/// Built-in finder pages for phones (ring and locate).
pub const FIND_ANDROID_URL: &str = "https://www.google.com/android/find";
pub const FIND_IOS_URL: &str = "https://www.icloud.com/find";

pub fn finder_name(url: &str) -> &'static str {
    if url.contains("icloud") {
        "Apple Find My"
    } else {
        "Google Find My Device"
    }
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct PhoneInfo {
    pub url: String,
    pub port: u16,
    pub agent: String,
}

pub fn parse_phone_info(text: &str) -> Option<PhoneInfo> {
    let info = serde_json::from_str::<PhoneInfo>(text.trim()).ok()?;
    let url = info.url.trim();
    if url.starts_with("http://") || url.starts_with("https://") {
        Some(PhoneInfo {
            url: url.to_string(),
            ..info
        })
    } else {
        None
    }
}

/// True when a UFW rules file has an allow rule for TCP on `port`.
pub fn firewall_rule_present(rules: &str, port: u16) -> bool {
    let needle = format!("--dport {port}");
    rules
        .lines()
        .any(|line| line.contains("-p tcp") && line.contains(&needle) && line.contains("ACCEPT"))
}

/// Shell command shown to the user when UFW blocks the phone page.
pub fn firewall_allow_command(port: u16) -> String {
    format!("sudo ufw allow {port}/tcp")
}

/// Arguments for `pkexec` to allow the phone page port in UFW.
pub fn firewall_allow_args(port: u16) -> Vec<String> {
    vec!["ufw".into(), "allow".into(), format!("{port}/tcp")]
}

#[derive(Debug, Clone, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct DeskMessage {
    pub time: String,
    pub from: String,
    pub direction: String,
    pub text: String,
}

pub fn parse_messages(text: &str) -> Vec<DeskMessage> {
    serde_json::from_str::<Vec<DeskMessage>>(text.trim()).unwrap_or_default()
}

/// Name shown in the desk feed: `You` for sent notes, the PC name for
/// received notes.
pub fn message_sender(msg: &DeskMessage) -> String {
    if msg.direction == "out" {
        "You".to_string()
    } else if msg.from.trim().is_empty() {
        "PC".to_string()
    } else {
        msg.from.clone()
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct StatusJson {
    pub schema: u32,
    pub version: String,
    pub host: String,
    pub os: String,
    pub services: ServicesJson,
    pub peer: Option<PeerJson>,
    pub peers: Vec<PeerJson>,
    pub input: LinkJson,
    /// game mode is on: mouse and keyboard stay on this PC
    #[serde(default)]
    pub game_mode: bool,
    /// session extras switch (Options via tap F1 or `lan-mouse extras`)
    #[serde(default)]
    pub extras: bool,
    pub handoff: HandoffJson,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct ServicesJson {
    pub mouse_active: bool,
    pub handoff_active: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct PeerJson {
    pub name: Option<String>,
    pub ip: Option<String>,
    pub edge: String,
    pub active: bool,
    pub connected: bool,
    pub port: u16,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct LinkJson {
    pub connected: bool,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct HandoffJson {
    pub active: bool,
    pub peer: Option<String>,
    pub edge: String,
    pub offer_port: u16,
    pub targets: Vec<HandoffTargetJson>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct HandoffTargetJson {
    pub peer: String,
    pub name: String,
    pub edge: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct DiscoverJson {
    pub schema: u32,
    pub host: String,
    pub pcs: Vec<PcJson>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct PcJson {
    pub name: String,
    pub ip: String,
    pub os: String,
    pub version: Option<String>,
    pub installed: bool,
    pub mouse_active: bool,
    pub handoff_active: bool,
    pub ssh: bool,
    pub winrm: bool,
    pub smb: bool,
    /// "pc", "computer", "device", "phone" or "tablet"
    #[serde(default)]
    pub kind: String,
    /// maker from the network address when known
    #[serde(default)]
    pub vendor: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    ThisPc,
    Paired,
    Lan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Info,
    Muted,
    Warn,
    Bad,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceAction {
    Install { target: String, edge: String },
    Update { target: String },
    Repair { target: String },
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRow {
    pub kind: DeviceKind,
    pub name: String,
    pub ip: String,
    pub os: String,
    pub version: String,
    pub edge: Option<String>,
    pub state: String,
    pub tone: Tone,
    pub detail: String,
    pub admin: String,
    pub action: DeviceAction,
    pub linked: bool,
    /// Finder page for phones (ring and locate).
    pub find_url: Option<String>,
}

pub fn parse_status(text: &str) -> Option<StatusJson> {
    serde_json::from_str::<StatusJson>(text.trim())
        .ok()
        .or_else(|| {
            let line = text
                .lines()
                .rev()
                .find(|l| l.trim_start().starts_with('{'))?;
            serde_json::from_str(line.trim()).ok()
        })
}

pub fn parse_discover(text: &str) -> Option<DiscoverJson> {
    serde_json::from_str::<DiscoverJson>(text.trim())
        .ok()
        .or_else(|| {
            let line = text
                .lines()
                .rev()
                .find(|l| l.trim_start().starts_with('{'))?;
            serde_json::from_str(line.trim()).ok()
        })
}

fn admin_label(pc: &PcJson) -> String {
    let mut channels = Vec::new();
    if pc.ssh {
        channels.push("ssh");
    }
    if pc.winrm {
        channels.push("winrm");
    }
    if pc.smb {
        channels.push("smb");
    }
    if channels.is_empty() {
        "no admin channel".to_string()
    } else {
        channels.join(" / ")
    }
}

fn peer_state(peer: &PeerJson) -> (&'static str, Tone) {
    match (peer.connected, peer.active) {
        (true, _) => ("Connected", Tone::Good),
        (false, true) => ("Paused", Tone::Info),
        (false, false) => ("Offline", Tone::Muted),
    }
}

pub fn default_edge(status: Option<&StatusJson>) -> String {
    if let Some(s) = status {
        if !s.handoff.edge.is_empty() && s.handoff.edge != "-" {
            return s.handoff.edge.clone();
        }
        if let Some(t) = s.handoff.targets.first() {
            if !t.edge.is_empty() {
                return t.edge.clone();
            }
        }
    }
    "left".to_string()
}

/// Merge this PC, paired PCs and other LAN PCs into one desk list.
/// This PC comes first, then paired PCs, then other PCs with installed PCs
/// before PCs that still need an install.
pub fn merge_devices(
    report: Option<&CenterReport>,
    status: Option<&StatusJson>,
    discover: Option<&DiscoverJson>,
    fallback_host: &str,
) -> Vec<DeviceRow> {
    let mut rows = Vec::new();
    let host = status
        .map(|s| s.host.as_str())
        .filter(|h| !h.is_empty())
        .or_else(|| discover.map(|d| d.host.as_str()).filter(|h| !h.is_empty()))
        .or_else(|| report.map(|r| r.host.as_str()).filter(|h| !h.is_empty()))
        .unwrap_or(fallback_host)
        .to_string();
    let local_ip = report
        .and_then(|r| r.network.primary_ip.clone())
        .unwrap_or_default();
    let edge_default = default_edge(status);
    let discover_pcs: &[PcJson] = discover.map(|d| d.pcs.as_slice()).unwrap_or(&[]);

    let mut local_detail = String::from("This PC");
    if let Some(r) = report {
        if !r.os.is_empty() {
            local_detail.push_str(&format!(" - {}", r.os));
        }
        if !r.kernel.is_empty() {
            local_detail.push_str(&format!(" - kernel {}", r.kernel));
        }
        if !r.cpu.model.is_empty() {
            local_detail.push_str(&format!(" - {} cores", r.cpu.cores));
        }
        if r.memory.total_bytes > 0 {
            let used = r
                .memory
                .total_bytes
                .saturating_sub(r.memory.available_bytes);
            local_detail.push_str(&format!(
                " - {} / {} RAM",
                format_bytes(used),
                format_bytes(r.memory.total_bytes)
            ));
        }
        if let Some(disk) = r.disks.first() {
            local_detail.push_str(&format!(" - {} {}% used", disk.mount, disk.percent));
        }
    }
    let (local_state, local_tone) = match status {
        Some(s) if s.services.mouse_active && (s.services.handoff_active || !s.extras) => {
            ("Lan Mouse on", Tone::Good)
        }
        Some(s) if s.services.mouse_active || s.services.handoff_active => {
            ("Needs repair", Tone::Warn)
        }
        Some(_) => ("Lan Mouse off", Tone::Bad),
        None => ("Local", Tone::Muted),
    };
    rows.push(DeviceRow {
        kind: DeviceKind::ThisPc,
        name: if host.is_empty() {
            "This PC".to_string()
        } else {
            host.clone()
        },
        ip: local_ip.clone(),
        os: report.map(|r| r.os.clone()).unwrap_or_default(),
        version: status.map(|s| s.version.clone()).unwrap_or_default(),
        edge: None,
        state: local_state.to_string(),
        tone: local_tone,
        detail: local_detail,
        admin: String::new(),
        action: DeviceAction::None,
        linked: true,
        find_url: None,
    });

    let mut seen_ip = HashSet::new();
    let mut seen_name = HashSet::new();
    if !local_ip.is_empty() {
        seen_ip.insert(local_ip.clone());
    }
    if !host.is_empty() {
        seen_name.insert(host.to_lowercase());
    }

    if let Some(s) = status {
        let mut peers = s.peers.clone();
        if peers.is_empty() {
            if let Some(p) = &s.peer {
                peers.push(p.clone());
            }
        }
        for peer in peers {
            let ip = peer.ip.clone().unwrap_or_default();
            let name = peer
                .name
                .clone()
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| {
                    if ip.is_empty() {
                        "PC".to_string()
                    } else {
                        ip.clone()
                    }
                });
            if !ip.is_empty() {
                seen_ip.insert(ip.clone());
            }
            seen_name.insert(name.to_lowercase());
            let found = discover_pcs.iter().find(|p| {
                (!ip.is_empty() && p.ip == ip)
                    || (!p.name.is_empty() && p.name.eq_ignore_ascii_case(&name))
            });
            let (state, tone) = peer_state(&peer);
            let edge = if peer.edge.is_empty() || peer.edge == "-" {
                None
            } else {
                Some(peer.edge.clone())
            };
            let edge_label = edge.clone().unwrap_or_else(|| edge_default.clone());
            let connected = peer.connected || peer.active;
            let action = match found {
                Some(pc) if pc.installed && pc.mouse_active => DeviceAction::Update {
                    target: target_of(pc),
                },
                Some(pc) if pc.installed => DeviceAction::Repair {
                    target: target_of(pc),
                },
                _ => DeviceAction::None,
            };
            let mut detail = format!(
                "Paired PC on the {edge_label} edge - link {}",
                if connected { "up" } else { "down" }
            );
            if let Some(pc) = found {
                if pc.installed {
                    detail.push_str(&format!(
                        " - {} - ready",
                        if pc.os.is_empty() || pc.os == "unknown" {
                            "PC"
                        } else {
                            &pc.os
                        }
                    ));
                }
            }
            if !ip.is_empty() {
                detail.push_str(&format!(" - {ip}"));
            }
            rows.push(DeviceRow {
                kind: DeviceKind::Paired,
                name,
                ip,
                os: found.map(|p| p.os.clone()).unwrap_or_default(),
                version: found.and_then(|p| p.version.clone()).unwrap_or_default(),
                edge,
                state: state.to_string(),
                tone,
                detail,
                admin: found.map(admin_label).unwrap_or_default(),
                action,
                linked: connected,
                find_url: None,
            });
        }
    }

    let mut lan: Vec<DeviceRow> = Vec::new();
    let mut others: Vec<DeviceRow> = Vec::new();
    for pc in discover_pcs {
        if pc.ip.is_empty() {
            continue;
        }
        if !local_ip.is_empty() && pc.ip == local_ip {
            continue;
        }
        if matches!(pc.kind.as_str(), "phone" | "tablet") {
            if seen_ip.contains(&pc.ip)
                || (!pc.name.is_empty() && seen_name.contains(&pc.name.to_lowercase()))
            {
                continue;
            }
            let label = if pc.kind == "tablet" {
                "Tablet"
            } else {
                "Phone"
            };
            let os_key = pc.os.to_lowercase();
            let name = if !pc.name.is_empty() {
                pc.name.clone()
            } else {
                match (pc.kind.as_str(), os_key.as_str()) {
                    ("tablet", "ios") => "iPad".to_string(),
                    ("tablet", "android") => "Android tablet".to_string(),
                    ("tablet", _) => "Tablet".to_string(),
                    (_, "ios") => "iPhone".to_string(),
                    (_, "android") => "Android phone".to_string(),
                    _ => "Phone".to_string(),
                }
            };
            let os = match os_key.as_str() {
                "android" => "Android",
                "ios" => "iOS",
                _ => "",
            };
            let mut detail = label.to_string();
            if !os.is_empty() {
                detail.push_str(&format!(" - {os}"));
            }
            if let Some(v) = pc.vendor.as_deref().filter(|v| !v.is_empty()) {
                detail.push_str(&format!(" - {}", short_vendor(v)));
            }
            detail.push_str(&format!(" - {}", pc.ip));
            let find_url = if os_key == "ios" {
                FIND_IOS_URL
            } else {
                FIND_ANDROID_URL
            };
            others.push(DeviceRow {
                kind: DeviceKind::Lan,
                name,
                ip: pc.ip.clone(),
                os: pc.os.clone(),
                version: String::new(),
                edge: None,
                state: "On Wi-Fi".to_string(),
                tone: Tone::Info,
                detail,
                admin: String::new(),
                action: DeviceAction::None,
                linked: false,
                find_url: Some(find_url.to_string()),
            });
            continue;
        }
        let name = if pc.name.is_empty() {
            pc.ip.clone()
        } else {
            pc.name.clone()
        };
        if seen_ip.contains(&pc.ip) || seen_name.contains(&name.to_lowercase()) {
            continue;
        }
        let (state, tone) = if !pc.installed {
            ("Not installed".to_string(), Tone::Muted)
        } else if pc.mouse_active {
            // Handoff is opt-in (extras off), so mouse sharing means ready.
            ("Ready".to_string(), Tone::Good)
        } else if pc.handoff_active {
            ("Needs repair".to_string(), Tone::Warn)
        } else {
            ("Stopped".to_string(), Tone::Bad)
        };
        let target = target_of(pc);
        let action = if !pc.installed {
            DeviceAction::Install {
                target: target.clone(),
                edge: edge_default.clone(),
            }
        } else if pc.mouse_active {
            DeviceAction::Update {
                target: target.clone(),
            }
        } else {
            DeviceAction::Repair {
                target: target.clone(),
            }
        };
        let os = if pc.os.is_empty() || pc.os == "unknown" {
            "OS unknown".to_string()
        } else {
            pc.os.clone()
        };
        let version = pc.version.clone().unwrap_or_default();
        let mut detail = format!("LAN PC - {os}");
        if !version.is_empty() {
            detail.push_str(&format!(" - Lan Mouse {version}"));
        }
        if let Some(v) = pc.vendor.as_deref().filter(|v| !v.is_empty()) {
            detail.push_str(&format!(" - {}", short_vendor(v)));
        }
        detail.push_str(&format!(" - {}", pc.ip));
        lan.push(DeviceRow {
            kind: DeviceKind::Lan,
            name,
            ip: pc.ip.clone(),
            os: pc.os.clone(),
            version,
            edge: None,
            state,
            tone,
            detail,
            admin: admin_label(pc),
            action,
            linked: false,
            find_url: None,
        });
    }
    lan.sort_by(|a, b| {
        let ai = matches!(a.action, DeviceAction::Install { .. });
        let bi = matches!(b.action, DeviceAction::Install { .. });
        ai.cmp(&bi)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.ip.cmp(&b.ip))
    });
    others.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.ip.cmp(&b.ip))
    });
    rows.extend(lan);
    rows.extend(others);
    rows
}

/// Short maker name for the device line: drop legal suffixes and soften
/// ALL-CAPS names.
fn short_vendor(vendor: &str) -> String {
    let v = vendor.split(',').next().unwrap_or(vendor).trim();
    let mut words = Vec::new();
    for word in v.split_whitespace() {
        let clean = word.trim_end_matches('.');
        let up = clean.to_ascii_uppercase();
        if matches!(
            up.as_str(),
            "PTE"
                | "LTD"
                | "INC"
                | "CO"
                | "LLC"
                | "CORP"
                | "CORPORATION"
                | "LIMITED"
                | "GMBH"
                | "OY"
                | "COMPANY"
        ) {
            break;
        }
        let letters: Vec<char> = clean.chars().filter(|c| c.is_alphabetic()).collect();
        let all_caps = !letters.is_empty() && letters.iter().all(|c| c.is_uppercase());
        if all_caps {
            let mut chars = clean.chars();
            if let Some(first) = chars.next() {
                let mut w = first.to_uppercase().to_string();
                w.push_str(&chars.as_str().to_lowercase());
                words.push(w);
            }
        } else if !clean.is_empty() {
            words.push(clean.to_string());
        }
    }
    if words.is_empty() {
        v.to_string()
    } else {
        words.join(" ")
    }
}

fn target_of(pc: &PcJson) -> String {
    if pc.name.is_empty() {
        pc.ip.clone()
    } else {
        pc.name.clone()
    }
}

/// Ping targets for the whole desk: every device with an IP plus the gateway
/// once, at the end. A device with the gateway IP is listed as "Gateway".
pub fn ping_targets(rows: &[DeviceRow], gateway: Option<&str>) -> Vec<(String, String)> {
    let gateway = gateway.filter(|gw| !gw.is_empty() && *gw != "-");
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for row in rows {
        if row.ip.is_empty() || row.ip == "-" || Some(row.ip.as_str()) == gateway {
            continue;
        }
        if seen.insert(row.ip.clone()) {
            let kind = match row.kind {
                DeviceKind::ThisPc => "this PC",
                DeviceKind::Paired => "paired",
                DeviceKind::Lan => "LAN",
            };
            out.push((row.ip.clone(), format!("{} ({kind})", row.name)));
        }
    }
    if let Some(gw) = gateway {
        if seen.insert(gw.to_string()) {
            out.push((gw.to_string(), "Gateway".to_string()));
        }
    }
    out
}

/// PCs that can take `update-on` / repair in one pass (installed, not this PC).
pub fn update_targets(rows: &[DeviceRow]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for row in rows {
        if row.kind == DeviceKind::ThisPc {
            continue;
        }
        let target = match &row.action {
            DeviceAction::Update { target } | DeviceAction::Repair { target } => target.clone(),
            _ => continue,
        };
        if !target.is_empty() && seen.insert(target.clone()) {
            out.push(target);
        }
    }
    out
}

/// Linked peers that can take a message now (connected or active).
pub fn linked_peers(status: Option<&StatusJson>) -> Vec<String> {
    let Some(s) = status else {
        return Vec::new();
    };
    let mut peers = s.peers.clone();
    if peers.is_empty() {
        if let Some(p) = &s.peer {
            peers.push(p.clone());
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for peer in peers {
        if !(peer.connected || peer.active) {
            continue;
        }
        let target = peer
            .name
            .clone()
            .filter(|n| !n.is_empty())
            .or_else(|| peer.ip.clone())
            .unwrap_or_default();
        if !target.is_empty() && seen.insert(target.clone()) {
            out.push(target);
        }
    }
    out
}

pub fn ensure_args() -> Vec<String> {
    vec!["start".into()]
}

pub fn install_args(target: &str, edge: &str) -> Vec<String> {
    vec![
        "install-on".into(),
        target.into(),
        "--edge".into(),
        edge.into(),
        "--json".into(),
    ]
}

pub fn update_args(target: &str) -> Vec<String> {
    vec!["update-on".into(), target.into(), "--json".into()]
}

pub fn game_mode_label(on: bool) -> &'static str {
    if on {
        "Lock mouse: ON"
    } else {
        "Lock mouse: OFF"
    }
}

pub fn game_mode_args(on: bool) -> Vec<String> {
    vec![
        "game".into(),
        if on { "on" } else { "off" }.into(),
        "--json".into(),
    ]
}

pub fn extras_label(on: bool) -> &'static str {
    if on {
        "Risky features: ON"
    } else {
        "Risky features: OFF"
    }
}

pub fn extras_args(on: bool) -> Vec<String> {
    let mut args = vec![
        "extras".into(),
        if on { "on" } else { "off" }.into(),
        "--json".into(),
        "--source".into(),
        "Command Center".into(),
    ];
    if on {
        args.push("--confirm".into());
    }
    args
}

pub fn send_note_args(target: &str, text: &str) -> Vec<String> {
    vec![
        "send".into(),
        "--to".into(),
        target.into(),
        "--topic".into(),
        "note".into(),
        "--".into(),
        text.into(),
    ]
}

pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

pub fn quick_commands(exe: &str) -> Vec<(&'static str, String)> {
    let quoted = shell_quote(exe);
    vec![
        ("Status", format!("{quoted} status")),
        ("Network", "ip -brief addr; echo; ip route".to_string()),
        ("Devices", format!("{quoted} center")),
        ("Disk", "df -hT /".to_string()),
        (
            "Services",
            "systemctl --user --no-pager --lines=8 status lan-mouse.service lan-mouse-handoff.service"
                .to_string(),
        ),
        ("LAN scan", format!("{quoted} discover")),
    ]
}

/// One-line message from a `--json` CLI reply, or a short fallback.
pub fn extract_message(output: &str, ok: bool) -> String {
    for line in output.lines().rev() {
        let line = line.trim();
        if line.starts_with('{') {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
                if let Some(m) = v.get("message").and_then(|x| x.as_str()) {
                    if !m.is_empty() {
                        return m.to_string();
                    }
                }
            }
        }
    }
    if ok {
        "Done".to_string()
    } else {
        "Could not finish. Check the other PC and try again.".to_string()
    }
}

/// Readable output for the box under the command bar.
pub fn action_output(output: &str, ok: bool) -> String {
    for line in output.lines().rev() {
        let line = line.trim();
        if line.starts_with('{') {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line) {
                if let Some(m) = v.get("message").and_then(|x| x.as_str()) {
                    let mut text = m.to_string();
                    if let Some(steps) = v.get("steps").and_then(|s| s.as_array()) {
                        for step in steps {
                            if let Some(step) = step.as_str() {
                                text.push_str("\n  - ");
                                text.push_str(step);
                            }
                        }
                    }
                    return text;
                }
            }
        }
    }
    let text = output.trim();
    if text.is_empty() {
        extract_message(output, ok)
    } else {
        text.to_string()
    }
}

/// Session flag for the Command Center power/Buffy risky gate. It is off by
/// default and disappears on logout.
pub const POWER_GATE_FILE: &str = "lan-mouse-power-gate";
/// Written only on a confirmed turn-on: "<user> via <source> at <time>".
pub const POWER_GATE_BY_FILE: &str = "lan-mouse-power-gate-by";
const HISTORY_LIMIT: usize = 200;

pub fn power_controls_label(on: bool) -> &'static str {
    if on {
        "Power controls: ON"
    } else {
        "Power controls: OFF"
    }
}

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

pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Local date and time `YYYY-MM-DD HH:MM:SS` for the history log.
#[cfg(target_os = "linux")]
pub fn format_time_local(epoch: u64) -> String {
    let t = epoch as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
    if ok {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    } else {
        format!("epoch {epoch}")
    }
}

#[cfg(not(target_os = "linux"))]
pub fn format_time_local(epoch: u64) -> String {
    format!("epoch {epoch}")
}

pub fn now_label() -> String {
    format_time_local(now_epoch())
}

pub fn config_dir_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    base.join("lan-mouse")
}

pub fn runtime_dir_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

pub fn data_dir_path() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from(".local/share"));
    base.join("lan-mouse")
}

pub fn power_history_path() -> PathBuf {
    data_dir_path().join("power-history.tsv")
}

/// True only when the user confirmed turning power controls on for this session.
pub fn power_gate_is_on_in(runtime_dir: &Path) -> bool {
    let on = fs::read_to_string(runtime_dir.join(POWER_GATE_FILE))
        .map(|s| s.trim() == "1")
        .unwrap_or(false);
    let by = fs::read_to_string(runtime_dir.join(POWER_GATE_BY_FILE))
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    on && by
}

pub fn set_power_gate_in(runtime_dir: &Path, on: bool, source: &str) -> Result<(), String> {
    fs::create_dir_all(runtime_dir).map_err(|e| format!("runtime dir: {e}"))?;
    if on {
        let by = format!("{} via {} at {}", actor(), source, now_label());
        fs::write(runtime_dir.join(POWER_GATE_FILE), "1")
            .map_err(|e| format!("power gate: {e}"))?;
        fs::write(runtime_dir.join(POWER_GATE_BY_FILE), by)
            .map_err(|e| format!("power gate record: {e}"))?;
    } else {
        let _ = fs::remove_file(runtime_dir.join(POWER_GATE_FILE));
        let _ = fs::remove_file(runtime_dir.join(POWER_GATE_BY_FILE));
    }
    Ok(())
}

/// One line from the Command Center power/task history.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryEntry {
    pub time: String,
    pub pc: String,
    pub action: String,
    pub ok: bool,
    pub detail: String,
}

pub fn clean_field(text: &str, max: usize) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .chars()
        .take(max)
        .collect()
}

pub fn parse_history(text: &str) -> Vec<HistoryEntry> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(5, '\t');
            let time = parts.next()?.trim().to_string();
            let pc = parts.next().unwrap_or("").to_string();
            let action = parts.next()?.trim().to_string();
            let ok = parts.next()? == "ok";
            let detail = parts.next().unwrap_or("").to_string();
            if time.is_empty() || action.is_empty() {
                return None;
            }
            Some(HistoryEntry {
                time,
                pc,
                action,
                ok,
                detail,
            })
        })
        .collect()
}

/// Newest first, up to `limit` entries.
pub fn load_history(path: &Path, limit: usize) -> Vec<HistoryEntry> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let mut entries = parse_history(&text);
    entries.reverse();
    entries.truncate(limit);
    entries
}

fn write_private(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("history dir: {e}"))?;
    }
    #[cfg(target_os = "linux")]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| format!("history: {e}"))?;
        file.write_all(text.as_bytes())
            .map_err(|e| format!("history: {e}"))?;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        fs::write(path, text).map_err(|e| format!("history: {e}"))
    }
}

/// Append one event and keep the newest 200 lines.
pub fn append_history(
    path: &Path,
    pc: &str,
    action: &str,
    ok: bool,
    detail: &str,
) -> Result<(), String> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = existing.lines().map(str::to_string).collect();
    lines.push(format!(
        "{}\t{}\t{}\t{}\t{}",
        now_label(),
        clean_field(pc, 60),
        clean_field(action, 40),
        if ok { "ok" } else { "fail" },
        clean_field(detail, 240)
    ));
    if lines.len() > HISTORY_LIMIT {
        lines.drain(0..lines.len() - HISTORY_LIMIT);
    }
    let mut text = lines.join("\n");
    text.push('\n');
    write_private(path, &text)
}

/// Short status line and tone for one managed PC row.
pub fn helper_status_text(pc: &PowerPc, helper: Option<&HelperReply>) -> (String, Tone) {
    let Some(r) = helper else {
        return (
            "Helper offline - run `lan-mouse helper serve` on this PC".into(),
            Tone::Muted,
        );
    };
    if !r.ok {
        return (format!("Helper refused: {}", r.message), Tone::Bad);
    }
    if let Some(pending) = &r.pending {
        let what = if pending == "auto" {
            "Idle shutdown"
        } else {
            "Shutdown"
        };
        return (
            format!(
                "{what} pending - {}s left - Cancel to stop",
                r.pending_secs.unwrap_or(0)
            ),
            Tone::Warn,
        );
    }
    if r.tasks_running > 0 {
        return (
            format!("Online - Buffy task running ({})", r.tasks_running),
            Tone::Info,
        );
    }
    let idle = r
        .idle_secs
        .map(|s| {
            if s >= 3600 {
                format!("idle {}h", s / 3600)
            } else if s >= 60 {
                format!("idle {}m", s / 60)
            } else {
                format!("idle {s}s")
            }
        })
        .unwrap_or_else(|| "idle unknown".into());
    let auto = if r.never_shutdown {
        "never auto".to_string()
    } else if r.auto_minutes == 0 {
        "auto off".to_string()
    } else {
        format!("auto {} min", r.auto_minutes)
    };
    let armed = if r.armed {
        auto
    } else {
        format!("not armed ({auto})")
    };
    let mut text = format!("Online - {idle} - {armed}");
    if r.in_use {
        text.push_str(" - in use");
    }
    if !r.name.trim().is_empty() {
        text.push_str(&format!(" - {}", r.name.trim()));
    }
    let tone = if pc.never_shutdown || pc.idle_minutes == 0 {
        Tone::Info
    } else {
        Tone::Good
    };
    (text, tone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lan_mouse_center::NetworkInfo;

    fn report() -> CenterReport {
        CenterReport {
            host: "linux-pc".into(),
            os: "Omarchy".into(),
            kernel: "7.3.6".into(),
            network: NetworkInfo {
                primary_ip: Some("10.0.0.157".into()),
                primary_iface: Some("wlp4s0".into()),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn status() -> StatusJson {
        parse_status(
            r#"{
              "schema": 2, "version": "0.11.0", "host": "linux-pc", "os": "linux",
              "services": {"mouse_active": true, "handoff_active": true},
              "peer": {"name": "win-pc", "ip": "10.0.0.184", "edge": "left", "active": true, "connected": true, "port": 4242},
              "peers": [{"name": "win-pc", "ip": "10.0.0.184", "edge": "left", "active": true, "connected": true, "port": 4242}],
              "input": {"connected": true},
              "game_mode": true,
              "extras": true,
              "handoff": {"active": false, "peer": "10.0.0.184", "edge": "left", "offer_port": 4243,
                "targets": [{"peer": "10.0.0.184", "name": "win-pc", "edge": "left"}]}
            }"#,
        )
        .unwrap()
    }

    fn discover() -> DiscoverJson {
        parse_discover(
            r#"{
              "schema": 1, "host": "linux-pc",
              "pcs": [
                {"name": "win-pc", "ip": "10.0.0.184", "os": "windows", "version": "0.11.0", "installed": true, "mouse_active": true, "handoff_active": true, "ssh": false, "winrm": true, "smb": true},
                {"name": "", "ip": "10.0.0.168", "os": "unknown", "version": null, "installed": false, "mouse_active": false, "handoff_active": false, "ssh": true, "winrm": false, "smb": false},
                {"name": "pc3", "ip": "10.0.0.170", "os": "linux", "version": "0.11.0", "installed": true, "mouse_active": true, "handoff_active": false, "ssh": true, "winrm": false, "smb": false}
              ]
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn merge_lists_this_pc_paired_then_lan_once() {
        let rows = merge_devices(Some(&report()), Some(&status()), Some(&discover()), "host");
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].kind, DeviceKind::ThisPc);
        assert_eq!(rows[0].state, "Lan Mouse on");
        assert_eq!(rows[0].ip, "10.0.0.157");
        assert_eq!(rows[1].kind, DeviceKind::Paired);
        assert_eq!(rows[1].name, "win-pc");
        assert_eq!(rows[1].state, "Connected");
        assert_eq!(
            rows[1].action,
            DeviceAction::Update {
                target: "win-pc".into()
            }
        );
        // win-pc is paired, so it is not listed a second time as a LAN PC
        assert_eq!(rows.iter().filter(|r| r.ip == "10.0.0.184").count(), 1);
        // pc3 runs mouse sharing with extras off (handoff off), so it is ready
        assert_eq!(rows[2].kind, DeviceKind::Lan);
        assert_eq!(rows[2].state, "Ready");
        assert_eq!(
            rows[2].action,
            DeviceAction::Update {
                target: "pc3".into()
            }
        );
        assert_eq!(rows[3].state, "Not installed");
        assert_eq!(
            rows[3].action,
            DeviceAction::Install {
                target: "10.0.0.168".into(),
                edge: "left".into()
            }
        );
        assert_eq!(rows[3].admin, "ssh");
    }

    #[test]
    fn merge_works_with_only_discover() {
        let rows = merge_devices(None, None, Some(&discover()), "fallback");
        assert_eq!(rows[0].name, "linux-pc");
        assert_eq!(rows[0].state, "Local");
        assert_eq!(rows.len(), 4);
    }

    #[test]
    fn gateway_is_not_a_ping_device_duplicate() {
        let mut rows = merge_devices(Some(&report()), Some(&status()), Some(&discover()), "host");
        rows[0].ip = "10.0.0.1".into();
        let targets = ping_targets(&rows, Some("10.0.0.1"));
        assert_eq!(targets.iter().filter(|(ip, _)| ip == "10.0.0.1").count(), 1);
        let targets = ping_targets(&rows, Some("10.0.0.254"));
        assert_eq!(
            targets.last().unwrap(),
            &("10.0.0.254".to_string(), "Gateway".to_string())
        );
    }

    #[test]
    fn update_targets_skip_this_pc_and_not_installed() {
        let rows = merge_devices(Some(&report()), Some(&status()), Some(&discover()), "host");
        let targets = update_targets(&rows);
        assert_eq!(targets, vec!["win-pc".to_string(), "pc3".to_string()]);
    }

    #[test]
    fn linked_peers_only_include_active_or_connected() {
        let mut s = status();
        s.peers.push(PeerJson {
            name: Some("offline-pc".into()),
            ip: Some("10.0.0.200".into()),
            edge: "right".into(),
            active: false,
            connected: false,
            port: 4242,
        });
        assert_eq!(linked_peers(Some(&s)), vec!["win-pc".to_string()]);
    }

    #[test]
    fn command_builders_keep_args_separate() {
        assert_eq!(ensure_args(), vec!["start"]);
        assert_eq!(
            install_args("10.0.0.168", "right"),
            vec!["install-on", "10.0.0.168", "--edge", "right", "--json"]
        );
        assert_eq!(update_args("win-pc"), vec!["update-on", "win-pc", "--json"]);
        assert_eq!(
            send_note_args("win-pc", "hello world"),
            vec![
                "send",
                "--to",
                "win-pc",
                "--topic",
                "note",
                "--",
                "hello world"
            ]
        );
    }

    #[test]
    fn messages_parse_and_show_sender() {
        let raw = r#"[
            {"time":"18:32","from":"ASUS-TUF-Z790","direction":"in","text":"On my way"},
            {"time":"18:33","from":"linux-pc","direction":"out","text":"Lunch is ready"}
        ]"#;
        let msgs = parse_messages(raw);
        assert_eq!(msgs.len(), 2);
        assert_eq!(message_sender(&msgs[0]), "ASUS-TUF-Z790");
        assert_eq!(message_sender(&msgs[1]), "You");
        assert!(parse_messages("not json").is_empty());
        let empty = DeskMessage::default();
        assert_eq!(message_sender(&empty), "PC");
    }

    #[test]
    fn game_mode_label_parse_and_args() {
        assert_eq!(game_mode_label(false), "Lock mouse: OFF");
        assert_eq!(game_mode_label(true), "Lock mouse: ON");
        assert_eq!(game_mode_args(true), vec!["game", "on", "--json"]);
        assert_eq!(game_mode_args(false), vec!["game", "off", "--json"]);
        assert_eq!(extras_label(false), "Risky features: OFF");
        assert_eq!(extras_label(true), "Risky features: ON");
        assert_eq!(
            extras_args(true),
            vec![
                "extras",
                "on",
                "--json",
                "--source",
                "Command Center",
                "--confirm"
            ]
        );
        assert_eq!(
            extras_args(false),
            vec!["extras", "off", "--json", "--source", "Command Center"]
        );
        assert!(status().extras);
        assert!(status().game_mode);
        assert!(!StatusJson::default().game_mode);
        let old = parse_status(
            r#"{"schema":1,"version":"0.11.0","host":"a","os":"linux","services":{"mouse_active":true,"handoff_active":true},"input":{"connected":true}}"#,
        )
        .unwrap();
        assert!(!old.game_mode);
    }

    #[test]
    fn firewall_fix_command_and_pkexec_args() {
        assert_eq!(firewall_allow_command(8787), "sudo ufw allow 8787/tcp");
        assert_eq!(firewall_allow_args(8787), vec!["ufw", "allow", "8787/tcp"]);
    }

    #[test]
    fn json_reply_gives_message_and_steps() {
        let out = "{\"ok\":false,\"message\":\"WinRM needs a WSMan client\",\"steps\":[\"admin channel: winrm\"]}";
        assert_eq!(extract_message(out, false), "WinRM needs a WSMan client");
        assert_eq!(
            action_output(out, false),
            "WinRM needs a WSMan client\n  - admin channel: winrm"
        );
    }

    #[test]
    fn status_schema_one_peer_field_still_merges() {
        let s = parse_status(
            r#"{"schema":1,"version":"0.11.0","host":"a","os":"linux","services":{"mouse_active":true,"handoff_active":true},"peer":{"name":"b","ip":"10.0.0.2","edge":"right","active":true,"connected":true,"port":4242},"input":{"connected":true}}"#,
        )
        .unwrap();
        assert_eq!(s.schema, 1);
        let rows = merge_devices(None, Some(&s), None, "a");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].state, "Connected");
    }

    #[test]
    fn phones_show_after_pcs_without_install_action() {
        let d = parse_discover(
            r#"{
              "schema": 1, "host": "linux-pc",
              "pcs": [
                {"name": "", "ip": "10.0.0.168", "os": "unknown", "version": null, "installed": false, "mouse_active": false, "handoff_active": false, "ssh": false, "winrm": false, "smb": false, "kind": "device", "vendor": "CLOUD NETWORK TECHNOLOGY SINGAPORE PTE. LTD.", "mac": "d8:80:83:a4:fa:5b"},
                {"name": "Android BJ6M01SD", "ip": "10.0.0.149", "os": "android", "version": null, "installed": false, "mouse_active": false, "handoff_active": false, "ssh": false, "winrm": false, "smb": false, "kind": "phone", "vendor": null, "mac": "7a:68:80:dc:1e:17"}
              ]
            }"#,
        )
        .unwrap();
        let rows = merge_devices(Some(&report()), None, Some(&d), "host");
        assert_eq!(rows.len(), 3);
        let device = &rows[1];
        assert_eq!(device.ip, "10.0.0.168");
        assert_eq!(device.state, "Not installed");
        assert!(device.detail.contains("Cloud Network Technology Singapore"));
        assert!(device.detail.contains("10.0.0.168"));
        let phone = &rows[2];
        assert_eq!(phone.name, "Android BJ6M01SD");
        assert_eq!(phone.state, "On Wi-Fi");
        assert_eq!(phone.tone, Tone::Info);
        assert_eq!(phone.detail, "Phone - Android - 10.0.0.149");
        assert_eq!(phone.action, DeviceAction::None);
        assert!(phone.admin.is_empty());
        assert_eq!(phone.find_url.as_deref(), Some(FIND_ANDROID_URL));
        assert!(
            update_targets(&rows)
                .iter()
                .all(|t| t != "Android BJ6M01SD")
        );
        assert!(
            ping_targets(&rows, None)
                .iter()
                .any(|(ip, _)| ip == "10.0.0.149")
        );
    }

    #[test]
    fn iphone_uses_apple_finder_and_phone_info_parses() {
        let d = parse_discover(
            r#"{"schema":1,"host":"linux-pc","pcs":[{"ip":"10.0.0.150","name":"Johns-iPhone","os":"ios","installed":false,"kind":"phone","vendor":"Apple, Inc."}]}"#,
        )
        .unwrap();
        let rows = merge_devices(None, None, Some(&d), "host");
        let phone = rows.iter().find(|r| r.ip == "10.0.0.150").unwrap();
        assert_eq!(phone.find_url.as_deref(), Some(FIND_IOS_URL));
        assert_eq!(finder_name(FIND_IOS_URL), "Apple Find My");
        assert_eq!(finder_name(FIND_ANDROID_URL), "Google Find My Device");
        let info = parse_phone_info(
            r#"{"url":"http://10.0.0.157:8787/abcd/","port":8787,"agent":"Omarchy default agent"}"#,
        )
        .unwrap();
        assert_eq!(info.port, 8787);
        assert_eq!(info.agent, "Omarchy default agent");
        assert!(parse_phone_info(r#"{"url":"ftp://bad"}"#).is_none());
        assert!(parse_phone_info("not json").is_none());
    }

    #[test]
    fn ufw_rule_check_reads_tcp_port() {
        let rules = "-A ufw-user-input -p tcp --dport 4242 -j ACCEPT\n-A ufw-user-input -p tcp --dport 8787 -j ACCEPT\n";
        assert!(firewall_rule_present(rules, 4242));
        assert!(firewall_rule_present(rules, 8787));
        assert!(!firewall_rule_present(rules, 8788));
        let denied = "-A ufw-user-input -p tcp --dport 8787 -j DROP\n";
        assert!(!firewall_rule_present(denied, 8787));
    }

    #[test]
    fn short_vendor_drops_legal_suffixes() {
        assert_eq!(
            short_vendor("CLOUD NETWORK TECHNOLOGY SINGAPORE PTE. LTD."),
            "Cloud Network Technology Singapore"
        );
        assert_eq!(short_vendor("Apple, Inc."), "Apple");
        assert_eq!(short_vendor("ASUSTek COMPUTER INC."), "ASUSTek Computer");
    }

    #[test]
    fn power_controls_label_and_gate_default_off() {
        assert_eq!(power_controls_label(false), "Power controls: OFF");
        assert_eq!(power_controls_label(true), "Power controls: ON");
        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-gate-test-{}-{}",
            std::process::id(),
            now_epoch()
        ));
        let _ = fs::remove_dir_all(&dir);
        assert!(!power_gate_is_on_in(&dir));
        set_power_gate_on_test(&dir);
        assert!(power_gate_is_on_in(&dir));
        let by = fs::read_to_string(dir.join(POWER_GATE_BY_FILE)).unwrap();
        assert!(by.contains("via Command Center"));
        set_power_gate_in(&dir, false, "Command Center").unwrap();
        assert!(!power_gate_is_on_in(&dir));
        assert!(!dir.join(POWER_GATE_FILE).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    fn set_power_gate_on_test(dir: &Path) {
        set_power_gate_in(dir, true, "Command Center").unwrap();
    }

    #[test]
    fn history_roundtrips_sanitizes_and_returns_newest_first() {
        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-history-test-{}-{}",
            std::process::id(),
            now_epoch()
        ));
        let path = dir.join("power-history.tsv");
        let _ = fs::remove_dir_all(&dir);
        append_history(&path, "ASUS-TUF-Z790", "Wake-on-LAN", true, "packet sent").unwrap();
        append_history(
            &path,
            "ASUS-TUF-Z790",
            "Shut down",
            false,
            "cancelled:\tBuffy\nstill running",
        )
        .unwrap();
        let all = load_history(&path, 10);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].action, "Shut down");
        assert!(!all[0].ok);
        assert_eq!(all[0].detail, "cancelled: Buffy still running");
        assert_eq!(all[1].action, "Wake-on-LAN");
        assert!(all[1].ok);
        let one = load_history(&path, 1);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].action, "Shut down");
        let parsed = parse_history("bad\n10:00\tPC\tPrompt\tok\thi\n");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].time, "10:00");
        assert_eq!(parsed[0].pc, "PC");
        assert_eq!(parsed[0].detail, "hi");
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn helper_status_explains_offline_pending_tasks_and_rules() {
        let pc = PowerPc {
            name: "ASUS".into(),
            never_shutdown: false,
            idle_minutes: 5,
            ..PowerPc::default()
        };
        let (offline, tone) = helper_status_text(&pc, None);
        assert!(offline.contains("Helper offline"));
        assert_eq!(tone, Tone::Muted);
        let refused = HelperReply {
            message: "Wrong token".into(),
            ..HelperReply::default()
        };
        assert_eq!(helper_status_text(&pc, Some(&refused)).1, Tone::Bad);
        let online = HelperReply {
            ok: true,
            name: "ASUS".into(),
            idle_secs: Some(125),
            armed: true,
            auto_minutes: 5,
            ..HelperReply::default()
        };
        let (text, tone) = helper_status_text(&pc, Some(&online));
        assert!(text.contains("idle 2m"));
        assert!(text.contains("auto 5 min"));
        assert!(text.contains("ASUS"));
        assert_eq!(tone, Tone::Good);
        let pending = HelperReply {
            ok: true,
            pending: Some("auto".into()),
            pending_secs: Some(20),
            ..online.clone()
        };
        let (text, tone) = helper_status_text(&pc, Some(&pending));
        assert!(text.contains("Idle shutdown pending"));
        assert!(text.contains("20s"));
        assert_eq!(tone, Tone::Warn);
        let running = HelperReply {
            ok: true,
            tasks_running: 1,
            ..online
        };
        let (text, tone) = helper_status_text(&pc, Some(&running));
        assert!(text.contains("Buffy task running"));
        assert_eq!(tone, Tone::Info);
    }
}
