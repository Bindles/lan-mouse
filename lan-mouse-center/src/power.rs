//! Power, Wake-on-LAN and Buffy-task helper protocol shared by the helper
//! agent on each PC and the Lan Mouse Command Center.
//!
//! The helper listens on LAN TCP 4244. Every request carries the shared
//! helper token; requests are one JSON line and replies are one JSON line.
//! This module has no UI or OS power code so both sides share the exact
//! format and the pure parts have unit tests.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// LAN TCP port for the power/Buffy helper agent.
pub const DEFAULT_HELPER_PORT: u16 = 4244;
/// Largest prompt sent to Buffy on another PC.
pub const MAX_PROMPT_BYTES: usize = 8000;
/// Largest helper request line accepted over TCP.
pub const MAX_REQUEST_BYTES: usize = 32 * 1024;
/// Largest helper reply line accepted over TCP.
pub const MAX_REPLY_BYTES: usize = 128 * 1024;
const CONFIG_DIR: &str = "lan-mouse";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct PowerPc {
    /// PC name shown in Command Center.
    pub name: String,
    /// Buffy / Freebuff alias on that PC (for example `buffy-0`).
    pub alias: String,
    pub ip: String,
    pub mac: String,
    /// Minutes of local idle time before auto-shutdown (0 = off).
    pub idle_minutes: u32,
    /// Never shut this PC down automatically.
    pub never_shutdown: bool,
    pub helper_port: u16,
}

impl Default for PowerPc {
    fn default() -> Self {
        Self {
            name: String::new(),
            alias: String::new(),
            ip: String::new(),
            mac: String::new(),
            idle_minutes: 5,
            never_shutdown: false,
            helper_port: DEFAULT_HELPER_PORT,
        }
    }
}

impl PowerPc {
    /// Display label: `ASUS-TUF-Z790 (buffy-0)`.
    pub fn label(&self) -> String {
        let name = self.name.trim();
        let alias = self.alias.trim();
        match (name.is_empty(), alias.is_empty()) {
            (false, false) => format!("{name} ({alias})"),
            (false, true) => name.to_string(),
            (true, false) => alias.to_string(),
            (true, true) => self.ip.trim().to_string(),
        }
    }

    /// Address used to reach the helper.
    pub fn target(&self) -> &str {
        let ip = self.ip.trim();
        if ip.is_empty() { self.name.trim() } else { ip }
    }

    /// Normalized MAC address, or an empty string when invalid.
    pub fn normalized_mac(&self) -> String {
        parse_mac(&self.mac)
            .map(|octets| format_mac(&octets))
            .unwrap_or_default()
    }

    /// True when both helper control and Wake-on-LAN can work.
    pub fn wake_ready(&self) -> bool {
        parse_mac(&self.mac).is_some()
    }

    /// Build a managed PC entry from one discovered LAN device.
    pub fn from_discovered(dev: &crate::lan_scan::DiscoveredPc) -> Self {
        let host = dev.hostname.trim();
        let ip = dev.ip.trim();
        let mac = parse_mac(&dev.mac)
            .map(|octets| format_mac(&octets))
            .unwrap_or_default();
        Self {
            name: if host.is_empty() {
                ip.to_string()
            } else {
                host.to_string()
            },
            alias: String::new(),
            ip: ip.to_string(),
            mac,
            idle_minutes: 5,
            never_shutdown: false,
            helper_port: DEFAULT_HELPER_PORT,
        }
    }
}

/// True when a discovered device is already in the managed Power list.
pub fn is_managed(cfg: &PowerConfig, dev: &crate::lan_scan::DiscoveredPc) -> bool {
    let ip = dev.ip.trim();
    let mac = parse_mac(&dev.mac).map(|octets| format_mac(&octets));
    cfg.pcs.iter().any(|pc| {
        (!ip.is_empty() && pc.ip.trim() == ip)
            || mac
                .as_deref()
                .is_some_and(|wanted| pc.normalized_mac() == wanted)
    })
}

/// Add one discovered PC to the managed list. Does not save and never adds
/// anything by itself; the caller saves the config after an explicit action.
pub fn add_discovered_pc(
    cfg: &mut PowerConfig,
    dev: &crate::lan_scan::DiscoveredPc,
) -> Result<PowerPc, String> {
    if dev.ip.trim().is_empty() {
        return Err("The discovered PC has no IP address.".into());
    }
    if is_managed(cfg, dev) {
        return Err("This PC is already in the Power list.".into());
    }
    let pc = PowerPc::from_discovered(dev);
    cfg.pcs.push(pc.clone());
    Ok(pc)
}

