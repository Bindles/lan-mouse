//! LAN discovery for Wake-on-LAN in the Command Center Power panel.
//!
//! Reads the local ARP table first. When it has no usable PCs, sends a short
//! UDP sweep plus a subnet broadcast and reads the ARP table again. Only
//! IPv4 hosts on this PC's own subnet are kept; loopback, this PC and other
//! subnets are skipped. Host names come from `/etc/hosts` and, on Linux,
//! from Avahi when it is installed. A scan takes about a second and checks a
//! cancel flag between steps, so the user can stop it.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(any(target_os = "linux", windows))]
use std::process::Command;

use crate::power::{format_mac, parse_mac};

/// One resolved row from the ARP/neighbor table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArpEntry {
    pub ip: String,
    pub mac: String,
}

/// A PC found on the local LAN, shown in the Power panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscoveredPc {
    pub ip: String,
    /// Lower-case `aa:bb:cc:dd:ee:ff`, or empty when no MAC was found.
    pub mac: String,
    /// Host name when known, else empty.
    pub hostname: String,
}

impl DiscoveredPc {
    /// True when the device has a valid MAC address for Wake-on-LAN.
    pub fn can_wake(&self) -> bool {
        normalize_mac(&self.mac).is_some()
    }

    /// Short badge text in plain words.
    pub fn wake_label(&self) -> &'static str {
        if self.can_wake() {
            "Can be woken"
        } else {
            "Cannot be woken"
        }
    }

    /// Plain explanation of whether a wake packet can reach this device.
    pub fn wake_summary(&self) -> &'static str {
        if self.can_wake() {
            "Can be woken: MAC address found."
        } else {
            "Cannot be woken: no MAC address found."
        }
    }

    /// Name shown in the row: host name when known, else `PC at <ip>`.
    pub fn display_name(&self) -> String {
        let host = self.hostname.trim();
        if host.is_empty() {
            format!("PC at {}", self.ip)
        } else {
            host.to_string()
        }
    }
}

/// Local IPv4 address and subnet prefix, for example `10.0.0.157/24`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalNet {
    pub ip: Ipv4Addr,
    pub prefix: u8,
}

/// Result of one LAN scan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanOutcome {
    pub devices: Vec<DiscoveredPc>,
    /// True when the user stopped the scan. Partial results are dropped.
    pub cancelled: bool,
    /// True when the ARP table had no PCs and a UDP sweep was sent.
    pub did_scan: bool,
}

/// Normalize a MAC address and reject all-zero and broadcast values.
pub fn normalize_mac(text: &str) -> Option<String> {
    let octets = parse_mac(text)?;
    if octets.iter().all(|b| *b == 0) || octets.iter().all(|b| *b == 0xff) {
        return None;
    }
    Some(format_mac(&octets))
}

fn usable_host(v4: Ipv4Addr) -> bool {
    !v4.is_loopback()
        && !v4.is_unspecified()
        && !v4.is_multicast()
        && !v4.is_broadcast()
        && !v4.is_link_local()
}

/// True when `ip` is a real host address inside the subnet `local/prefix`.
/// Network and broadcast addresses do not count.
pub fn same_subnet(ip: Ipv4Addr, local: Ipv4Addr, prefix: u8) -> bool {
    if prefix == 0 || prefix > 32 {
        return false;
    }
    let mask = if prefix == 32 {
        u32::MAX
    } else {
        u32::MAX << (32 - prefix)
    };
    let base = u32::from(local) & mask;
    let broadcast = base | !mask;
    let n = u32::from(ip);
    n > base && n < broadcast
}

