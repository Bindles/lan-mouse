//! LAN discovery for the one-click setup manager.
//!
//! A small UDP probe reuses the existing handoff offer port (4243). A running
//! handoff daemon answers with `lm-here-1`: host name, OS, version, offer
//! port and public certificate fingerprint. No secret is in the reply.
//! PCs in the local neighbor table that do not answer are listed as
//! "not installed". Phones and other Wi-Fi devices are found with a quick
//! local ARP sweep plus mDNS names (Avahi when present) and a network-card
//! maker lookup; nothing is installed on the phone.

#[cfg(target_os = "linux")]
use std::net::Ipv4Addr;
use std::{
    collections::BTreeMap,
    net::{IpAddr, SocketAddr, TcpStream, UdpSocket},
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::config::{Config, DiscoverArgs};
use crate::handoff::{self, HandoffConfig};

pub const PROBE_MAGIC: &str = "lm-discover-1";
pub const REPLY_MAGIC: &str = "lm-here-1";
pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Probe {
    pub magic: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Here {
    pub magic: String,
    pub name: String,
    pub os: String,
    pub version: String,
    pub port: u16,
    pub fingerprint: String,
    pub mouse_active: bool,
    pub handoff_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pc {
    pub name: String,
    pub ip: String,
    pub os: String,
    pub version: Option<String>,
    pub port: u16,
    pub fingerprint: Option<String>,
    pub installed: bool,
    pub mouse_active: bool,
    pub handoff_active: bool,
    /// admin channels that look open on the target
    pub ssh: bool,
    pub winrm: bool,
    pub smb: bool,
    /// "pc", "computer", "device", "phone" or "tablet"
    #[serde(default)]
    pub kind: String,
    /// maker from the network address when known
    #[serde(default)]
    pub vendor: Option<String>,
    /// network card (MAC) address when known
    #[serde(default)]
    pub mac: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoverReport {
    pub schema: u32,
    pub host: String,
    pub pcs: Vec<Pc>,
}

/// Public certificate fingerprint for the config at `config_path`.
pub fn cert_fingerprint(config_path: &Path) -> String {
    let cert = config_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("lan-mouse.pem");
    crate::crypto::load_certificate(&cert)
        .map(|c| crate::crypto::certificate_fingerprint(&c))
        .unwrap_or_default()
}

pub fn local_ip() -> Option<IpAddr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("10.255.255.255:1").ok()?;
    sock.local_addr().ok().map(|a| a.ip())
}

fn reply(cfg: &HandoffConfig, config_path: &Path) -> Here {
    Here {
        magic: REPLY_MAGIC.into(),
        name: handoff::local_name(),
        os: std::env::consts::OS.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        port: cfg.offer_port,
        fingerprint: cert_fingerprint(config_path),
        mouse_active: lan_mouse_ipc::is_service_running(),
        handoff_active: true,
    }
}

/// If `data` is a discovery probe, send a reply to `src` and return true.
/// Unknown packets return false so the caller can handle a handoff offer.
pub fn maybe_reply(
    data: &[u8],
    cfg: &HandoffConfig,
    config_path: &Path,
    src: SocketAddr,
    sock: &UdpSocket,
) -> bool {
    let Ok(probe) = serde_json::from_slice::<Probe>(data) else {
        return false;
    };
    if probe.magic != PROBE_MAGIC {
        return false;
    }
    let here = reply(cfg, config_path);
    if let Ok(bytes) = serde_json::to_vec(&here) {
        let _ = sock.send_to(&bytes, src);
    }
    true
}

/// Send a probe to the broadcast address and to known neighbors, then collect
/// replies until `timeout` ends.
pub fn probe(port: u16, neighbors: &[IpAddr], timeout: Duration) -> Vec<(IpAddr, Here)> {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };
    let _ = sock.set_broadcast(true);
    let probe = Probe {
        magic: PROBE_MAGIC.into(),
        name: handoff::local_name(),
    };
    let Ok(bytes) = serde_json::to_vec(&probe) else {
        return Vec::new();
    };
    let _ = sock.send_to(&bytes, SocketAddr::from(([255, 255, 255, 255], port)));
    for ip in neighbors {
        let _ = sock.send_to(&bytes, SocketAddr::new(*ip, port));
    }
    let deadline = Instant::now() + timeout;
    let mut out: BTreeMap<IpAddr, Here> = BTreeMap::new();
    let mut buf = [0u8; 4096];
    let mut last_reply: Option<Instant> = None;
    loop {
        if let Some(t) = last_reply {
            if t.elapsed() >= Duration::from_millis(220) {
                break;
            }
        }
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        if left.is_zero() {
            break;
        }
        let _ = sock.set_read_timeout(Some(left.min(Duration::from_millis(80))));
        match sock.recv_from(&mut buf) {
            Ok((n, src)) => {
                let Ok(here) = serde_json::from_slice::<Here>(&buf[..n]) else {
                    continue;
                };
                if here.magic == REPLY_MAGIC {
                    out.insert(src.ip(), here);
                    last_reply = Some(Instant::now());
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => break,
        }
        if Instant::now() >= deadline {
            break;
        }
    }
    out.into_iter().collect()
}

/// Default IPv4 gateway (the router). The router is not a PC to manage, so
/// discovery leaves it out of the PC list.
#[cfg(target_os = "linux")]
pub fn default_gateway() -> Option<IpAddr> {
    let text = std::fs::read_to_string("/proc/net/route").ok()?;
    parse_default_gateway(&text)
}

#[cfg(not(target_os = "linux"))]
pub fn default_gateway() -> Option<IpAddr> {
    None
}

#[cfg(target_os = "linux")]
fn parse_default_gateway(text: &str) -> Option<IpAddr> {
    let mut best: Option<(u32, IpAddr)> = None;
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 8 || fields[1] != "00000000" {
            continue;
        }
        let flags = u32::from_str_radix(fields[3], 16).unwrap_or(0);
        if flags & 0x2 == 0 {
            continue;
        }
        let Ok(raw) = u32::from_str_radix(fields[2], 16) else {
            continue;
        };
        if raw == 0 {
            continue;
        }
        let metric = fields[6].parse::<u32>().unwrap_or(u32::MAX);
        let replace = match best {
            Some((m, _)) => metric < m,
            None => true,
        };
        if replace {
            best = Some((metric, IpAddr::V4(Ipv4Addr::from(raw.swap_bytes()))));
        }
    }
    best.map(|(_, ip)| ip)
}

fn usable_v4(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !v4.is_loopback() && !v4.is_broadcast() && !v4.is_multicast() && !v4.is_link_local()
        }
        IpAddr::V6(_) => false,
    }
}

/// Parse `ip -4 neigh show` into IP -> MAC entries that have a resolved
/// link-layer address. FAILED and INCOMPLETE rows are left out.
#[cfg(target_os = "linux")]
fn parse_neigh(text: &str) -> BTreeMap<IpAddr, String> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 2 {
            continue;
        }
        let Ok(ip) = fields[0].parse::<IpAddr>() else {
            continue;
        };
        if !usable_v4(ip) {
            continue;
        }
        let Some(pos) = fields.iter().position(|f| *f == "lladdr") else {
            continue;
        };
        let Some(mac) = fields.get(pos + 1) else {
            continue;
        };
        let mac = mac.to_lowercase();
        if mac != "00:00:00:00:00:00" && mac != "ff:ff:ff:ff:ff:ff" {
            out.insert(ip, mac);
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn neighbor_macs() -> BTreeMap<IpAddr, String> {
    let Ok(out) = Command::new("ip").args(["-4", "neigh", "show"]).output() else {
        return BTreeMap::new();
    };
    parse_neigh(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(target_os = "linux"))]
fn neighbor_macs() -> BTreeMap<IpAddr, String> {
    BTreeMap::new()
}

/// Parse the local neighbor table (IPv4 only).
pub fn neighbors() -> Vec<IpAddr> {
    #[cfg(target_os = "linux")]
    let mut ips: Vec<IpAddr> = neighbor_macs().into_keys().collect();
    #[cfg(windows)]
    let mut ips: Vec<IpAddr> = {
        let Ok(out) = Command::new("arp").arg("-a").output() else {
            return Vec::new();
        };
        let text = String::from_utf8_lossy(&out.stdout);
        let mut ips = Vec::new();
        for line in text.lines() {
            let first = line.split_whitespace().next().unwrap_or("");
            if let Ok(ip) = first.parse::<IpAddr>() {
                if usable_v4(ip) {
                    ips.push(ip);
                }
            }
        }
        ips
    };
    #[cfg(not(any(target_os = "linux", windows)))]
    let mut ips: Vec<IpAddr> = Vec::new();
    ips.retain(|ip| usable_v4(*ip));
    ips.sort();
    ips.dedup();
    ips
}

/// Local IPv4 address and prefix (for example `10.0.0.157/24`).
#[cfg(target_os = "linux")]
fn local_network() -> Option<(Ipv4Addr, u8)> {
    let out = Command::new("ip")
        .args(["-4", "-o", "addr", "show", "scope", "global"])
        .output()
        .ok()?;
    parse_local_network(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(target_os = "linux")]
fn parse_local_network(text: &str) -> Option<(Ipv4Addr, u8)> {
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some(idx) = fields.iter().position(|f| *f == "inet") else {
            continue;
        };
        let Some(cidr) = fields.get(idx + 1) else {
            continue;
        };
        let Some((ip, prefix)) = cidr.split_once('/') else {
            continue;
        };
        if let (Ok(ip), Ok(prefix)) = (ip.parse::<Ipv4Addr>(), prefix.parse::<u8>()) {
            return Some((ip, prefix));
        }
    }
    None
}

/// Host addresses in the local subnet, capped at one /24 around `ip` so a
/// wide network never makes discovery slow.
#[cfg(target_os = "linux")]
fn sweep_hosts(ip: Ipv4Addr, prefix: u8) -> Vec<Ipv4Addr> {
    let prefix = prefix.max(24);
    if prefix > 30 {
        return Vec::new();
    }
    let mask = u32::MAX << (32 - prefix);
    let base = u32::from(ip) & mask;
    let count = 1u32 << (32 - prefix);
    let mut hosts = Vec::new();
    for h in 1..count.saturating_sub(1) {
        let cand = Ipv4Addr::from(base + h);
        if cand != ip {
            hosts.push(cand);
        }
    }
    hosts
}

/// Wake the ARP table with tiny UDP packets to each local host, then return
/// the resolved neighbors (IP -> MAC). No socket stays open and no service
/// listens; this only asks which devices are on this Wi-Fi/LAN.
#[cfg(target_os = "linux")]
fn arp_sweep(wait: Duration) -> BTreeMap<IpAddr, String> {
    let Some((ip, prefix)) = local_network() else {
        return neighbor_macs();
    };
    let hosts = sweep_hosts(ip, prefix);
    if hosts.is_empty() {
        return neighbor_macs();
    }
    let new_sock = || {
        let s = UdpSocket::bind("0.0.0.0:0").ok()?;
        let _ = s.set_nonblocking(true);
        Some(s)
    };
    let mut sock = new_sock();
    let payload = [0u8; 1];
    for (i, host) in hosts.iter().enumerate() {
        if i % 48 == 0 {
            sock = new_sock();
        }
        if let Some(s) = sock.as_ref() {
            let dst = SocketAddr::new(IpAddr::V4(*host), 9);
            let _ = s.send_to(&payload, dst);
        }
    }
    std::thread::sleep(wait);
    neighbor_macs()
}

/// Ask the local Avahi daemon for the mDNS host name of an IP. Returns None
/// quickly when Avahi is not installed or no name is known.
#[cfg(target_os = "linux")]
fn mdns_name(ip: IpAddr, wait: Duration) -> Option<String> {
    let mut child = Command::new("avahi-resolve")
        .args(["-a", &ip.to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + wait;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let host = text.lines().next()?.split_whitespace().nth(1)?;
    clean_mdns_name(host)
}

fn clean_mdns_name(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.');
    let host = host
        .strip_suffix(".local")
        .or_else(|| host.strip_suffix(".LOCAL"))
        .unwrap_or(host);
    let name = host.replace('_', " ");
    let name = name.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

#[cfg(target_os = "linux")]
fn mdns_names(ips: &[IpAddr], wait: Duration) -> BTreeMap<IpAddr, String> {
    let mut out = BTreeMap::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = ips
            .iter()
            .map(|ip| {
                let ip = *ip;
                scope.spawn(move || (ip, mdns_name(ip, wait)))
            })
            .collect();
        for handle in handles {
            if let Ok((ip, Some(name))) = handle.join() {
                out.insert(ip, name);
            }
        }
    });
    out
}

#[cfg(not(target_os = "linux"))]
fn mdns_names(_ips: &[IpAddr], _wait: Duration) -> BTreeMap<IpAddr, String> {
    BTreeMap::new()
}

/// A locally administered address (bit 1 of the first byte) is a private
/// Wi-Fi address used by phones and tablets.
fn locally_administered(mac: &str) -> bool {
    mac.split(':')
        .next()
        .and_then(|p| u8::from_str_radix(p, 16).ok())
        .map(|b| b & 0x02 != 0)
        .unwrap_or(false)
}

fn oui_prefix(mac: &str) -> Option<String> {
    let parts: Vec<&str> = mac.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    Some(format!(
        "{}-{}-{}",
        parts[0].to_uppercase(),
        parts[1].to_uppercase(),
        parts[2].to_uppercase()
    ))
}

#[cfg(target_os = "linux")]
fn parse_oui_line(line: &str) -> Option<(String, String)> {
    let prefix = line.get(..8)?;
    let shape_ok = prefix.as_bytes().iter().enumerate().all(|(i, b)| {
        if i == 2 || i == 5 {
            *b == b'-'
        } else {
            b.is_ascii_hexdigit()
        }
    });
    if !shape_ok {
        return None;
    }
    let rest = line.get(8..)?.trim_start().strip_prefix("(hex)")?;
    let vendor = rest.trim();
    if vendor.is_empty() {
        None
    } else {
        Some((prefix.to_ascii_uppercase(), vendor.to_string()))
    }
}

#[cfg(target_os = "linux")]
fn oui_lookup(macs: &[String]) -> BTreeMap<String, String> {
    let wanted: Vec<String> = macs
        .iter()
        .filter(|m| !locally_administered(m))
        .filter_map(|m| oui_prefix(m))
        .collect();
    let mut found = BTreeMap::new();
    if wanted.is_empty() {
        return found;
    }
    for path in [
        "/usr/share/hwdata/oui.txt",
        "/usr/share/ieee-data/oui.txt",
        "/var/lib/ieee-data/oui.txt",
    ] {
        let Ok(file) = std::fs::File::open(path) else {
            continue;
        };
        use std::io::{BufRead, BufReader};
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if let Some((prefix, vendor)) = parse_oui_line(&line) {
                if wanted.contains(&prefix) {
                    found.insert(prefix, vendor);
                    if found.len() >= wanted.len() {
                        break;
                    }
                }
            }
        }
        break;
    }
    found
}

fn vendor_of(mac: &str, lookup: &BTreeMap<String, String>) -> Option<String> {
    if locally_administered(mac) {
        return None;
    }
    let prefix = oui_prefix(mac)?;
    lookup.get(&prefix).cloned()
}

fn port_open(ip: IpAddr, port: u16, wait: Duration) -> bool {
    let addr = SocketAddr::new(ip, port);
    TcpStream::connect_timeout(&addr, wait).is_ok()
}

/// Check ssh, WinRM and SMB at the same time so a host that drops packets
/// costs one short wait, not three.
fn admin_ports(ip: IpAddr) -> (bool, bool, bool) {
    let wait = Duration::from_millis(150);
    std::thread::scope(|scope| {
        let ssh = scope.spawn(move || port_open(ip, 22, wait));
        let winrm = scope.spawn(move || port_open(ip, 5985, wait));
        let smb = scope.spawn(move || port_open(ip, 445, wait));
        (
            ssh.join().unwrap_or(false),
            winrm.join().unwrap_or(false),
            smb.join().unwrap_or(false),
        )
    })
}

fn pc_from_here(
    ip: IpAddr,
    here: &Here,
    mac: Option<String>,
    vendor: Option<String>,
    ports: Option<(bool, bool, bool)>,
) -> Pc {
    let (ssh, winrm, smb) = ports.unwrap_or_else(|| admin_ports(ip));
    Pc {
        name: here.name.clone(),
        ip: ip.to_string(),
        os: here.os.clone(),
        version: Some(here.version.clone()),
        port: here.port,
        fingerprint: Some(here.fingerprint.clone()),
        installed: true,
        mouse_active: here.mouse_active,
        handoff_active: here.handoff_active,
        ssh,
        winrm,
        smb,
        kind: "pc".into(),
        vendor,
        mac,
    }
}

fn empty_lan_pc(ip: IpAddr) -> Pc {
    Pc {
        name: String::new(),
        ip: ip.to_string(),
        os: "unknown".into(),
        version: None,
        port: crate::handoff::DEFAULT_OFFER_PORT,
        fingerprint: None,
        installed: false,
        mouse_active: false,
        handoff_active: false,
        ssh: false,
        winrm: false,
        smb: false,
        kind: "device".into(),
        vendor: None,
        mac: None,
    }
}

/// Classify a LAN device from its mDNS name, maker, private Wi-Fi address and
/// open admin channels. Installed Lan Mouse PCs are always "pc".
pub(crate) fn classify_lan_kind(
    name: &str,
    vendor: Option<&str>,
    mac: Option<&str>,
    admin: bool,
    installed: bool,
) -> &'static str {
    if installed {
        return "pc";
    }
    let n = name.to_lowercase();
    let v = vendor.unwrap_or("").to_lowercase();
    let local_mac = mac.map(locally_administered).unwrap_or(false);
    let tablet = n.contains("ipad")
        || n.contains("tablet")
        || n.contains(" tab")
        || n.contains("tab-")
        || n.ends_with("-tab");
    let computer = ["macbook", "imac", "desktop", "laptop", "windows", "linux"]
        .iter()
        .any(|k| n.contains(k));
    let phone_name = [
        "iphone", "android", "galaxy", "pixel", "oneplus", "redmi", "xiaomi", "huawei", "honor",
        "moto", "phone",
    ]
    .iter()
    .any(|k| n.contains(k));
    let phone_vendor = [
        "apple",
        "samsung",
        "xiaomi",
        "oneplus",
        "oppo",
        "vivo",
        "huawei",
        "honor",
        "motorola",
        "nothing technology",
        "sony mobile",
        "realme",
        "google",
        "hmd global",
        "meizu",
        "zte",
        "tcl communication",
        "mobile",
        "cellular",
        "phone",
    ]
    .iter()
    .any(|k| v.contains(k));
    if tablet {
        "tablet"
    } else if computer {
        "computer"
    } else if phone_name || (!admin && (local_mac || phone_vendor)) {
        "phone"
    } else if admin {
        "computer"
    } else {
        "device"
    }
}

fn device_os(kind: &str, name: &str, vendor: Option<&str>) -> String {
    if !matches!(kind, "phone" | "tablet") {
        return "unknown".to_string();
    }
    let n = name.to_lowercase();
    let v = vendor.unwrap_or("").to_lowercase();
    if n.contains("iphone") || n.contains("ipad") || v.contains("apple") {
        "ios".to_string()
    } else if !v.is_empty()
        || [
            "android", "galaxy", "pixel", "oneplus", "redmi", "xiaomi", "huawei", "honor", "moto",
        ]
        .iter()
        .any(|k| n.contains(k))
    {
        "android".to_string()
    } else {
        "unknown".to_string()
    }
}

fn lan_pc(
    ip: IpAddr,
    name: String,
    mac: Option<String>,
    vendor: Option<String>,
    ports: Option<(bool, bool, bool)>,
) -> Pc {
    let mut pc = empty_lan_pc(ip);
    pc.name = name;
    pc.mac = mac.clone();
    pc.vendor = vendor;
    let local_mac = mac.as_deref().map(locally_administered).unwrap_or(false);
    if let Some((ssh, winrm, smb)) = ports {
        pc.ssh = ssh;
        pc.winrm = winrm;
        pc.smb = smb;
    } else if !local_mac {
        let (ssh, winrm, smb) = admin_ports(ip);
        pc.ssh = ssh;
        pc.winrm = winrm;
        pc.smb = smb;
    }
    let admin = pc.ssh || pc.winrm || pc.smb;
    let kind = classify_lan_kind(
        &pc.name,
        pc.vendor.as_deref(),
        pc.mac.as_deref(),
        admin,
        false,
    );
    pc.kind = kind.into();
    pc.os = device_os(kind, &pc.name, pc.vendor.as_deref());
    pc
}

fn kind_rank(kind: &str) -> u8 {
    match kind {
        "pc" => 0,
        "computer" => 1,
        "device" => 2,
        "tablet" => 3,
        "phone" => 4,
        _ => 5,
    }
}

/// Discover PCs, phones and other devices on the LAN. `extra` is added to the
/// known neighbors (for example configured clients) so direct probes reach
/// them too. The ARP sweep, Lan Mouse probe and mDNS lookups run at the same
/// time, so a normal scan finishes in about half a second.
pub fn discover(port: u16, timeout: Duration, extra: &[IpAddr]) -> DiscoverReport {
    let own = local_ip();
    let gateway = default_gateway();
    let mut known = neighbors();
    for ip in extra {
        if !known.contains(ip) {
            known.push(*ip);
        }
    }
    let initial_quiet: Vec<IpAddr> = known
        .iter()
        .copied()
        .filter(|ip| Some(*ip) != own && Some(*ip) != gateway)
        .collect();
    let already_queried = initial_quiet.clone();
    let mdns = std::thread::spawn(move || mdns_names(&initial_quiet, Duration::from_millis(450)));
    #[cfg(target_os = "linux")]
    let sweep = std::thread::spawn(|| arp_sweep(Duration::from_millis(350)));
    let replies = probe(port, &known, timeout);
    let mut macs = neighbor_macs();
    #[cfg(target_os = "linux")]
    if let Ok(swept) = sweep.join() {
        macs.extend(swept);
    }
    let mut candidates: Vec<IpAddr> = macs.keys().copied().collect();
    for ip in &known {
        if !candidates.contains(ip) {
            candidates.push(*ip);
        }
    }
    candidates.retain(|ip| Some(*ip) != own && Some(*ip) != gateway);
    let replied: Vec<IpAddr> = replies.iter().map(|(ip, _)| *ip).collect();
    let quiet: Vec<IpAddr> = candidates
        .iter()
        .copied()
        .filter(|ip| !replied.contains(ip))
        .collect();
    let mut names = mdns.join().unwrap_or_default();
    let missing: Vec<IpAddr> = quiet
        .iter()
        .copied()
        .filter(|ip| !already_queried.contains(ip) && !names.contains_key(ip))
        .collect();
    if !missing.is_empty() {
        names.extend(mdns_names(&missing, Duration::from_millis(300)));
    }
    let mac_list: Vec<String> = macs.values().cloned().collect();
    #[cfg(target_os = "linux")]
    let vendors = oui_lookup(&mac_list);
    #[cfg(not(target_os = "linux"))]
    let vendors: BTreeMap<String, String> = BTreeMap::new();

    // Check ssh/WinRM/SMB for every non-mobile device at the same time.
    let mut probe_ips: Vec<IpAddr> = replies
        .iter()
        .map(|(ip, _)| *ip)
        .filter(|ip| Some(*ip) != own && Some(*ip) != gateway)
        .collect();
    for ip in &candidates {
        let local_mac = macs
            .get(ip)
            .map(|m| locally_administered(m))
            .unwrap_or(false);
        if !local_mac && !probe_ips.contains(ip) {
            probe_ips.push(*ip);
        }
    }
    let mut ports: BTreeMap<IpAddr, (bool, bool, bool)> = BTreeMap::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = probe_ips
            .iter()
            .map(|ip| {
                let ip = *ip;
                scope.spawn(move || (ip, admin_ports(ip)))
            })
            .collect();
        for handle in handles {
            if let Ok((ip, open)) = handle.join() {
                ports.insert(ip, open);
            }
        }
    });

    let mut pcs: BTreeMap<IpAddr, Pc> = BTreeMap::new();
    for (ip, here) in &replies {
        if Some(*ip) == own || Some(*ip) == gateway {
            continue;
        }
        let mac = macs.get(ip).cloned();
        let vendor = mac.as_deref().and_then(|m| vendor_of(m, &vendors));
        pcs.insert(
            *ip,
            pc_from_here(*ip, here, mac, vendor, ports.get(ip).copied()),
        );
    }
    for ip in &candidates {
        if pcs.contains_key(ip) {
            continue;
        }
        let mac = macs.get(ip).cloned();
        let vendor = mac.as_deref().and_then(|m| vendor_of(m, &vendors));
        let name = names.get(ip).cloned().unwrap_or_default();
        pcs.insert(*ip, lan_pc(*ip, name, mac, vendor, ports.get(ip).copied()));
    }
    let mut pcs: Vec<Pc> = pcs.into_values().collect();
    pcs.sort_by(|a, b| {
        b.installed
            .cmp(&a.installed)
            .then_with(|| kind_rank(&a.kind).cmp(&kind_rank(&b.kind)))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.ip.cmp(&b.ip))
    });
    DiscoverReport {
        schema: SCHEMA,
        host: handoff::local_name(),
        pcs,
    }
}