/// Add one discovered PC and save `power.toml`. On a save error the managed
/// list in memory is left unchanged.
pub fn add_discovered_and_save(
    config_dir: &Path,
    cfg: &mut PowerConfig,
    dev: &crate::lan_scan::DiscoveredPc,
) -> Result<PowerPc, String> {
    let pc = add_discovered_pc(cfg, dev)?;
    if let Err(e) = save_power_config(config_dir, cfg) {
        cfg.pcs.retain(|item| item != &pc);
        return Err(e);
    }
    Ok(pc)
}

/// Guard before a Wake request: Power controls must be ON and the PC must
/// have a valid MAC address. Sending still needs the confirmation dialog.
pub fn wake_allowed(gate_on: bool, pc: &PowerPc) -> Result<(), String> {
    if !gate_on {
        return Err("Power controls are OFF. Turn them on first.".into());
    }
    if !pc.wake_ready() {
        return Err("No MAC address is set for this PC.".into());
    }
    Ok(())
}

/// The two PCs Nick asked for first: the ASUS Windows PC (`buffy-0`) and the
/// 11400 PC (`buffy-11400`). Their MAC addresses come from the Linux PC's
/// ARP table. The Linux Alienware PC itself is the controller and is never
/// a managed power target.
pub fn default_pcs() -> Vec<PowerPc> {
    vec![
        PowerPc {
            name: "ASUS-TUF-Z790".into(),
            alias: "buffy-0".into(),
            ip: "10.0.0.184".into(),
            mac: "60:cf:84:a9:fa:a0".into(),
            idle_minutes: 5,
            never_shutdown: false,
            helper_port: DEFAULT_HELPER_PORT,
        },
        PowerPc {
            name: "11400 PC".into(),
            alias: "buffy-11400".into(),
            ip: "10.0.0.168".into(),
            mac: "d8:80:83:a4:fa:5b".into(),
            idle_minutes: 5,
            never_shutdown: false,
            helper_port: DEFAULT_HELPER_PORT,
        },
    ]
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct PowerConfig {
    /// Shared secret required by helper requests.
    pub token: String,
    pub pcs: Vec<PowerPc>,
}

impl Default for PowerConfig {
    fn default() -> Self {
        Self {
            token: String::new(),
            pcs: default_pcs(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct HelperConfig {
    pub port: u16,
    /// Shared secret from Command Center power.toml.
    pub token: String,
    /// Command that accepts the prompt as its last argument (for example
    /// `omarchy agent prompt`). Empty tries `buffy` then `omarchy agent prompt`.
    pub agent_cmd: String,
    /// Working folder for the agent command (empty = current folder).
    pub work_dir: String,
    pub bind: String,
    /// Never runs a real shutdown or restart. For local tests only.
    pub dry_run: bool,
}

impl Default for HelperConfig {
    fn default() -> Self {
        Self {
            port: DEFAULT_HELPER_PORT,
            token: String::new(),
            agent_cmd: String::new(),
            work_dir: String::new(),
            bind: "0.0.0.0".into(),
            dry_run: false,
        }
    }
}

pub fn config_dir_default() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        let home = std::env::var("HOME").ok()?;
        let base = std::env::var("XDG_CONFIG_HOME").unwrap_or(format!("{home}/.config"));
        Some(PathBuf::from(base).join(CONFIG_DIR))
    }
    #[cfg(not(unix))]
    {
        let base = std::env::var("LOCALAPPDATA")
            .or_else(|_| std::env::var("USERPROFILE").map(|p| format!("{p}\\.config")))
            .ok()?;
        Some(PathBuf::from(base).join(CONFIG_DIR))
    }
}

pub fn power_config_path(config_dir: &Path) -> PathBuf {
    config_dir.join("power.toml")
}

pub fn helper_config_path(config_dir: &Path) -> PathBuf {
    config_dir.join("helper.toml")
}

/// 16 hex characters from `/dev/urandom` on Unix, with a time/pid fallback.
pub fn generate_token() -> String {
    #[cfg(unix)]
    {
        if let Ok(mut file) = fs::File::open("/dev/urandom") {
            let mut buf = [0u8; 8];
            if file.read_exact(&mut buf).is_ok() {
                return buf.iter().map(|b| format!("{b:02x}")).collect();
            }
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = now ^ ((std::process::id() as u64) << 32);
    let mut out = String::new();
    for _ in 0..2 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push_str(&format!("{x:016x}"));
    }
    out
}

/// Tokens are 8+ ASCII letters, digits, `-` or `_`.
pub fn valid_token(token: &str) -> bool {
    token.len() >= 8
        && token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Constant-time token comparison.
pub fn token_matches(expected: &str, given: &str) -> bool {
    let a = expected.as_bytes();
    let b = given.as_bytes();
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn write_private(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("create config dir: {e}"))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| format!("write {}: {e}", path.display()))?;
        file.write_all(text.as_bytes())
            .map_err(|e| format!("write {}: {e}", path.display()))?;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(path, text).map_err(|e| format!("write {}: {e}", path.display()))
    }
}

fn tighten_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            if meta.permissions().mode() & 0o077 != 0 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
            }
        }
    }
}