/// Parse `ip -4 neigh show` lines. Rows without `lladdr` (FAILED, INCOMPLETE)
/// are left out.
pub fn parse_ip_neigh(text: &str) -> Vec<ArpEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 2 {
            continue;
        }
        let Ok(ip) = fields[0].parse::<IpAddr>() else {
            continue;
        };
        let IpAddr::V4(v4) = ip else {
            continue;
        };
        let Some(pos) = fields.iter().position(|f| *f == "lladdr") else {
            continue;
        };
        let Some(mac) = fields.get(pos + 1).and_then(|m| normalize_mac(m)) else {
            continue;
        };
        out.push(ArpEntry {
            ip: v4.to_string(),
            mac,
        });
    }
    out
}

/// Parse `/proc/net/arp`. Only complete entries (flag `0x2`) are kept.
pub fn parse_proc_arp(text: &str) -> Vec<ArpEntry> {
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 4 {
            continue;
        }
        let Ok(ip) = fields[0].parse::<IpAddr>() else {
            continue;
        };
        let IpAddr::V4(v4) = ip else {
            continue;
        };
        let flags = u32::from_str_radix(
            fields[2].trim_start_matches("0x").trim_start_matches("0X"),
            16,
        )
        .unwrap_or(0);
        if flags & 0x2 == 0 {
            continue;
        }
        let Some(mac) = normalize_mac(fields[3]) else {
            continue;
        };
        out.push(ArpEntry {
            ip: v4.to_string(),
            mac,
        });
    }
    out
}

/// Parse Windows `arp -a` output. Interface header lines are skipped.
pub fn parse_windows_arp(text: &str) -> Vec<ArpEntry> {
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 2 {
            continue;
        }
        let Ok(ip) = fields[0].parse::<IpAddr>() else {
            continue;
        };
        let IpAddr::V4(v4) = ip else {
            continue;
        };
        let mac = fields[1].replace('-', ":");
        let Some(mac) = normalize_mac(&mac) else {
            continue;
        };
        out.push(ArpEntry {
            ip: v4.to_string(),
            mac,
        });
    }
    out
}

/// Parse `ip -4 -o addr show scope global` into local IPv4 subnets.
pub fn parse_local_nets(text: &str) -> Vec<LocalNet> {
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some(pos) = fields.iter().position(|f| *f == "inet") else {
            continue;
        };
        let Some(cidr) = fields.get(pos + 1) else {
            continue;
        };
        let Some((ip, prefix)) = cidr.split_once('/') else {
            continue;
        };
        let (Ok(ip), Ok(prefix)) = (ip.parse::<Ipv4Addr>(), prefix.parse::<u8>()) else {
            continue;
        };
        if ip.is_loopback() || prefix == 0 || prefix > 32 {
            continue;
        }
        out.push(LocalNet { ip, prefix });
    }
    out
}

/// Look up the MAC address for one IP in parsed ARP entries.
pub fn mac_lookup(entries: &[ArpEntry], ip: &str) -> Option<String> {
    let ip = ip.trim();
    entries
        .iter()
        .find(|e| e.ip.trim() == ip)
        .and_then(|e| normalize_mac(&e.mac))
}

/// Fill missing MAC addresses from parsed ARP entries.
pub fn attach_macs(devices: &mut [DiscoveredPc], entries: &[ArpEntry]) {
    for dev in devices {
        if !dev.can_wake() {
            if let Some(mac) = mac_lookup(entries, &dev.ip) {
                dev.mac = mac;
            }
        }
    }
}

/// Keep only real PCs on this PC's subnets, add MACs, and sort by IP.
/// Loopback, this PC, broadcast and other subnets are skipped.
pub fn filter_candidates(entries: &[ArpEntry], locals: &[LocalNet]) -> Vec<DiscoveredPc> {
    let mut by_ip: BTreeMap<Ipv4Addr, DiscoveredPc> = BTreeMap::new();
    for entry in entries {
        let Ok(ip) = entry.ip.trim().parse::<IpAddr>() else {
            continue;
        };
        let IpAddr::V4(v4) = ip else {
            continue;
        };
        if !usable_host(v4) {
            continue;
        }
        if locals.iter().any(|local| local.ip == v4) {
            continue;
        }
        if !locals
            .iter()
            .any(|local| same_subnet(v4, local.ip, local.prefix))
        {
            continue;
        }
        let mac = normalize_mac(&entry.mac).unwrap_or_default();
        by_ip
            .entry(v4)
            .and_modify(|old| {
                if !old.can_wake() && normalize_mac(&mac).is_some() {
                    old.mac = mac.clone();
                }
            })
            .or_insert_with(|| DiscoveredPc {
                ip: v4.to_string(),
                mac,
                hostname: String::new(),
            });
    }
    by_ip.into_values().collect()
}

