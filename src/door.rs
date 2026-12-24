//! Flock command door: one name per PC, small plain commands, answer back.
//!
//! The LAN side rides on the existing encrypted data link (TCP 4242) as two
//! reserved message topics, so there is no new LAN port and no extra pairing:
//!   flock.cmd   request  {"v":1,"id":"...","from":"asus","to":"chicken","cmd":"ping","arg":""}
//!   flock.reply answer   {"v":1,"id":"...","from":"chicken","to":"asus","ok":true,"answer":"pong","time_ms":1}
//!
//! Other local tools (BuffDeck, the flock box, listeners) use the loopback
//! door on 127.0.0.1:4250: one JSON line in, one JSON line out.
//! The door works without a desktop app or an AI chat: it lives in the daemon.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::StreamExt;
use lan_mouse_ipc::{FrontendEvent, FrontendRequest, connect_async};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use crate::config::{Config, DoorArgs};

pub const DOOR_VERSION: u8 = 1;
pub const DEFAULT_PORT: u16 = 4250;
pub const TOPIC_CMD: &str = "flock.cmd";
pub const TOPIC_REPLY: &str = "flock.reply";
const MAX_LINE: usize = 8192;
const MAX_ID: usize = 64;
const MAX_NAME: usize = 64;
const MAX_CMD: usize = 32;
const DEFAULT_TIMEOUT_MS: u64 = 5000;

fn version_one() -> u8 {
    DOOR_VERSION
}

fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{}", std::process::id(), nanos)
}

/// Flock names and how they map onto Lan Mouse peers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoorSettings {
    pub name: String,
    pub port: u16,
    pub peers: HashMap<String, String>,
}

impl DoorSettings {
    pub fn for_host(host: &str) -> Self {
        let lower = host.trim().to_ascii_lowercase();
        let name = if lower.contains("asus") || lower.contains("tuf") {
            "asus"
        } else if lower.contains("alienware")
            || lower.contains("aurora")
            || lower.contains("chicken")
        {
            "chicken"
        } else if lower.contains("legion") || lower.contains("11400") {
            "legion"
        } else {
            let cleaned: String = lower
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .take(MAX_NAME)
                .collect();
            if cleaned.is_empty() {
                return Self::with_name("pc");
            }
            return Self::with_name(&cleaned);
        };
        Self::with_name(name)
    }

    fn with_name(name: &str) -> Self {
        let mut peers = HashMap::new();
        peers.insert("asus".into(), "ASUS-TUF-Z790".into());
        peers.insert("legion".into(), "LegionPC".into());
        peers.insert("chicken".into(), "bindles-alienware-aurorar13".into());
        Self {
            name: name.into(),
            port: DEFAULT_PORT,
            peers,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// True when `to` names this PC (the name is matched without case).
    pub fn is_local(&self, to: &str) -> bool {
        to.trim().eq_ignore_ascii_case(&self.name)
    }

    /// Resolve a layer name to (door name on the target, Lan Mouse peer hint).
    /// Peers may be mapped by layer name or by their Lan Mouse hostname/IP.
    pub fn target(&self, to: &str) -> (String, String) {
        let cleaned = to.trim();
        let lower = cleaned.to_ascii_lowercase();
        if lower == self.name {
            return (self.name.clone(), self.name.clone());
        }
        if let Some(peer) = self.peers.get(&lower) {
            return (lower, peer.clone());
        }
        for (name, peer) in &self.peers {
            if peer.eq_ignore_ascii_case(cleaned) {
                return (name.clone(), peer.clone());
            }
        }
        (lower, cleaned.to_string())
    }
}

/// Request sent over the Lan Mouse data link on topic `flock.cmd`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DoorRequest {
    #[serde(default = "version_one")]
    pub v: u8,
    pub id: String,
    pub from: String,
    pub to: String,
    pub cmd: String,
    #[serde(default)]
    pub arg: String,
}

/// Answer sent over the Lan Mouse data link on topic `flock.reply`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DoorReply {
    #[serde(default = "version_one")]
    pub v: u8,
    pub id: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub time_ms: u64,
}

/// One JSON line request to the loopback door (127.0.0.1:4250).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalRequest {
    #[serde(default = "version_one")]
    pub v: u8,
    #[serde(default)]
    pub id: String,
    pub to: String,
    pub cmd: String,
    #[serde(default)]
    pub arg: String,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