pub fn save_power_config(config_dir: &Path, cfg: &PowerConfig) -> Result<(), String> {
    let path = power_config_path(config_dir);
    let body = toml::to_string_pretty(cfg).map_err(|e| format!("encode power.toml: {e}"))?;
    let text = format!(
        "# Lan Mouse Command Center: power, Wake-on-LAN and Buffy tasks.\n\
         # Keep this file private: the token controls managed PCs and Buffy prompts.\n\
         # A 0 idle_minutes value turns auto-shutdown off for that PC.\n\
         {body}"
    );
    write_private(&path, &text)
}

pub fn load_or_create_power_config(config_dir: &Path) -> Result<PowerConfig, String> {
    let path = power_config_path(config_dir);
    let existed = path.exists();
    let mut cfg = fs::read_to_string(&path)
        .ok()
        .and_then(|text| toml::from_str::<PowerConfig>(&text).ok())
        .unwrap_or_default();
    let mut changed = !existed;
    if cfg.pcs.is_empty() {
        cfg.pcs = default_pcs();
        changed = true;
    }
    for pc in &mut cfg.pcs {
        if pc.helper_port == 0 {
            pc.helper_port = DEFAULT_HELPER_PORT;
            changed = true;
        }
    }
    if !valid_token(&cfg.token) {
        cfg.token = generate_token();
        changed = true;
    }
    if changed {
        save_power_config(config_dir, &cfg)?;
    } else if existed {
        tighten_permissions(&path);
    }
    Ok(cfg)
}

pub fn save_helper_config(config_dir: &Path, cfg: &HelperConfig) -> Result<(), String> {
    let path = helper_config_path(config_dir);
    let body = toml::to_string_pretty(cfg).map_err(|e| format!("encode helper.toml: {e}"))?;
    let text = format!(
        "# Lan Mouse helper agent: run `lan-mouse helper serve` on this PC.\n\
         # Copy the token from Command Center (Helper setup). Keep this file private.\n\
         {body}"
    );
    write_private(&path, &text)
}

pub fn load_or_create_helper_config(config_dir: &Path) -> Result<HelperConfig, String> {
    let path = helper_config_path(config_dir);
    let existed = path.exists();
    let mut cfg = fs::read_to_string(&path)
        .ok()
        .and_then(|text| toml::from_str::<HelperConfig>(&text).ok())
        .unwrap_or_default();
    let mut changed = !existed;
    if cfg.port == 0 {
        cfg.port = DEFAULT_HELPER_PORT;
        changed = true;
    }
    if cfg.bind.trim().is_empty() {
        cfg.bind = "0.0.0.0".into();
        changed = true;
    }
    if !valid_token(&cfg.token) {
        cfg.token = generate_token();
        changed = true;
    }
    if changed {
        save_helper_config(config_dir, &cfg)?;
    } else if existed {
        tighten_permissions(&path);
    }
    Ok(cfg)
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShutdownMode {
    Poweroff,
    Restart,
}

impl ShutdownMode {
    pub fn verb(self) -> &'static str {
        match self {
            ShutdownMode::Poweroff => "shut down",
            ShutdownMode::Restart => "restart",
        }
    }
}