/// Parse `/etc/hosts` into IP -> first host name.
pub fn parse_hosts_file(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        let mut fields = line.split_whitespace();
        let Some(ip) = fields.next() else {
            continue;
        };
        let Ok(ip) = ip.parse::<Ipv4Addr>() else {
            continue;
        };
        let Some(host) = fields.next() else {
            continue;
        };
        let Some(host) = clean_hostname(host) else {
            continue;
        };
        if host.eq_ignore_ascii_case("localhost") {
            continue;
        }
        out.entry(ip.to_string()).or_insert(host);
    }
    out
}

/// Strip a trailing dot and `.local` suffix, and turn `_` into spaces.
pub fn clean_hostname(raw: &str) -> Option<String> {
    let host = raw.trim().trim_end_matches('.');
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

/// Parse one `avahi-resolve -a <ip>` reply line: `<ip> <name>.local`.
pub fn parse_avahi_reply(text: &str) -> Option<String> {
    let line = text.lines().next()?;
    let mut fields = line.split_whitespace();
    let ip: IpAddr = fields.next()?.parse().ok()?;
    if !ip.is_ipv4() {
        return None;
    }
    let host = fields.next()?;
    clean_hostname(host)
}

#[cfg(target_os = "linux")]
fn local_nets_from_system() -> Vec<LocalNet> {
    let Ok(out) = Command::new("ip")
        .args(["-4", "-o", "addr", "show", "scope", "global"])
        .output()
    else {
        return Vec::new();
    };
    if out.status.success() {
        parse_local_nets(&String::from_utf8_lossy(&out.stdout))
    } else {
        Vec::new()
    }
}

fn primary_net_fallback() -> Option<LocalNet> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("10.255.255.255:1").ok()?;
    let IpAddr::V4(ip) = sock.local_addr().ok()?.ip() else {
        return None;
    };
    if !usable_host(ip) {
        return None;
    }
    Some(LocalNet { ip, prefix: 24 })
}

/// Local IPv4 subnets for this PC. Falls back to the primary IP with /24.
#[cfg(target_os = "linux")]
pub fn local_networks() -> Vec<LocalNet> {
    let nets = local_nets_from_system();
    if nets.is_empty() {
        primary_net_fallback().into_iter().collect()
    } else {
        nets
    }
}

#[cfg(not(target_os = "linux"))]
pub fn local_networks() -> Vec<LocalNet> {
    primary_net_fallback().into_iter().collect()
}

fn dedupe_entries(entries: Vec<ArpEntry>) -> Vec<ArpEntry> {
    let mut by_ip: BTreeMap<Ipv4Addr, ArpEntry> = BTreeMap::new();
    for entry in entries {
        let Ok(IpAddr::V4(v4)) = entry.ip.parse::<IpAddr>() else {
            continue;
        };
        let entry = ArpEntry {
            ip: v4.to_string(),
            mac: match normalize_mac(&entry.mac) {
                Some(mac) => mac,
                None => continue,
            },
        };
        by_ip.entry(v4).or_insert(entry);
    }
    by_ip.into_values().collect()
}