/// One JSON line answer from the loopback door.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalResponse {
    pub v: u8,
    pub id: String,
    pub ok: bool,
    pub from: String,
    pub to: String,
    pub cmd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub time_ms: u64,
}

pub fn is_door_topic(topic: &str) -> bool {
    topic == TOPIC_CMD || topic == TOPIC_REPLY
}

/// Small plain commands. No shell, no files, no network: just these.
pub fn execute_local(local_name: &str, cmd: &str, _arg: &str) -> Result<String, String> {
    let command = cmd.trim().to_ascii_lowercase();
    if command.is_empty() || command.len() > MAX_CMD {
        return Err("command must be 1 to 32 letters".into());
    }
    match command.as_str() {
        "ping" => Ok("pong".into()),
        "name" => Ok(local_name.to_string()),
        "load" => Ok(cpu_load_text()),
        _ => Err(format!("unknown command `{cmd}`; try ping, name or load")),
    }
}

fn cpu_load_text() -> String {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    match cpu_percent() {
        Some(percent) => format!("cpu {percent}% ({cores} cores)"),
        None => format!("cpu unknown ({cores} cores)"),
    }
}

#[cfg(windows)]
fn cpu_percent() -> Option<u64> {
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    }
    fn value(ft: FileTime) -> u64 {
        ((ft.high as u64) << 32) | ft.low as u64
    }
    let (mut idle1, mut kernel1, mut user1) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    let (mut idle2, mut kernel2, mut user2) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    // SAFETY: the pointers point to valid, initialized FILETIME values.
    if unsafe { GetSystemTimes(&mut idle1, &mut kernel1, &mut user1) } == 0 {
        return None;
    }
    std::thread::sleep(Duration::from_millis(120));
    if unsafe { GetSystemTimes(&mut idle2, &mut kernel2, &mut user2) } == 0 {
        return None;
    }
    let idle = value(idle2).saturating_sub(value(idle1));
    let total = value(kernel2)
        .saturating_sub(value(kernel1))
        .saturating_add(value(user2).saturating_sub(value(user1)));
    if total == 0 {
        return None;
    }
    Some(total.saturating_sub(idle).saturating_mul(100) / total)
}