/// Request sent to a helper. `HelperCall` adds the token.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum HelperRequest {
    /// Read helper state: online, idle time, armed rule, tasks and pending shutdown.
    Hello,
    /// Arm or update the idle auto-shutdown rule. Arms only while the risky
    /// power gate is on in Command Center.
    Arm {
        auto_minutes: u32,
        never_shutdown: bool,
        /// True while the PC is in active use through Lan Mouse; blocks auto-shutdown.
        in_use: bool,
    },
    /// Turn auto-shutdown off.
    Disarm,
    /// Schedule a shutdown or restart. The helper refuses while a Buffy task runs.
    Shutdown { mode: ShutdownMode, reason: String },
    /// Cancel a pending shutdown or restart.
    Cancel,
    /// Run a Buffy/freebuff prompt on this PC and track its live output.
    Prompt { prompt: String },
    /// Read one task's live status and output.
    Task { task_id: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HelperCall {
    pub token: String,
    pub request: HelperRequest,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct HelperReply {
    pub ok: bool,
    pub message: String,
    pub name: String,
    pub os: String,
    pub version: String,
    /// Human label of the configured Buffy prompt command.
    pub agent: String,
    /// Local OS idle time in seconds, when this platform can report it.
    pub idle_secs: Option<u64>,
    pub armed: bool,
    pub auto_minutes: u32,
    pub never_shutdown: bool,
    pub in_use: bool,
    pub tasks_running: u32,
    /// `auto` or `manual` while a shutdown/restart is pending.
    pub pending: Option<String>,
    pub pending_secs: Option<u64>,
    pub task_id: String,
    /// `running`, `done` or `error`.
    pub status: String,
    pub output: String,
    pub exit_code: Option<i32>,
}

/// One request/reply round trip with a helper on another PC.
pub fn call(
    ip: &str,
    port: u16,
    token: &str,
    request: &HelperRequest,
    timeout: Duration,
) -> Result<HelperReply, String> {
    let ip = ip.trim();
    let host = if ip.contains(':') && !ip.starts_with('[') {
        format!("[{ip}]")
    } else {
        ip.to_string()
    };
    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .map_err(|e| format!("bad helper address {ip}:{port}: {e}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("helper {ip}:{port}: {e}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let call = HelperCall {
        token: token.to_string(),
        request: request.clone(),
    };
    let mut line = serde_json::to_string(&call).map_err(|e| e.to_string())?;
    line.push('\n');
    stream
        .write_all(line.as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|e| format!("helper {ip}:{port}: {e}"))?;
    let mut reader = BufReader::new(stream).take(MAX_REPLY_BYTES as u64);
    let mut reply = String::new();
    reader
        .read_line(&mut reply)
        .map_err(|e| format!("helper {ip}:{port}: {e}"))?;
    if reply.trim().is_empty() {
        return Err(format!("helper {ip}:{port} closed the connection"));
    }
    serde_json::from_str::<HelperReply>(reply.trim())
        .map_err(|e| format!("helper {ip}:{port} sent a bad reply: {e}"))
}

/// Parse `aa:bb:cc:dd:ee:ff` or `aa-bb-cc-dd-ee-ff`.
pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let clean = text.trim();
    let parts: Vec<&str> = if clean.contains(':') {
        clean.split(':').collect()
    } else if clean.contains('-') {
        clean.split('-').collect()
    } else {
        return None;
    };
    if parts.len() != 6 {
        return None;
    }
    let mut out = [0u8; 6];
    for (i, part) in parts.iter().enumerate() {
        if part.len() != 2 {
            return None;
        }
        out[i] = u8::from_str_radix(part, 16).ok()?;
    }
    Some(out)
}

pub fn format_mac(mac: &[u8; 6]) -> String {
    mac.iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// 6 x `0xff` followed by 16 copies of the MAC address (102 bytes).
pub fn magic_packet(mac: &str) -> Result<[u8; 102], String> {
    let octets = parse_mac(mac).ok_or_else(|| format!("bad MAC address: {mac}"))?;
    let mut packet = [0xffu8; 102];
    for i in 0..16 {
        let start = 6 + i * 6;
        packet[start..start + 6].copy_from_slice(&octets);
    }
    Ok(packet)
}

/// Send a Wake-on-LAN magic packet to the LAN broadcast address.
pub fn send_wol(mac: &str) -> Result<(), String> {
    let packet = magic_packet(mac)?;
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("WOL socket: {e}"))?;
    socket
        .set_broadcast(true)
        .map_err(|e| format!("WOL broadcast: {e}"))?;
    let mut sent = false;
    for port in [9u16, 7u16] {
        if socket
            .send_to(&packet, SocketAddr::from(([255, 255, 255, 255], port)))
            .is_ok()
        {
            sent = true;
        }
    }
    if sent {
        Ok(())
    } else {
        Err("could not send the Wake-on-LAN packet".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pcs_are_asus_and_11400_with_arp_macs() {
        let pcs = default_pcs();
        assert_eq!(pcs.len(), 2);
        assert_eq!(pcs[0].name, "ASUS-TUF-Z790");
        assert_eq!(pcs[0].alias, "buffy-0");
        assert_eq!(pcs[0].ip, "10.0.0.184");
        assert_eq!(pcs[0].mac, "60:cf:84:a9:fa:a0");
        assert_eq!(pcs[0].label(), "ASUS-TUF-Z790 (buffy-0)");
        assert_eq!(pcs[1].alias, "buffy-11400");
        assert_eq!(pcs[1].ip, "10.0.0.168");
        assert_eq!(pcs[1].mac, "d8:80:83:a4:fa:5b");
        assert_eq!(pcs[1].idle_minutes, 5);
        assert!(!pcs[1].never_shutdown);
        assert!(pcs[0].wake_ready());
        assert!(!PowerPc::default().wake_ready());
    }

    #[test]
    fn mac_parsing_formatting_and_magic_packet() {
        assert_eq!(
            parse_mac("60:CF:84:A9:FA:A0"),
            Some([0x60, 0xcf, 0x84, 0xa9, 0xfa, 0xa0])
        );
        assert_eq!(
            parse_mac("d8-80-83-a4-fa-5b"),
            Some([0xd8, 0x80, 0x83, 0xa4, 0xfa, 0x5b])
        );
        assert!(parse_mac("60:cf:84:a9:fa").is_none());
        assert!(parse_mac("60:cf:84:a9:fa:zz").is_none());
        assert!(parse_mac("60cf84a9faa0").is_none());
        let packet = magic_packet("60:cf:84:a9:fa:a0").unwrap();
        assert_eq!(&packet[..6], &[0xff; 6]);
        for i in 0..16 {
            assert_eq!(
                &packet[6 + i * 6..12 + i * 6],
                &[0x60, 0xcf, 0x84, 0xa9, 0xfa, 0xa0]
            );
        }
        assert_eq!(
            PowerPc {
                mac: "60-CF-84-A9-FA-A0".into(),
                ..PowerPc::default()
            }
            .normalized_mac(),
            "60:cf:84:a9:fa:a0"
        );
    }

    #[test]
    fn tokens_are_valid_and_compare_constant_time() {
        let token = generate_token();
        assert_eq!(token.len(), 16);
        assert!(valid_token(&token));
        assert!(!valid_token("short"));
        assert!(!valid_token("bad token!"));
        assert!(token_matches("abcd1234", "abcd1234"));
        assert!(!token_matches("abcd1234", "abcd1235"));
        assert!(!token_matches("abcd1234", "abcd12345"));
        assert!(!token_matches("", ""));
    }

    #[test]
    fn wire_format_roundtrips() {
        let call = HelperCall {
            token: "abcd1234".into(),
            request: HelperRequest::Arm {
                auto_minutes: 5,
                never_shutdown: false,
                in_use: true,
            },
        };
        let text = serde_json::to_string(&call).unwrap();
        assert!(text.contains("\"cmd\":\"arm\""));
        assert!(text.contains("\"auto_minutes\":5"));
        let back: HelperCall = serde_json::from_str(&text).unwrap();
        assert_eq!(back, call);
        let shutdown = HelperCall {
            token: "abcd1234".into(),
            request: HelperRequest::Shutdown {
                mode: ShutdownMode::Restart,
                reason: "test".into(),
            },
        };
        let back: HelperCall =
            serde_json::from_str(&serde_json::to_string(&shutdown).unwrap()).unwrap();
        assert_eq!(back, shutdown);
        let prompt: HelperCall = serde_json::from_str(
            r#"{"token":"abcd1234","request":{"cmd":"prompt","prompt":"fix the build"}}"#,
        )
        .unwrap();
        assert_eq!(
            prompt.request,
            HelperRequest::Prompt {
                prompt: "fix the build".into()
            }
        );
    }

    #[test]
    fn configs_roundtrip_with_0600_and_generated_token() {
        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-power-test-{}-{}",
            std::process::id(),
            generate_token()
        ));
        let _ = fs::remove_dir_all(&dir);
        let power = load_or_create_power_config(&dir).unwrap();
        assert!(valid_token(&power.token));
        assert_eq!(power.pcs.len(), 2);
        assert_eq!(load_or_create_power_config(&dir).unwrap(), power);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(power_config_path(&dir))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        let mut helper = load_or_create_helper_config(&dir).unwrap();
        assert_eq!(helper.port, DEFAULT_HELPER_PORT);
        assert_eq!(helper.bind, "0.0.0.0");
        assert!(valid_token(&helper.token));
        helper.agent_cmd = "omarchy agent prompt".into();
        helper.dry_run = true;
        save_helper_config(&dir, &helper).unwrap();
        assert_eq!(load_or_create_helper_config(&dir).unwrap(), helper);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn discovered_pc_adds_once_and_saves_to_power_toml() {
        use crate::lan_scan::DiscoveredPc;

        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-power-add-test-{}-{}",
            std::process::id(),
            generate_token()
        ));
        let _ = fs::remove_dir_all(&dir);
        let mut cfg = load_or_create_power_config(&dir).unwrap();
        let before = cfg.clone();
        assert_eq!(before.pcs, default_pcs());

        let dev = DiscoveredPc {
            ip: "10.0.0.50".into(),
            mac: "AA-BB-CC-DD-EE-01".into(),
            hostname: "DEN-PC".into(),
        };
        assert!(!is_managed(&cfg, &dev));
        let pc = add_discovered_and_save(&dir, &mut cfg, &dev).unwrap();
        assert_eq!(pc.name, "DEN-PC");
        assert_eq!(pc.ip, "10.0.0.50");
        assert_eq!(pc.mac, "aa:bb:cc:dd:ee:01");
        assert_eq!(pc.idle_minutes, 5);
        assert!(!pc.never_shutdown);
        assert!(pc.wake_ready());
        assert!(is_managed(&cfg, &dev));

        let reloaded = load_or_create_power_config(&dir).unwrap();
        assert_eq!(reloaded.pcs.len(), before.pcs.len() + 1);
        assert_eq!(reloaded.token, before.token);
        assert_eq!(reloaded.pcs.last(), Some(&pc));
        assert_eq!(&reloaded.pcs[..before.pcs.len()], &before.pcs[..]);

        // Adding the same device again is refused and changes nothing.
        let err = add_discovered_and_save(&dir, &mut cfg, &dev).unwrap_err();
        assert!(err.contains("already"));
        assert_eq!(cfg.pcs.len(), reloaded.pcs.len());

        // A device without a MAC can be added and stays clearly not wake-ready.
        let no_mac = DiscoveredPc {
            ip: "10.0.0.77".into(),
            mac: String::new(),
            hostname: String::new(),
        };
        let pc = add_discovered_and_save(&dir, &mut cfg, &no_mac).unwrap();
        assert_eq!(pc.name, "10.0.0.77");
        assert_eq!(pc.mac, "");
        assert!(!pc.wake_ready());
        let reloaded = load_or_create_power_config(&dir).unwrap();
        assert_eq!(reloaded.pcs.len(), before.pcs.len() + 2);
        assert!(!reloaded.pcs.last().unwrap().wake_ready());

        // Existing managed PCs match a discovered device by IP or by MAC.
        let asus = DiscoveredPc {
            ip: "10.0.0.184".into(),
            mac: String::new(),
            hostname: String::new(),
        };
        assert!(is_managed(&reloaded, &asus));
        let by_mac = DiscoveredPc {
            ip: "10.0.0.200".into(),
            mac: "60:cf:84:a9:fa:a0".into(),
            hostname: String::new(),
        };
        assert!(is_managed(&reloaded, &by_mac));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn loading_power_config_never_auto_adds_discovered_devices() {
        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-power-no-auto-add-{}-{}",
            std::process::id(),
            generate_token()
        ));
        let _ = fs::remove_dir_all(&dir);
        let first = load_or_create_power_config(&dir).unwrap();
        let second = load_or_create_power_config(&dir).unwrap();
        assert_eq!(first, second);
        assert_eq!(second.pcs, default_pcs());
        assert_eq!(second.pcs.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wake_requires_gate_on_and_known_mac() {
        let ready = PowerPc {
            name: "ASUS".into(),
            mac: "60:cf:84:a9:fa:a0".into(),
            ..PowerPc::default()
        };
        let err = wake_allowed(false, &ready).unwrap_err();
        assert!(err.contains("OFF"));
        assert!(wake_allowed(true, &ready).is_ok());

        let missing = PowerPc {
            name: "New".into(),
            ip: "10.0.0.77".into(),
            ..PowerPc::default()
        };
        let err = wake_allowed(true, &missing).unwrap_err();
        assert!(err.contains("MAC"));
        assert!(wake_allowed(false, &missing).is_err());
    }
}