/// Read the local ARP/neighbor table. Linux tries `ip neigh` first, then
/// `/proc/net/arp`.
#[cfg(target_os = "linux")]
pub fn read_arp_table() -> Vec<ArpEntry> {
    let mut entries = Vec::new();
    if let Ok(out) = Command::new("ip").args(["-4", "neigh", "show"]).output() {
        if out.status.success() {
            entries.extend(parse_ip_neigh(&String::from_utf8_lossy(&out.stdout)));
        }
    }
    if entries.is_empty() {
        if let Ok(text) = std::fs::read_to_string("/proc/net/arp") {
            entries.extend(parse_proc_arp(&text));
        }
    }
    dedupe_entries(entries)
}

/// Read the ARP table on Windows with `arp -a`.
#[cfg(windows)]
pub fn read_arp_table() -> Vec<ArpEntry> {
    match Command::new("arp").arg("-a").output() {
        Ok(out) if out.status.success() => {
            dedupe_entries(parse_windows_arp(&String::from_utf8_lossy(&out.stdout)))
        }
        _ => Vec::new(),
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn read_arp_table() -> Vec<ArpEntry> {
    Vec::new()
}

fn sleep_cancelable(wait: Duration, cancel: &AtomicBool) -> bool {
    let deadline = Instant::now() + wait;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return true;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(left.min(Duration::from_millis(25)));
    }
    false
}

/// Send a small UDP packet to the subnet broadcast and to each host in a
/// /24 around the local IP to wake the ARP table, then wait briefly.
#[cfg(target_os = "linux")]
fn wake_arp_table(locals: &[LocalNet], cancel: &AtomicBool) -> bool {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return false;
    };
    let _ = sock.set_broadcast(true);
    let payload = [0u8; 1];
    for local in locals {
        let Some((_, broadcast)) = subnet_bounds(local.ip, local.prefix) else {
            continue;
        };
        let _ = sock.send_to(&payload, SocketAddr::from((Ipv4Addr::from(broadcast), 9)));
        let prefix = local.prefix.max(24);
        let mask = u32::MAX << (32 - prefix);
        let sweep_base = u32::from(local.ip) & mask;
        let count = 1u32 << (32 - prefix);
        for host in 1..count.saturating_sub(1) {
            if cancel.load(Ordering::Relaxed) {
                return true;
            }
            let ip = Ipv4Addr::from(sweep_base + host);
            if ip == local.ip {
                continue;
            }
            let _ = sock.send_to(&payload, SocketAddr::new(IpAddr::V4(ip), 9));
        }
    }
    sleep_cancelable(Duration::from_millis(350), cancel)
}

#[cfg(not(target_os = "linux"))]
fn wake_arp_table(_locals: &[LocalNet], _cancel: &AtomicBool) -> bool {
    false
}

fn subnet_bounds(ip: Ipv4Addr, prefix: u8) -> Option<(u32, u32)> {
    if prefix == 0 || prefix > 32 {
        return None;
    }
    let mask = if prefix == 32 {
        u32::MAX
    } else {
        u32::MAX << (32 - prefix)
    };
    let base = u32::from(ip) & mask;
    Some((base, base | !mask))
}

#[cfg(target_os = "linux")]
fn avahi_name(ip: &str, wait: Duration, cancel: &AtomicBool) -> Option<String> {
    use std::process::Stdio;

    let mut child = Command::new("avahi-resolve")
        .args(["-a", ip])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + wait;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(15));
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
    parse_avahi_reply(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(target_os = "linux")]