#[cfg(target_os = "linux")]
fn cpu_percent() -> Option<u64> {
    fn sample() -> Option<(u64, u64)> {
        let text = std::fs::read_to_string("/proc/stat").ok()?;
        let line = text.lines().find(|line| line.starts_with("cpu "))?;
        let values: Vec<u64> = line
            .split_whitespace()
            .skip(1)
            .filter_map(|part| part.parse().ok())
            .collect();
        if values.len() < 4 {
            return None;
        }
        let idle = values[3].saturating_add(values.get(4).copied().unwrap_or(0));
        let total = values.iter().sum();
        Some((total, idle))
    }
    let (total1, idle1) = sample()?;
    std::thread::sleep(Duration::from_millis(120));
    let (total2, idle2) = sample()?;
    let total = total2.saturating_sub(total1);
    let idle = idle2.saturating_sub(idle1);
    if total == 0 {
        return None;
    }
    Some(total.saturating_sub(idle).saturating_mul(100) / total)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn cpu_percent() -> Option<u64> {
    None
}

/// Spawn the loopback door inside the daemon. One JSON line per connection.
pub fn spawn_server(settings: DoorSettings) {
    tokio::task::spawn_local(async move {
        let addr = SocketAddr::from(([127, 0, 0, 1], settings.port));
        let mut listener = None;
        for _ in 0..20 {
            match TcpListener::bind(addr).await {
                Ok(bound) => {
                    listener = Some(bound);
                    break;
                }
                Err(e) => {
                    log::debug!("door: cannot bind {addr} yet: {e}");
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }
        }
        let Some(listener) = listener else {
            log::warn!("door: cannot listen on {addr}");
            return;
        };
        log::info!(
            "door: {} listening on 127.0.0.1:{}",
            settings.name,
            settings.port
        );
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let settings = settings.clone();
                    tokio::task::spawn_local(async move {
                        handle_connection(stream, settings).await;
                    });
                }
                Err(e) => {
                    log::warn!("door accept: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    });
}

fn error_response(
    id: &str,
    to: &str,
    cmd: &str,
    error: impl Into<String>,
    started: Instant,
) -> LocalResponse {
    LocalResponse {
        v: DOOR_VERSION,
        id: id.to_string(),
        ok: false,
        from: String::new(),
        to: to.to_string(),
        cmd: cmd.to_string(),
        answer: None,
        error: Some(error.into()),
        time_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
    }
}

async fn write_response(stream: &mut tokio::net::tcp::OwnedWriteHalf, response: &LocalResponse) {
    if let Ok(mut line) = serde_json::to_string(response) {
        line.push('\n');
        let _ = stream.write_all(line.as_bytes()).await;
        let _ = stream.flush().await;
    }
}

async fn handle_connection(stream: tokio::net::TcpStream, _settings: DoorSettings) {
    let started = Instant::now();
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    let read = tokio::time::timeout(Duration::from_secs(3), reader.read_line(&mut line)).await;
    let response = match read {
        Ok(Ok(n)) if n > 0 && line.len() <= MAX_LINE => {
            match serde_json::from_str::<LocalRequest>(&line) {
                Ok(request) => {
                    let to = request.to.trim().to_string();
                    let cmd = request.cmd.trim().to_string();
                    let id = if request.id.trim().is_empty() {
                        new_id()
                    } else {
                        request
                            .id
                            .trim()
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(MAX_ID)
                            .collect()
                    };
                    if request.v != DOOR_VERSION {
                        error_response(&id, &to, &cmd, "unsupported door version", started)
                    } else if to.is_empty() || to.len() > MAX_NAME {
                        error_response(&id, &to, &cmd, "missing or bad PC name", started)
                    } else if cmd.is_empty() || cmd.len() > MAX_CMD {
                        error_response(&id, &to, &cmd, "missing or bad command", started)
                    } else {
                        let timeout_ms = request
                            .timeout_ms
                            .unwrap_or(DEFAULT_TIMEOUT_MS)
                            .clamp(200, 30_000);
                        match door_request(&id, &to, &cmd, request.arg.trim(), timeout_ms).await {
                            Ok(reply) => LocalResponse {
                                v: DOOR_VERSION,
                                id: reply.id,
                                ok: reply.ok,
                                from: reply.from,
                                to: reply.to,
                                cmd,
                                answer: reply.answer,
                                error: reply.error,
                                time_ms: reply.time_ms,
                            },
                            Err(error) => error_response(&id, &to, &cmd, error, started),
                        }
                    }
                }
                Err(e) => error_response("", "", "", format!("bad request: {e}"), started),
            }
        }
        Ok(Ok(_)) => error_response("", "", "", "request line is too long", started),
        _ => error_response("", "", "", "no request line", started),
    };
    write_response(&mut write_half, &response).await;
}

async fn door_request(
    id: &str,
    to: &str,
    cmd: &str,
    arg: &str,
    timeout_ms: u64,
) -> Result<DoorReply, String> {
    let connect = tokio::time::timeout(
        Duration::from_millis(800),
        connect_async(Some(Duration::from_millis(700))),
    )
    .await
    .map_err(|_| "door is not running (Lan Mouse service did not answer)".to_string())?
    .map_err(|_| "door is not running (Lan Mouse service did not answer)".to_string())?;
    let (mut rx, mut tx) = connect;
    tx.request(FrontendRequest::Door {
        id: id.to_string(),
        to: to.to_string(),
        cmd: cmd.to_string(),
        arg: arg.to_string(),
    })
    .await
    .map_err(|e| format!("door request failed: {e}"))?;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        let wait = deadline.saturating_duration_since(tokio::time::Instant::now());
        if wait.is_zero() {
            return Err(format!("timeout: no answer from {to}"));
        }
        tokio::select! {
            _ = tokio::time::sleep(wait) => {
                return Err(format!("timeout: no answer from {to}"));
            }
            event = rx.next() => match event {
                Some(Ok(FrontendEvent::DoorReply {
                    id: reply_id,
                    from,
                    to: reply_to,
                    ok,
                    answer,
                    error,
                    time_ms,
                })) if reply_id == id => {
                    return Ok(DoorReply {
                        v: DOOR_VERSION,
                        id: reply_id,
                        from,
                        to: reply_to,
                        ok,
                        answer,
                        error,
                        time_ms,
                    });
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(format!("door connection error: {e}")),
                None => return Err("door connection closed".into()),
            }
        }
    }
}

/// `lan-mouse door <pc> <command> [arg] [--json]`
pub fn run_cli(config: &Config, args: DoorArgs) -> Result<(), String> {
    let settings = config.door_settings();
    let id = new_id();
    let timeout_ms = args.timeout.max(1).saturating_mul(1000).min(30_000);
    let request = LocalRequest {
        v: DOOR_VERSION,
        id,
        to: args.to.trim().to_string(),
        cmd: args.command.trim().to_string(),
        arg: args.arg.unwrap_or_default(),
        timeout_ms: Some(timeout_ms),
    };
    let mut line = serde_json::to_string(&request).map_err(|e| e.to_string())?;
    line.push('\n');
    let addr = SocketAddr::from(([127, 0, 0, 1], settings.port));
    let mut stream =
        TcpStream::connect_timeout(&addr, Duration::from_millis(900)).map_err(|_| {
            format!(
                "door is not running on 127.0.0.1:{} (start Lan Mouse)",
                settings.port
            )
        })?;
    let total = Duration::from_millis(timeout_ms + 1500);
    let _ = stream.set_read_timeout(Some(total));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream
        .write_all(line.as_bytes())
        .map_err(|e| format!("door write: {e}"))?;
    let _ = stream.flush();
    let mut reader = std::io::BufReader::new(stream);
    let mut response_line = String::new();
    reader
        .read_line(&mut response_line)
        .map_err(|e| format!("door read: {e}"))?;
    let response: LocalResponse =
        serde_json::from_str(response_line.trim()).map_err(|e| format!("bad door reply: {e}"))?;
    if args.json {
        println!(
            "{}",
            serde_json::to_string(&response).map_err(|e| e.to_string())?
        );
        if response.ok {
            Ok(())
        } else {
            Err(response.error.unwrap_or_else(|| "command failed".into()))
        }
    } else if response.ok {
        println!("{}", response.answer.unwrap_or_default());
        Ok(())
    } else {
        Err(response.error.unwrap_or_else(|| "command failed".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_map_to_the_three_pcs() {
        let asus = DoorSettings::for_host("ASUS-TUF-Z790");
        assert_eq!(asus.name, "asus");
        assert_eq!(
            asus.target("chicken"),
            ("chicken".into(), "bindles-alienware-aurorar13".into())
        );
        assert_eq!(asus.target("legion"), ("legion".into(), "LegionPC".into()));
        assert_eq!(asus.target("asus"), ("asus".into(), "asus".into()));
        assert_eq!(
            asus.target("bindles-alienware-aurorar13"),
            ("chicken".into(), "bindles-alienware-aurorar13".into())
        );
        assert_eq!(
            DoorSettings::for_host("bindles-alienware-aurorar13").name,
            "chicken"
        );
        assert_eq!(DoorSettings::for_host("LegionPC").name, "legion");
    }

    #[test]
    fn plain_commands_answer() {
        assert_eq!(execute_local("chicken", "ping", "").unwrap(), "pong");
        assert_eq!(execute_local("chicken", "name", "").unwrap(), "chicken");
        assert_eq!(execute_local("asus", "PING", "").unwrap(), "pong");
        assert!(
            execute_local("asus", "rm", "")
                .unwrap_err()
                .contains("unknown command")
        );
        assert!(execute_local("asus", "", "").is_err());
        let load = execute_local("asus", "load", "").unwrap();
        assert!(load.starts_with("cpu "), "{load}");
    }

    #[test]
    fn protocol_round_trips_through_json() {
        let request = DoorRequest {
            v: 1,
            id: "1-2".into(),
            from: "asus".into(),
            to: "chicken".into(),
            cmd: "ping".into(),
            arg: String::new(),
        };
        let text = serde_json::to_string(&request).unwrap();
        let back: DoorRequest = serde_json::from_str(&text).unwrap();
        assert_eq!(back, request);
        let reply = DoorReply {
            v: 1,
            id: "1-2".into(),
            from: "chicken".into(),
            to: "asus".into(),
            ok: true,
            answer: Some("pong".into()),
            error: None,
            time_ms: 4,
        };
        let text = serde_json::to_string(&reply).unwrap();
        let back: DoorReply = serde_json::from_str(&text).unwrap();
        assert_eq!(back, reply);
        assert!(is_door_topic(TOPIC_CMD));
        assert!(is_door_topic(TOPIC_REPLY));
        assert!(!is_door_topic("note"));
    }
}
