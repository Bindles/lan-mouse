//! Lightweight local system info for the Lan Mouse control center.
//!
//! Reads procfs and sysfs directly on Linux. It starts no daemon, opens no
//! socket and adds no extra network traffic. Other systems get a small host
//! summary so the crate still builds for the Windows CLI.

use serde::{Deserialize, Serialize};

pub mod lan_scan;
pub mod power;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CenterReport {
    pub host: String,
    pub os: String,
    pub kernel: String,
    pub uptime_secs: u64,
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub gpus: Vec<String>,
    pub disks: Vec<DiskInfo>,
    pub network: NetworkInfo,
    pub devices: Vec<DeviceInfo>,
    pub temperatures: Vec<TempInfo>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct CpuInfo {
    pub model: String,
    pub cores: u32,
    pub load1: f32,
    pub load5: f32,
    pub load15: f32,
    pub temperature_c: Option<f32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_free_bytes: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DiskInfo {
    pub device: String,
    pub mount: String,
    pub filesystem: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub percent: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NetworkInfo {
    pub primary_ip: Option<String>,
    pub primary_iface: Option<String>,
    pub gateway: Option<String>,
    pub gateway_iface: Option<String>,
    pub dns: Vec<String>,
    pub wifi_ssid: Option<String>,
    pub wifi_signal: Option<u8>,
    pub interfaces: Vec<NetworkInterface>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NetworkInterface {
    pub name: String,
    pub kind: String,
    pub state: String,
    pub mac: Option<String>,
    pub speed_mbps: Option<u32>,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DeviceInfo {
    pub kind: String,
    pub name: String,
    pub detail: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TempInfo {
    pub name: String,
    pub temp_c: f32,
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn format_duration(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let minutes = (secs % 3_600) / 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::collections::{BTreeMap, HashMap};
    use std::ffi::{CStr, CString};
    use std::fs;
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::path::Path;
    use std::process::Command;
    use std::sync::OnceLock;

    struct StaticInfo {
        os: String,
        kernel: String,
        cpu_model: String,
        cores: u32,
        gpus: Vec<String>,
    }

    static STATIC_INFO: OnceLock<StaticInfo> = OnceLock::new();

    pub fn collect() -> CenterReport {
        let info = static_info();
        let host = read_trim("/proc/sys/kernel/hostname")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| std::env::var("HOSTNAME").unwrap_or_else(|_| "this PC".to_string()));
        let uptime_secs = fs::read_to_string("/proc/uptime")
            .ok()
            .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
            .unwrap_or(0.0) as u64;
        let (load1, load5, load15) = read_loadavg();
        let temperatures = read_temperatures();
        let cpu_temp = temps::cpu_temperature(&temperatures);
        let network = read_network();
        let devices = read_usb_devices();

        CenterReport {
            host: host.to_string(),
            os: info.os.clone(),
            kernel: info.kernel.clone(),
            uptime_secs,
            cpu: CpuInfo {
                model: info.cpu_model.clone(),
                cores: info.cores,
                load1,
                load5,
                load15,
                temperature_c: cpu_temp,
            },
            memory: read_memory(),
            gpus: info.gpus.clone(),
            disks: read_disks(),
            network,
            devices,
            temperatures,
        }
    }

    fn static_info() -> &'static StaticInfo {
        STATIC_INFO.get_or_init(|| {
            let cores = std::thread::available_parallelism()
                .map(|n| n.get() as u32)
                .unwrap_or(1);
            StaticInfo {
                os: fs::read_to_string("/etc/os-release")
                    .ok()
                    .and_then(|s| parse_os_release(&s))
                    .unwrap_or_else(|| std::env::consts::OS.to_string()),
                kernel: read_trim("/proc/sys/kernel/osrelease").unwrap_or_default(),
                cpu_model: fs::read_to_string("/proc/cpuinfo")
                    .ok()
                    .and_then(|s| parse_cpu_model(&s))
                    .unwrap_or_else(|| "Processor".to_string()),
                cores,
                gpus: read_gpus(),
            }
        })
    }

    pub(super) fn parse_os_release(text: &str) -> Option<String> {
        let mut pretty = None;
        let mut name = None;
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim().trim_matches('"').to_string();
            if key.trim() == "PRETTY_NAME" && !value.is_empty() {
                pretty = Some(value);
            } else if key.trim() == "NAME" && !value.is_empty() {
                name = Some(value);
            }
        }
        pretty.or(name)
    }

    fn parse_cpu_model(text: &str) -> Option<String> {
        for line in text.lines() {
            if line.starts_with("model name") || line.starts_with("Hardware") {
                if let Some((_, value)) = line.split_once(':') {
                    let value = value.trim();
                    if !value.is_empty() {
                        return Some(value.to_string());
                    }
                }
            }
        }
        None
    }

    fn read_loadavg() -> (f32, f32, f32) {
        let Ok(text) = fs::read_to_string("/proc/loadavg") else {
            return (0.0, 0.0, 0.0);
        };
        let mut parts = text.split_whitespace();
        let one = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let five = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let fifteen = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        (one, five, fifteen)
    }

    pub(super) fn parse_meminfo(text: &str) -> MemoryInfo {
        let mut total = 0u64;
        let mut available = 0u64;
        let mut free = 0u64;
        let mut buffers = 0u64;
        let mut cached = 0u64;
        let mut swap_total = 0u64;
        let mut swap_free = 0u64;
        let mut has_available = false;
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            let Some(key) = parts.next() else { continue };
            let value = parts
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0)
                * 1024;
            match key {
                "MemTotal:" => total = value,
                "MemAvailable:" => {
                    available = value;
                    has_available = true;
                }
                "MemFree:" => free = value,
                "Buffers:" => buffers = value,
                "Cached:" => cached = value,
                "SwapTotal:" => swap_total = value,
                "SwapFree:" => swap_free = value,
                _ => {}
            }
        }
        if !has_available {
            available = free.saturating_add(buffers).saturating_add(cached);
        }
        MemoryInfo {
            total_bytes: total,
            available_bytes: available.min(total),
            swap_total_bytes: swap_total,
            swap_free_bytes: swap_free.min(swap_total),
        }
    }

    fn read_memory() -> MemoryInfo {
        fs::read_to_string("/proc/meminfo")
            .ok()
            .map(|s| parse_meminfo(&s))
            .unwrap_or_default()
    }

    fn read_gpus() -> Vec<String> {
        let mut gpus = Vec::new();
        if let Ok(out) = Command::new("lspci").arg("-nn").output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if line.contains("[0300]") || line.contains("[0302]") || line.contains("[0380]")
                    {
                        gpus.push(clean_pci_name(line));
                    }
                }
            }
        }
        if gpus.is_empty() {
            gpus = read_gpus_sysfs();
        }
        gpus.sort();
        gpus.dedup();
        gpus.truncate(4);
        gpus
    }

    pub(super) fn clean_pci_name(line: &str) -> String {
        let mut name = line
            .split_once(": ")
            .map(|(_, rest)| rest)
            .unwrap_or(line)
            .to_string();
        if let Some(pos) = name.rfind(" (rev ") {
            name.truncate(pos);
        }
        if let Some(pos) = name.rfind(" [") {
            let tail = &name[pos..];
            if tail.ends_with(']') && tail.contains(':') {
                name.truncate(pos);
            }
        }
        name.trim().to_string()
    }

    fn read_gpus_sysfs() -> Vec<String> {
        let mut out = Vec::new();
        let Ok(entries) = fs::read_dir("/sys/bus/pci/devices") else {
            return out;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
            let class = read_trim(dir.join("class")).unwrap_or_default();
            if !class.starts_with("0x03") {
                continue;
            }
            let vendor = read_trim(dir.join("vendor")).unwrap_or_default();
            let device = read_trim(dir.join("device")).unwrap_or_default();
            let vendor_name = match vendor.as_str() {
                "0x10de" => "NVIDIA",
                "0x1002" => "AMD",
                "0x8086" => "Intel",
                "0x1a03" => "ASPEED",
                "0x102b" => "Matrox",
                "0x15ad" => "VMware",
                "0x1234" => "QEMU",
                _ => "PCI display",
            };
            let device_id = device.trim_start_matches("0x");
            out.push(format!("{vendor_name} device {device_id}"));
        }
        out.sort();
        out
    }

    pub(super) fn parse_default_route(text: &str) -> Option<(String, String)> {
        let mut best: Option<(u32, String, String)> = None;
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
            let ip = Ipv4Addr::from(raw.swap_bytes()).to_string();
            let metric = fields[6].parse::<u32>().unwrap_or(u32::MAX);
            let replace = match &best {
                Some((m, _, _)) => metric < *m,
                None => true,
            };
            if replace {
                best = Some((metric, fields[0].to_string(), ip));
            }
        }
        best.map(|(_, iface, ip)| (iface, ip))
    }

    pub(super) fn disk_kind_allowed(device: &str, filesystem: &str) -> bool {
        if !device.starts_with("/dev/") {
            return false;
        }
        !matches!(
            filesystem,
            "proc"
                | "sysfs"
                | "tmpfs"
                | "devtmpfs"
                | "devpts"
                | "cgroup"
                | "cgroup2"
                | "pstore"
                | "securityfs"
                | "debugfs"
                | "tracefs"
                | "configfs"
                | "fusectl"
                | "mqueue"
                | "hugetlbfs"
                | "binfmt_misc"
                | "autofs"
                | "efivarfs"
                | "ramfs"
                | "squashfs"
                | "overlay"
                | "nsfs"
                | "rpc_pipefs"
                | "fuse.portal"
                | "fuse.gvfsd-fuse"
        )
    }

    pub(super) fn parse_mounts(text: &str) -> Vec<(String, String, String)> {
        let mut by_device: BTreeMap<String, (String, String)> = BTreeMap::new();
        for line in text.lines() {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 3 {
                continue;
            }
            let device = fields[0].replace("\\040", " ");
            let mount = fields[1].replace("\\040", " ");
            let filesystem = fields[2].to_string();
            if !disk_kind_allowed(&device, &filesystem) {
                continue;
            }
            let replace = match by_device.get(&device) {
                Some((old_mount, _)) => mount.len() < old_mount.len(),
                None => true,
            };
            if replace {
                by_device.insert(device, (mount, filesystem));
            }
        }
        by_device
            .into_iter()
            .map(|(device, (mount, fs))| (device, mount, fs))
            .collect()
    }

    fn read_disks() -> Vec<DiskInfo> {
        let Ok(text) = fs::read_to_string("/proc/mounts") else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (device, mount, filesystem) in parse_mounts(&text) {
            let Some((total, used, available)) = disk_usage(&mount) else {
                continue;
            };
            if total == 0 {
                continue;
            }
            let percent = ((used as f64 / total as f64) * 100.0).round() as u8;
            out.push(DiskInfo {
                device,
                mount,
                filesystem,
                total_bytes: total,
                used_bytes: used,
                available_bytes: available,
                percent: percent.min(100),
            });
        }
        out.sort_by_key(|d| (if d.mount == "/" { 0 } else { 1 }, d.mount.clone()));
        out.truncate(8);
        out
    }

    fn disk_usage(mount: &str) -> Option<(u64, u64, u64)> {
        let path = CString::new(mount).ok()?;
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::statvfs(path.as_ptr(), &mut stat) };
        if rc != 0 {
            return None;
        }
        let block = if stat.f_frsize > 0 {
            stat.f_frsize as u64
        } else {
            stat.f_bsize as u64
        };
        let total = (stat.f_blocks as u64).saturating_mul(block);
        let free = (stat.f_bavail as u64).saturating_mul(block);
        let used = total.saturating_sub(free);
        Some((total, used, free))
    }

    fn read_addresses() -> HashMap<String, (Vec<String>, Vec<String>)> {
        let mut map: HashMap<String, (Vec<String>, Vec<String>)> = HashMap::new();
        unsafe {
            let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
            if libc::getifaddrs(&mut ifap) != 0 {
                return map;
            }
            let mut cur = ifap;
            while !cur.is_null() {
                let ifa = &*cur;
                if !ifa.ifa_addr.is_null() {
                    let name = CStr::from_ptr(ifa.ifa_name).to_string_lossy().to_string();
                    let family = (*ifa.ifa_addr).sa_family as i32;
                    let entry = map.entry(name).or_default();
                    if family == libc::AF_INET {
                        let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                        let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                        if !ip.is_loopback() {
                            entry.0.push(ip.to_string());
                        }
                    } else if family == libc::AF_INET6 {
                        let sin6 = &*(ifa.ifa_addr as *const libc::sockaddr_in6);
                        let ip = Ipv6Addr::from(sin6.sin6_addr.s6_addr);
                        if !ip.is_loopback() && (ip.segments()[0] & 0xffc0) != 0xfe80 {
                            entry.1.push(ip.to_string());
                        }
                    }
                }
                cur = ifa.ifa_next;
            }
            libc::freeifaddrs(ifap);
        }
        for (v4, v6) in map.values_mut() {
            v4.sort();
            v4.dedup();
            v6.sort();
            v6.dedup();
        }
        map
    }

    fn parse_dns(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("nameserver ") {
                let ip = rest.split_whitespace().next().unwrap_or("");
                if !ip.is_empty() && !out.iter().any(|x| x == ip) {
                    out.push(ip.to_string());
                }
            }
        }
        out
    }

    fn read_dns() -> Vec<String> {
        let primary = fs::read_to_string("/etc/resolv.conf")
            .map(|s| parse_dns(&s))
            .unwrap_or_default();
        let stub_only = !primary.is_empty()
            && primary
                .iter()
                .all(|ip| ip.starts_with("127.") || ip == "::1");
        if stub_only {
            if let Ok(text) = fs::read_to_string("/run/systemd/resolve/resolv.conf") {
                let real = parse_dns(&text);
                if !real.is_empty() {
                    return real.into_iter().take(4).collect();
                }
            }
        }
        primary.into_iter().take(4).collect()
    }

    fn interface_kind(name: &str, dir: &Path) -> String {
        if dir.join("wireless").exists() || name.starts_with("wl") {
            "wifi".to_string()
        } else if name.starts_with("en") || name.starts_with("eth") {
            "ethernet".to_string()
        } else if name.starts_with("wg")
            || name.starts_with("tun")
            || name.starts_with("tap")
            || name.starts_with("tailscale")
        {
            "vpn".to_string()
        } else {
            "network".to_string()
        }
    }

    fn read_wifi(iface: &str) -> (Option<String>, Option<u8>) {
        let output = Command::new("iw").args(["dev", iface, "link"]).output();
        let Ok(output) = output else {
            return (None, None);
        };
        if !output.status.success() {
            return (None, None);
        }
        let text = String::from_utf8_lossy(&output.stdout);
        parse_iw_link(&text)
    }

    pub(super) fn parse_iw_link(text: &str) -> (Option<String>, Option<u8>) {
        let mut ssid = None;
        let mut signal = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("SSID:") {
                let value = rest.trim();
                if !value.is_empty() {
                    ssid = Some(value.to_string());
                }
            } else if let Some(rest) = line.strip_prefix("signal:") {
                if let Some(dbm) = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<f32>().ok())
                {
                    signal = Some(((dbm + 100.0) * 2.0).clamp(0.0, 100.0) as u8);
                }
            }
        }
        (ssid, signal)
    }

    fn read_network() -> NetworkInfo {
        let addresses = read_addresses();
        let route = fs::read_to_string("/proc/net/route")
            .ok()
            .and_then(|s| parse_default_route(&s));
        let gateway_iface = route.as_ref().map(|(iface, _)| iface.clone());
        let gateway = route.as_ref().map(|(_, ip)| ip.clone());

        let mut names: Vec<String> = fs::read_dir("/sys/class/net")
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| n != "lo")
                    .collect()
            })
            .unwrap_or_default();
        names.sort();

        let mut interfaces = Vec::new();
        for name in names.into_iter().take(12) {
            let dir = Path::new("/sys/class/net").join(&name);
            let (v4, v6) = addresses.get(&name).cloned().unwrap_or_default();
            let mut state = read_trim(dir.join("operstate")).unwrap_or_default();
            if state == "unknown" || state.is_empty() {
                let carrier = read_trim(dir.join("carrier")).unwrap_or_default();
                if carrier == "1" {
                    state = "up".into();
                }
            }
            let mac = read_trim(dir.join("address")).filter(|m| m != "00:00:00:00:00:00");
            let speed_mbps = read_trim(dir.join("speed"))
                .and_then(|s| s.parse::<i64>().ok())
                .filter(|s| *s > 0 && *s < 1_000_000)
                .map(|s| s as u32);
            interfaces.push(NetworkInterface {
                kind: interface_kind(&name, &dir),
                name,
                state,
                mac,
                speed_mbps,
                ipv4: v4,
                ipv6: v6,
            });
        }

        let wifi_iface = gateway_iface
            .as_ref()
            .filter(|name| {
                interfaces
                    .iter()
                    .any(|i| &i.name == *name && i.kind == "wifi")
            })
            .cloned()
            .or_else(|| {
                interfaces
                    .iter()
                    .find(|i| i.kind == "wifi" && i.state == "up")
                    .map(|i| i.name.clone())
            })
            .or_else(|| {
                interfaces
                    .iter()
                    .find(|i| i.kind == "wifi")
                    .map(|i| i.name.clone())
            });
        let (wifi_ssid, wifi_signal) = wifi_iface.as_deref().map(read_wifi).unwrap_or((None, None));

        let primary_iface = gateway_iface.clone().or_else(|| {
            interfaces
                .iter()
                .find(|i| !i.ipv4.is_empty())
                .map(|i| i.name.clone())
        });
        let primary_ip = primary_iface
            .as_ref()
            .and_then(|name| interfaces.iter().find(|i| &i.name == name))
            .and_then(|i| i.ipv4.first().cloned())
            .or_else(|| interfaces.iter().find_map(|i| i.ipv4.first().cloned()));

        NetworkInfo {
            primary_ip,
            primary_iface,
            gateway,
            gateway_iface,
            dns: read_dns(),
            wifi_ssid,
            wifi_signal,
            interfaces,
        }
    }

    fn read_usb_devices() -> Vec<DeviceInfo> {
        let Ok(entries) = fs::read_dir("/sys/bus/usb/devices") else {
            return Vec::new();
        };
        let mut dirs: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        dirs.sort();
        let mut out = Vec::new();
        for dir in dirs {
            let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.contains(':') || name.starts_with("usb") {
                continue;
            }
            let Some(vendor) = read_trim(dir.join("idVendor")) else {
                continue;
            };
            let Some(product) = read_trim(dir.join("idProduct")) else {
                continue;
            };
            let manufacturer = read_trim(dir.join("manufacturer")).unwrap_or_default();
            let product_name = read_trim(dir.join("product")).unwrap_or_default();
            let name = if !manufacturer.is_empty()
                && !product_name.is_empty()
                && !product_name
                    .to_ascii_lowercase()
                    .contains(&manufacturer.to_ascii_lowercase())
            {
                format!("{manufacturer} {product_name}")
            } else if !product_name.is_empty() {
                product_name
            } else if !manufacturer.is_empty() {
                manufacturer
            } else {
                "USB device".to_string()
            };
            out.push(DeviceInfo {
                kind: "USB".into(),
                name,
                detail: format!("{vendor}:{product}"),
            });
        }
        out.truncate(12);
        out
    }

    mod temps {
        use super::*;

        pub(super) fn read_temperatures() -> Vec<TempInfo> {
            let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
                return Vec::new();
            };
            let mut dirs: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            dirs.sort();
            let mut out = Vec::new();
            for dir in dirs {
                let name = read_trim(dir.join("name")).unwrap_or_else(|| "sensor".into());
                if name.starts_with("nvme") || name.starts_with("iwlwifi") {
                    continue;
                }
                let label = read_trim(dir.join("temp1_label")).unwrap_or_default();
                let Some(raw) =
                    read_trim(dir.join("temp1_input")).and_then(|v| v.parse::<f32>().ok())
                else {
                    continue;
                };
                let temp_c = raw / 1000.0;
                if !(-40.0..=150.0).contains(&temp_c) {
                    continue;
                }
                let name = if label.is_empty() {
                    name.clone()
                } else {
                    label
                };
                out.push(TempInfo { name, temp_c });
            }
            out.truncate(6);
            out
        }

        pub(super) fn cpu_temperature(temps: &[TempInfo]) -> Option<f32> {
            temps.iter().find_map(|t| {
                let name = t.name.to_ascii_lowercase();
                if name.contains("coretemp")
                    || name.contains("k10temp")
                    || name.contains("zenpower")
                    || name.contains("cpu")
                    || name.contains("package")
                {
                    Some((t.temp_c * 10.0).round() / 10.0)
                } else {
                    None
                }
            })
        }
    }

    fn read_temperatures() -> Vec<TempInfo> {
        temps::read_temperatures()
    }

    fn read_trim<P: AsRef<Path>>(path: P) -> Option<String> {
        fs::read_to_string(path)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn os_release_uses_pretty_name() {
            let text = "NAME=\"Omarchy\"\nPRETTY_NAME=\"Omarchy\"\nID=omarchy\n";
            assert_eq!(parse_os_release(text).as_deref(), Some("Omarchy"));
        }

        #[test]
        fn meminfo_uses_available_and_bytes() {
            let text = "MemTotal:       1000 kB\nMemFree:         100 kB\nMemAvailable:    400 kB\nSwapTotal:       200 kB\nSwapFree:         50 kB\n";
            let mem = parse_meminfo(text);
            assert_eq!(mem.total_bytes, 1000 * 1024);
            assert_eq!(mem.available_bytes, 400 * 1024);
            assert_eq!(mem.swap_total_bytes, 200 * 1024);
            assert_eq!(mem.swap_free_bytes, 50 * 1024);
        }

        #[test]
        fn default_route_picks_lowest_metric() {
            let text = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\nwlp4s0\t00000000\t0100000A\t0003\t0\t0\t600\t00000000\neth0\t00000000\t0900000A\t0003\t0\t0\t100\t00000000\n";
            let route = parse_default_route(text).unwrap();
            assert_eq!(route, ("eth0".to_string(), "10.0.0.9".to_string()));
        }

        #[test]
        fn mounts_skip_pseudo_and_dedupe_device() {
            let text = "/dev/mapper/root / ext4 rw 0 0\n/dev/mapper/root /home ext4 rw 0 0\nproc /proc proc rw 0 0\ntmpfs /tmp tmpfs rw 0 0\n/dev/sdb1 /mnt/usb exfat rw 0 0\n";
            let mounts = parse_mounts(text);
            assert_eq!(
                mounts,
                vec![
                    (
                        "/dev/mapper/root".to_string(),
                        "/".to_string(),
                        "ext4".to_string()
                    ),
                    (
                        "/dev/sdb1".to_string(),
                        "/mnt/usb".to_string(),
                        "exfat".to_string()
                    ),
                ]
            );
        }

        #[test]
        fn pci_name_drops_ids_and_revision() {
            let line = "01:00.0 VGA compatible controller [0300]: NVIDIA Corporation GA106 [GeForce RTX 3060 Lite Hash Rate] [10de:2504] (rev a1)";
            assert_eq!(
                clean_pci_name(line),
                "NVIDIA Corporation GA106 [GeForce RTX 3060 Lite Hash Rate]"
            );
        }

        #[test]
        fn iw_link_reads_ssid_and_signal() {
            let text = "Connected to aa:bb\n\tSSID: Alex\n\tsignal: -29 dBm\n";
            let (ssid, signal) = parse_iw_link(text);
            assert_eq!(ssid.as_deref(), Some("Alex"));
            assert_eq!(signal, Some(100));
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::collect;

#[cfg(not(target_os = "linux"))]
pub fn collect() -> CenterReport {
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "this PC".to_string());
    CenterReport {
        host,
        os: std::env::consts::OS.to_string(),
        cpu: CpuInfo {
            cores: std::thread::available_parallelism()
                .map(|n| n.get() as u32)
                .unwrap_or(1),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_bytes_is_short() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(1024 * 1024 * 1024), "1.0 GB");
        assert_eq!(format_bytes(512 * 1024 * 1024 * 1024), "512 GB");
    }

    #[test]
    fn format_duration_uses_days_or_hours() {
        assert_eq!(format_duration(90), "1m");
        assert_eq!(format_duration(3 * 3600 + 5 * 60), "3h 5m");
        assert_eq!(format_duration(2 * 86400 + 3600), "2d 1h");
    }

    #[test]
    fn report_round_trips_json() {
        let report = collect();
        let json = serde_json::to_string(&report).unwrap();
        let back: CenterReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back.host, report.host);
        assert!(!back.host.is_empty());
    }
}