fn avahi_names(ips: &[String], wait: Duration, cancel: &AtomicBool) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = ips
            .iter()
            .take(32)
            .map(|ip| {
                let ip = ip.clone();
                scope.spawn(move || {
                    if cancel.load(Ordering::Relaxed) {
                        return (ip, None);
                    }
                    let name = avahi_name(&ip, wait, cancel);
                    (ip, name)
                })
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
fn avahi_names(_ips: &[String], _wait: Duration, _cancel: &AtomicBool) -> BTreeMap<String, String> {
    BTreeMap::new()
}

/// Scan this PC's LAN for PCs and their MAC addresses.
///
/// Reads the ARP table first. If that gives no PCs, sends one short UDP
/// sweep plus a subnet broadcast and reads the ARP table again. Host names
/// come from `/etc/hosts` and Avahi when present. `cancel` is checked often;
/// a cancelled scan returns `cancelled = true` and no devices.
pub fn scan_power_lan(cancel: &AtomicBool) -> ScanOutcome {
    if cancel.load(Ordering::Relaxed) {
        return ScanOutcome {
            cancelled: true,
            ..ScanOutcome::default()
        };
    }
    let locals = local_networks();
    let mut entries = read_arp_table();
    let mut devices = filter_candidates(&entries, &locals);
    let mut did_scan = false;
    if devices.is_empty() && !locals.is_empty() {
        did_scan = true;
        if wake_arp_table(&locals, cancel) || cancel.load(Ordering::Relaxed) {
            return ScanOutcome {
                cancelled: true,
                did_scan,
                ..ScanOutcome::default()
            };
        }
        entries = read_arp_table();
        devices = filter_candidates(&entries, &locals);
    }
    if cancel.load(Ordering::Relaxed) {
        return ScanOutcome {
            cancelled: true,
            did_scan,
            ..ScanOutcome::default()
        };
    }
    let hosts = std::fs::read_to_string("/etc/hosts")
        .map(|text| parse_hosts_file(&text))
        .unwrap_or_default();
    for dev in &mut devices {
        if let Some(name) = hosts.get(&dev.ip) {
            dev.hostname = name.clone();
        }
    }
    let missing: Vec<String> = devices
        .iter()
        .filter(|dev| dev.hostname.is_empty())
        .map(|dev| dev.ip.clone())
        .collect();
    if !missing.is_empty() {
        let names = avahi_names(&missing, Duration::from_millis(350), cancel);
        for dev in &mut devices {
            if dev.hostname.is_empty() {
                if let Some(name) = names.get(&dev.ip) {
                    dev.hostname = name.clone();
                }
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return ScanOutcome {
            cancelled: true,
            did_scan,
            ..ScanOutcome::default()
        };
    }
    devices.sort_by_key(|dev| {
        dev.ip
            .parse::<Ipv4Addr>()
            .map(u32::from)
            .unwrap_or(u32::MAX)
    });
    ScanOutcome {
        devices,
        cancelled: false,
        did_scan,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(ip: &str, mac: &str) -> ArpEntry {
        ArpEntry {
            ip: ip.into(),
            mac: mac.into(),
        }
    }

    fn local_10_0_0_157_slash_24() -> Vec<LocalNet> {
        vec![LocalNet {
            ip: "10.0.0.157".parse().unwrap(),
            prefix: 24,
        }]
    }

    #[test]
    fn ip_neigh_parse_keeps_only_resolved_macs() {
        let text = "10.0.0.149 dev wlp4s0 lladdr 7a:68:80:dc:1e:17 REACHABLE\n\
10.0.0.8 dev wlp4s0 FAILED\n\
10.0.0.238 dev wlp4s0 INCOMPLETE\n\
fe80::1 dev wlp4s0 lladdr 60:cf:84:a9:fa:a0 REACHABLE\n\
10.0.0.184 dev wlp4s0 lladdr 60:CF:84:A9:FA:A0 STALE\n\
10.0.0.232 dev wlp4s0 lladdr 00:00:00:00:00:00 STALE\n\
10.0.0.233 dev wlp4s0 lladdr ff:ff:ff:ff:ff:ff STALE\n";
        let entries = parse_ip_neigh(text);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0], entry("10.0.0.149", "7a:68:80:dc:1e:17"));
        assert_eq!(entries[1], entry("10.0.0.184", "60:cf:84:a9:fa:a0"));
    }

    #[test]
    fn proc_arp_and_windows_arp_tables_parse() {
        let proc = "IP address       HW type     Flags       HW address            Mask     Device\n\
10.0.0.184       0x1         0x2         60:cf:84:a9:fa:a0     *        wlp4s0\n\
10.0.0.9         0x1         0x0         00:00:00:00:00:00     *        wlp4s0\n\
10.0.0.168       0x1         0x2         d8:80:83:a4:fa:5b     *        wlp4s0\n";
        let entries = parse_proc_arp(proc);
        assert_eq!(
            entries,
            vec![
                entry("10.0.0.184", "60:cf:84:a9:fa:a0"),
                entry("10.0.0.168", "d8:80:83:a4:fa:5b"),
            ]
        );

        let windows = "Interface: 10.0.0.157 --- 0xd\n\
  Internet Address      Physical Address      Type\n\
  10.0.0.1              f8-5e-42-bd-49-68     dynamic\n\
  10.0.0.184            60-cf-84-a9-fa-a0     dynamic\n\
  10.0.0.255            ff-ff-ff-ff-ff-ff     static\n\
  224.0.0.22            01-00-5e-00-00-16     static\n";
        let entries = parse_windows_arp(windows);
        assert_eq!(
            entries,
            vec![
                entry("10.0.0.1", "f8:5e:42:bd:49:68"),
                entry("10.0.0.184", "60:cf:84:a9:fa:a0"),
                entry("224.0.0.22", "01:00:5e:00:00:16"),
            ]
        );
    }

    #[test]
    fn local_net_parse_reads_global_ipv4_only() {
        let text = "1: lo    inet 127.0.0.1/8 scope host lo\n\
3: wlp4s0    inet 10.0.0.157/24 brd 10.0.0.255 scope global dynamic noprefixroute wlp4s0\n\
4: docker0    inet 172.17.0.1/16 brd 172.17.255.255 scope global docker0\n";
        let nets = parse_local_nets(text);
        assert_eq!(
            nets,
            vec![
                LocalNet {
                    ip: "10.0.0.157".parse().unwrap(),
                    prefix: 24
                },
                LocalNet {
                    ip: "172.17.0.1".parse().unwrap(),
                    prefix: 16
                },
            ]
        );
    }

    #[test]
    fn filter_skips_loopback_this_pc_broadcast_and_other_subnets() {
        let locals = local_10_0_0_157_slash_24();
        let entries = vec![
            entry("127.0.0.1", "aa:bb:cc:dd:ee:01"),
            entry("10.0.0.157", "aa:bb:cc:dd:ee:02"),
            entry("10.0.0.255", "aa:bb:cc:dd:ee:03"),
            entry("10.0.0.0", "aa:bb:cc:dd:ee:04"),
            entry("192.168.1.20", "aa:bb:cc:dd:ee:05"),
            entry("172.17.0.2", "aa:bb:cc:dd:ee:06"),
            entry("10.0.0.184", "60:CF:84:A9:FA:A0"),
            entry("10.0.0.168", "d8-80-83-a4-fa-5b"),
            entry("10.0.0.149", "00:00:00:00:00:00"),
        ];
        let devices = filter_candidates(&entries, &locals);
        assert_eq!(
            devices,
            vec![
                DiscoveredPc {
                    ip: "10.0.0.149".into(),
                    mac: String::new(),
                    hostname: String::new(),
                },
                DiscoveredPc {
                    ip: "10.0.0.168".into(),
                    mac: "d8:80:83:a4:fa:5b".into(),
                    hostname: String::new(),
                },
                DiscoveredPc {
                    ip: "10.0.0.184".into(),
                    mac: "60:cf:84:a9:fa:a0".into(),
                    hostname: String::new(),
                },
            ]
        );
    }

    #[test]
    fn mac_lookup_finds_known_ip_and_reports_missing() {
        let entries = vec![
            entry("10.0.0.184", "60:CF:84:A9:FA:A0"),
            entry("10.0.0.168", "00:00:00:00:00:00"),
        ];
        assert_eq!(
            mac_lookup(&entries, "10.0.0.184").as_deref(),
            Some("60:cf:84:a9:fa:a0")
        );
        assert_eq!(mac_lookup(&entries, "10.0.0.168"), None);
        assert_eq!(mac_lookup(&entries, "10.0.0.99"), None);

        let mut devices = vec![
            DiscoveredPc {
                ip: "10.0.0.184".into(),
                ..DiscoveredPc::default()
            },
            DiscoveredPc {
                ip: "10.0.0.99".into(),
                ..DiscoveredPc::default()
            },
        ];
        attach_macs(&mut devices, &entries);
        assert_eq!(devices[0].mac, "60:cf:84:a9:fa:a0");
        assert!(devices[0].can_wake());
        assert_eq!(devices[1].mac, "");
        assert!(!devices[1].can_wake());
    }

    #[test]
    fn discovered_pc_plain_words_for_wake() {
        let ready = DiscoveredPc {
            ip: "10.0.0.184".into(),
            mac: "60:cf:84:a9:fa:a0".into(),
            hostname: "ASUS-TUF-Z790".into(),
        };
        assert!(ready.can_wake());
        assert_eq!(ready.display_name(), "ASUS-TUF-Z790");
        assert_eq!(ready.wake_label(), "Can be woken");
        assert_eq!(ready.wake_summary(), "Can be woken: MAC address found.");

        let missing = DiscoveredPc {
            ip: "10.0.0.99".into(),
            mac: String::new(),
            hostname: String::new(),
        };
        assert!(!missing.can_wake());
        assert_eq!(missing.display_name(), "PC at 10.0.0.99");
        assert_eq!(missing.wake_label(), "Cannot be woken");
        assert_eq!(
            missing.wake_summary(),
            "Cannot be woken: no MAC address found."
        );

        let bad = DiscoveredPc {
            ip: "10.0.0.98".into(),
            mac: "not-a-mac".into(),
            hostname: String::new(),
        };
        assert!(!bad.can_wake());
        assert_eq!(bad.wake_label(), "Cannot be woken");
    }

    #[test]
    fn hostname_lookup_uses_hosts_file_and_avahi_reply() {
        let hosts = "127.0.0.1 localhost\n\
# comment\n\
10.0.0.184 ASUS-TUF-Z790 asus\n\
10.0.0.168 11400-pc.local\n";
        let map = parse_hosts_file(hosts);
        assert_eq!(
            map.get("10.0.0.184").map(String::as_str),
            Some("ASUS-TUF-Z790")
        );
        assert_eq!(map.get("10.0.0.168").map(String::as_str), Some("11400-pc"));
        assert_eq!(map.get("127.0.0.1"), None);
        assert_eq!(
            parse_avahi_reply("10.0.0.157       bindles-omen.local\n"),
            Some("bindles-omen".into())
        );
        assert_eq!(parse_avahi_reply("no reply here\n"), None);
        assert_eq!(clean_hostname("my_pc.local."), Some("my pc".into()));
        assert_eq!(clean_hostname("  "), None);
    }

    #[test]
    fn subnet_check_excludes_other_subnets_and_edges() {
        let local: Ipv4Addr = "10.0.0.157".parse().unwrap();
        assert!(same_subnet("10.0.0.1".parse().unwrap(), local, 24));
        assert!(same_subnet("10.0.0.254".parse().unwrap(), local, 24));
        assert!(!same_subnet("10.0.0.255".parse().unwrap(), local, 24));
        assert!(!same_subnet("10.0.0.0".parse().unwrap(), local, 24));
        assert!(!same_subnet("10.0.1.5".parse().unwrap(), local, 24));
        assert!(!same_subnet("192.168.0.5".parse().unwrap(), local, 24));
        assert!(!same_subnet("10.0.0.5".parse().unwrap(), local, 0));
    }
}