/// Find one PC by LAN IP, or by host name from a discovery reply, neighbor
/// list or configured clients.
pub fn find_pc(config: &Config, target: &str, port: u16, timeout: Duration) -> Option<Pc> {
    let target = target.trim();
    let extra: Vec<IpAddr> = config
        .clients()
        .into_iter()
        .flat_map(|c| c.ips.into_iter())
        .collect();
    let report = discover(port, timeout, &extra);
    if let Some(pc) = report.pcs.iter().find(|p| p.ip == target) {
        return Some(pc.clone());
    }
    if let Some(pc) = report
        .pcs
        .iter()
        .find(|p| !p.name.is_empty() && p.name.eq_ignore_ascii_case(target))
    {
        return Some(pc.clone());
    }
    // configured client hostname with a fixed IP
    for c in config.clients() {
        if c.hostname
            .as_deref()
            .map(|h| h.eq_ignore_ascii_case(target))
            .unwrap_or(false)
        {
            if let Some(ip) = c.ips.iter().copied().next() {
                if let Some(pc) = report.pcs.iter().find(|p| p.ip == ip.to_string()) {
                    return Some(pc.clone());
                }
                let mut pc = empty_lan_pc(ip);
                pc.port = c.port;
                return Some(pc);
            }
        }
    }
    // last chance: the target is an IP that was not in the neighbor table
    if let Ok(ip) = target.parse::<IpAddr>() {
        let mut pc = empty_lan_pc(ip);
        for (rip, here) in probe(port, &[ip], timeout.min(Duration::from_millis(600))) {
            if rip == ip {
                pc = pc_from_here(rip, &here, None, None, None);
            }
        }
        return Some(pc);
    }
    None
}

pub fn run(config: &Config, args: DiscoverArgs) -> Result<(), String> {
    let timeout = Duration::from_millis(args.timeout_ms.max(100));
    let extra: Vec<IpAddr> = config
        .clients()
        .into_iter()
        .flat_map(|c| c.ips.into_iter())
        .collect();
    let port = handoff::load_config(config).offer_port;
    let report = discover(port, timeout, &extra);
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
    } else {
        println!("Lan Mouse discovery on {} (udp {port})", report.host);
        if report.pcs.is_empty() {
            println!("  no other PC found");
        }
        for pc in &report.pcs {
            let is_mobile = matches!(pc.kind.as_str(), "phone" | "tablet");
            let state = if pc.installed {
                match (pc.mouse_active, pc.handoff_active) {
                    (true, true) => "installed, running",
                    (true, false) => "installed, handoff stopped",
                    (false, true) => "installed, mouse stopped",
                    (false, false) => "installed, stopped",
                }
            } else {
                match pc.kind.as_str() {
                    "phone" => "phone on Wi-Fi",
                    "tablet" => "tablet on Wi-Fi",
                    "device" => "LAN device",
                    _ => "not installed",
                }
            };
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
            let access = if channels.is_empty() {
                if is_mobile {
                    "no setup needed".to_string()
                } else {
                    "no admin channel".to_string()
                }
            } else {
                channels.join("/")
            };
            let os = if pc.installed || pc.os != "unknown" {
                pc.os.as_str()
            } else {
                "-"
            };
            let name = if !pc.name.is_empty() {
                pc.name.as_str()
            } else if pc.kind == "phone" {
                "Phone"
            } else if pc.kind == "tablet" {
                "Tablet"
            } else {
                "-"
            };
            println!(
                "  {}  {}  {}  {}  {}  {}",
                name,
                pc.ip,
                os,
                pc.version.as_deref().unwrap_or("-"),
                state,
                access,
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_and_reply_parse_roundtrip() {
        let p = Probe {
            magic: PROBE_MAGIC.into(),
            name: "pc-a".into(),
        };
        let bytes = serde_json::to_vec(&p).unwrap();
        let back: Probe = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back.magic, PROBE_MAGIC);
        assert_eq!(back.name, "pc-a");

        let h = Here {
            magic: REPLY_MAGIC.into(),
            name: "pc-b".into(),
            os: "linux".into(),
            version: "0.11.0".into(),
            port: 4243,
            fingerprint: "aa:bb".into(),
            mouse_active: true,
            handoff_active: true,
        };
        let bytes = serde_json::to_vec(&h).unwrap();
        let back: Here = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back.magic, REPLY_MAGIC);
        assert_eq!(back.fingerprint, "aa:bb");
        assert_eq!(back.port, 4243);
    }

    #[test]
    fn unknown_packet_is_not_a_probe() {
        let offer = br#"{"magic":"lm-handoff-1","port":4243}"#;
        assert!(serde_json::from_slice::<Probe>(offer).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn default_gateway_picks_lowest_metric() {
        let text = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\nwlp4s0\t00000000\t0100000A\t0003\t0\t0\t600\t00000000\neth0\t00000000\t0900000A\t0003\t0\t0\t100\t00000000\n";
        assert_eq!(
            parse_default_gateway(text),
            Some("10.0.0.9".parse().unwrap())
        );
    }

    #[test]
    fn reply_has_no_private_fields() {
        let h = Here {
            magic: REPLY_MAGIC.into(),
            name: "pc".into(),
            os: "linux".into(),
            version: "0.11.0".into(),
            port: 4243,
            fingerprint: "aa:bb".into(),
            mouse_active: true,
            handoff_active: true,
        };
        let v = serde_json::to_value(&h).unwrap();
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 8);
        assert!(!v.to_string().to_lowercase().contains("secret"));
        assert!(!v.to_string().to_lowercase().contains("password"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn neigh_parse_keeps_only_resolved_ipv4() {
        let text = "10.0.0.149 dev wlp4s0 lladdr 7a:68:80:dc:1e:17 REACHABLE\n\
10.0.0.8 dev wlp4s0 FAILED\n\
10.0.0.238 dev wlp4s0 INCOMPLETE\n\
fe80::1 dev wlp4s0 lladdr 60:cf:84:a9:fa:a0 REACHABLE\n\
10.0.0.232 dev wlp4s0 lladdr A8:59:5F:58:E8:14 DELAY\n";
        let map = parse_neigh(text);
        assert_eq!(map.len(), 2);
        assert_eq!(
            map.get(&"10.0.0.149".parse::<IpAddr>().unwrap())
                .map(String::as_str),
            Some("7a:68:80:dc:1e:17")
        );
        assert_eq!(
            map.get(&"10.0.0.232".parse::<IpAddr>().unwrap())
                .map(String::as_str),
            Some("a8:59:5f:58:e8:14")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn local_network_and_sweep_hosts_cover_subnet() {
        let text = "3: wlp4s0    inet 10.0.0.157/24 brd 10.0.0.255 scope global dynamic noprefixroute wlp4s0\n";
        assert_eq!(
            parse_local_network(text),
            Some(("10.0.0.157".parse().unwrap(), 24))
        );
        let hosts = sweep_hosts("10.0.0.157".parse().unwrap(), 24);
        assert_eq!(hosts.len(), 253);
        assert!(hosts.contains(&"10.0.0.1".parse().unwrap()));
        assert!(hosts.contains(&"10.0.0.254".parse().unwrap()));
        assert!(!hosts.contains(&"10.0.0.157".parse().unwrap()));
        let small = sweep_hosts("192.168.1.10".parse().unwrap(), 29);
        assert!(small.contains(&"192.168.1.14".parse().unwrap()));
        assert!(!small.contains(&"192.168.1.15".parse().unwrap()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn oui_line_reads_vendor() {
        let line = "D8-80-83   (hex)\t\tCLOUD NETWORK TECHNOLOGY SINGAPORE PTE. LTD.";
        assert_eq!(
            parse_oui_line(line),
            Some((
                "D8-80-83".to_string(),
                "CLOUD NETWORK TECHNOLOGY SINGAPORE PTE. LTD.".to_string()
            ))
        );
        assert_eq!(parse_oui_line("D88083     (base 16)\t\tSame vendor"), None);
        assert_eq!(parse_oui_line("   (hex)\t\tNo prefix"), None);
    }

    #[test]
    fn private_and_vendor_macs_classify_devices() {
        assert!(locally_administered("7a:68:80:dc:1e:17"));
        assert!(!locally_administered("d8:80:83:a4:fa:5b"));
        assert_eq!(
            clean_mdns_name("Android_BJ6M01SD.local."),
            Some("Android BJ6M01SD".to_string())
        );
        assert_eq!(
            clean_mdns_name("Johns-iPhone.local"),
            Some("Johns-iPhone".to_string())
        );
        assert_eq!(
            classify_lan_kind(
                "Android_BJ6M01SD",
                None,
                Some("7a:68:80:dc:1e:17"),
                false,
                false
            ),
            "phone"
        );
        assert_eq!(
            classify_lan_kind(
                "Johns-iPhone",
                Some("Apple, Inc."),
                Some("a8:59:5f:58:e8:14"),
                false,
                false
            ),
            "phone"
        );
        assert_eq!(
            classify_lan_kind(
                "Johns-MacBook",
                Some("Apple, Inc."),
                Some("a8:59:5f:58:e8:14"),
                true,
                false
            ),
            "computer"
        );
        assert_eq!(
            classify_lan_kind(
                "",
                Some("CLOUD NETWORK TECHNOLOGY SINGAPORE PTE. LTD."),
                Some("d8:80:83:a4:fa:5b"),
                false,
                false
            ),
            "device"
        );
        assert_eq!(
            classify_lan_kind(
                "",
                Some("Intel Corporate"),
                Some("a8:59:5f:58:e8:14"),
                true,
                false
            ),
            "computer"
        );
        assert_eq!(
            classify_lan_kind(
                "Galaxy Tab S9",
                Some("Samsung Electronics Co.,Ltd"),
                Some("a8:59:5f:58:e8:14"),
                false,
                false
            ),
            "tablet"
        );
        assert_eq!(
            classify_lan_kind(
                "win-pc",
                Some("ASUSTek COMPUTER INC."),
                Some("60:cf:84:a9:fa:a0"),
                true,
                true
            ),
            "pc"
        );
        assert_eq!(device_os("phone", "Android_BJ6M01SD", None), "android");
        assert_eq!(
            device_os("phone", "Johns-iPhone", Some("Apple, Inc.")),
            "ios"
        );
        assert_eq!(device_os("phone", "", None), "unknown");
        assert_eq!(
            device_os("phone", "", Some("Samsung Electronics Co.,Ltd")),
            "android"
        );
    }
}
