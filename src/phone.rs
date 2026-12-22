//! Phone page: a tiny local web page for phones on the same Wi-Fi.
//!
//! The page lets a phone send one short prompt to the default coding agent
//! on this PC. On Omarchy that is `omarchy agent prompt <text>`, which opens
//! the default agent with the prompt. The page runs on a token-protected path
//! on LAN TCP port 8787 (change the port in `phone.toml` if needed). It
//! exposes no other command and no files.
//!
//! The page does not ring a phone or read its GPS. The Find button in the
//! Command Center opens the phone's own finder service (Google Find My Device
//! or Apple Find My) for that.

use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    net::{IpAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::config::PhoneArgs;

pub const DEFAULT_PORT: u16 = 8787;
pub const MAX_PROMPT_BYTES: usize = 2000;
const MAX_HEAD_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 4096;
const MAX_CONNECTIONS: usize = 24;
const RATE_LIMIT: usize = 8;
const RATE_WINDOW: Duration = Duration::from_secs(60);
const MAX_NOTE_CHARS: usize = 500;
const FEED_LIMIT: usize = 8;

const PHONE_CSS: &str = r#"
* { box-sizing: border-box; }
html, body { margin: 0; padding: 0; background: #0e1116; color: #e6e8eb; }
body { font-family: system-ui, -apple-system, 'Segoe UI', sans-serif; line-height: 1.45; }
main { max-width: 520px; margin: 0 auto; padding: 22px 16px 36px; }
.top { margin-bottom: 18px; }
.pill { display: inline-block; font-size: 11px; font-weight: 700; letter-spacing: 0.08em; color: #60a5fa; background: #142033; border-radius: 999px; padding: 4px 10px; margin-bottom: 10px; }
h1 { font-size: 28px; line-height: 1.15; margin: 0 0 6px; }
.sub { margin: 0; color: #8b93a1; font-size: 14px; }
.card { background: #171b22; border: 1px solid #232a36; border-radius: 16px; padding: 16px; }
.feed-card { margin-bottom: 14px; padding: 14px 16px; }
.feed-head { display: flex; justify-content: space-between; align-items: center; margin-bottom: 8px; font-size: 13px; font-weight: 700; color: #a9b2c3; }
.live { font-size: 10px; letter-spacing: 0.08em; color: #3ddc84; background: #12301f; border-radius: 999px; padding: 2px 8px; }
.feed { list-style: none; margin: 0; padding: 0; max-height: 190px; overflow-y: auto; display: flex; flex-direction: column; gap: 8px; }
.feed li { border-top: 1px solid #232a36; padding-top: 8px; }
.feed li:first-child { border-top: none; padding-top: 0; }
.feed .meta { font-size: 11px; color: #8b93a1; margin-bottom: 2px; }
.feed .text { font-size: 14px; color: #e6e8eb; overflow-wrap: anywhere; }
.feed .empty { color: #8b93a1; font-size: 13px; border-top: none; padding-top: 0; }
label { display: block; font-size: 13px; color: #a9b2c3; margin-bottom: 8px; }
textarea { width: 100%; min-height: 132px; resize: vertical; background: #1b2029; color: #e6e8eb; border: 1px solid #2e3645; border-radius: 10px; padding: 12px; font: inherit; font-size: 16px; }
textarea:focus { outline: none; border-color: #3b82f6; }
button { width: 100%; margin-top: 12px; min-height: 52px; border: 1px solid #3b82f6; border-radius: 10px; background: #2563eb; color: #fff; font: inherit; font-size: 16px; font-weight: 700; }
button:active { background: #1d4ed8; }
.ok { background: #12301f; color: #3ddc84; border-radius: 10px; padding: 10px 12px; margin-bottom: 12px; font-size: 14px; font-weight: 600; }
.err { background: #3a1d1d; color: #f87171; border-radius: 10px; padding: 10px 12px; margin-bottom: 12px; font-size: 14px; font-weight: 600; }
.note-card { margin-top: 12px; padding: 14px 16px; }
.note-form label { margin-bottom: 8px; }
.note-row { display: flex; gap: 8px; }
.note-row input { flex: 1; min-width: 0; background: #1b2029; color: #e6e8eb; border: 1px solid #2e3645; border-radius: 10px; padding: 10px 12px; font: inherit; font-size: 16px; }
.note-row input:focus { outline: none; border-color: #3b82f6; }
button.ghost { width: auto; margin-top: 0; min-height: 46px; padding: 0 16px; background: #202531; border-color: #2c3340; font-size: 14px; white-space: nowrap; }
button.ghost:active { background: #2b3344; }
.hint { color: #8b93a1; font-size: 12px; margin: 14px 2px 0; }
"#;

const PHONE_JS: &str = r#"
(function () {
  const list = document.getElementById('feed');
  const base = location.pathname.replace(/\/$/, '');
  async function loadFeed() {
    try {
      const res = await fetch(base + '/feed.json', { cache: 'no-store' });
      if (!res.ok) return;
      const items = await res.json();
      if (!Array.isArray(items)) return;
      list.textContent = '';
      if (!items.length) {
        const empty = document.createElement('li');
        empty.className = 'empty';
        empty.textContent = 'No messages yet. Send one from the PC or below.';
        list.appendChild(empty);
        return;
      }
      for (const m of items) {
        const li = document.createElement('li');
        const meta = document.createElement('div');
        meta.className = 'meta';
        meta.textContent = (m.time || '') + '  ' + (m.direction === 'out' ? 'You' : (m.from || 'PC'));
        const text = document.createElement('div');
        text.className = 'text';
        text.textContent = m.text || '';
        li.appendChild(meta);
        li.appendChild(text);
        list.appendChild(li);
      }
      list.scrollTop = list.scrollHeight;
    } catch (err) {}
  }
  loadFeed();
  setInterval(loadFeed, 1500);
})();
"#;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PhoneConfig {
    /// TCP port for the phone page on the LAN.
    pub port: u16,
    /// Secret path segment for the phone page.
    pub token: String,
    /// Optional agent command (program and args; the prompt is added last).
    /// Empty uses the default Omarchy agent.
    pub agent: String,
}

impl Default for PhoneConfig {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            token: String::new(),
            agent: String::new(),
        }
    }
}

pub fn config_path(config_dir: &Path) -> PathBuf {
    config_dir.join("phone.toml")
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub fn generate_token() -> String {
    #[cfg(unix)]
    {
        if let Ok(mut file) = fs::File::open("/dev/urandom") {
            let mut buf = [0u8; 8];
            if file.read_exact(&mut buf).is_ok() {
                return hex(&buf);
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

fn sanitize_token(token: &str) -> Option<String> {
    let clean: String = token
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if clean.len() >= 8 { Some(clean) } else { None }
}

pub fn save(config_dir: &Path, cfg: &PhoneConfig) -> Result<(), String> {
    fs::create_dir_all(config_dir).map_err(|e| format!("create config dir: {e}"))?;
    let body = toml::to_string(cfg).map_err(|e| format!("encode phone.toml: {e}"))?;
    let text = format!(
        "# Lan Mouse phone page. Open the URL from `lan-mouse phone` on your phone.\n\
         # Keep the token private: anyone with the URL can send prompts to your agent.\n\
         {body}"
    );
    let path = config_path(config_dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| format!("write phone.toml: {e}"))?;
        file.write_all(text.as_bytes())
            .map_err(|e| format!("write phone.toml: {e}"))?;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(&path, text).map_err(|e| format!("write phone.toml: {e}"))
    }
}

pub fn load_or_create(config_dir: &Path) -> Result<PhoneConfig, String> {
    let path = config_path(config_dir);
    let existed = path.exists();
    let mut cfg = fs::read_to_string(&path)
        .ok()
        .and_then(|text| toml::from_str::<PhoneConfig>(&text).ok())
        .unwrap_or_default();
    let mut changed = !existed;
    if cfg.port == 0 {
        cfg.port = DEFAULT_PORT;
        changed = true;
    }
    match sanitize_token(&cfg.token) {
        Some(token) => {
            if token != cfg.token {
                cfg.token = token;
                changed = true;
            }
        }
        None => {
            cfg.token = generate_token();
            changed = true;
        }
    }
    if changed {
        save(config_dir, &cfg)?;
    }
    if existed {
        // Keep the token private even if the file was copied or edited with
        // loose permissions.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = fs::metadata(&path) {
                if meta.permissions().mode() & 0o077 != 0 {
                    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
                }
            }
        }
    }
    Ok(cfg)
}

pub fn page_host() -> String {
    match crate::discover::local_ip() {
        Some(IpAddr::V4(ip)) => ip.to_string(),
        Some(IpAddr::V6(ip)) => format!("[{ip}]"),
        None => "127.0.0.1".to_string(),
    }
}

pub fn page_url(host: &str, cfg: &PhoneConfig) -> String {
    format!("http://{host}:{}/{}/", cfg.port, cfg.token)
}

fn find_in_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|cand| cand.is_file())
}

pub fn agent_label(cfg: &PhoneConfig) -> String {
    let custom = cfg.agent.trim();
    if !custom.is_empty() {
        return custom.to_string();
    }
    if find_in_path("omarchy").is_some() {
        "Omarchy default agent".to_string()
    } else {
        "no agent set".to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCommand {
    pub program: String,
    pub args: Vec<String>,
    pub label: String,
}

pub fn agent_command(
    cfg: &PhoneConfig,
    prompt: &str,
    omarchy: bool,
) -> Result<AgentCommand, String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("Type a prompt first.".to_string());
    }
    if prompt.len() > MAX_PROMPT_BYTES {
        return Err(format!(
            "Prompt is too long. Keep it under {MAX_PROMPT_BYTES} bytes."
        ));
    }
    let custom = cfg.agent.trim();
    if !custom.is_empty() {
        let mut parts = custom.split_whitespace();
        let program = parts
            .next()
            .ok_or_else(|| "agent command is empty".to_string())?
            .to_string();
        let mut args: Vec<String> = parts.map(str::to_string).collect();
        args.push(prompt.to_string());
        return Ok(AgentCommand {
            label: custom.to_string(),
            program,
            args,
        });
    }
    if omarchy {
        return Ok(AgentCommand {
            program: "omarchy".to_string(),
            args: vec!["agent".into(), "prompt".into(), prompt.to_string()],
            label: "Omarchy default agent".to_string(),
        });
    }
    Err("No agent is set. Install Omarchy or set `agent` in phone.toml.".to_string())
}

fn send_prompt(cfg: &PhoneConfig, prompt: &str) -> Result<String, String> {
    let cmd = agent_command(cfg, prompt, find_in_path("omarchy").is_some())?;
    let mut child = Command::new(&cmd.program)
        .args(&cmd.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start the agent: {e}"))?;
    log::info!(
        "phone page sent a prompt to the agent ({} bytes)",
        prompt.trim().len()
    );
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(cmd.label)
}

pub fn url_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(hi), Some(lo)) = (hi, lo) {
                    out.push((hi * 16 + lo) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn form_field(body: &str, name: &str) -> Option<String> {
    for pair in body.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if url_decode(key) == name {
            return Some(url_decode(value));
        }
    }
    None
}

pub fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn rate_allows(times: &mut Vec<Instant>, now: Instant) -> bool {
    times.retain(|t| now.saturating_duration_since(*t) < RATE_WINDOW);
    if times.len() >= RATE_LIMIT {
        false
    } else {
        times.push(now);
        true
    }
}

fn allow_rate(rate: &Mutex<Vec<Instant>>) -> bool {
    let Ok(mut times) = rate.lock() else {
        return false;
    };
    rate_allows(&mut times, Instant::now())
}

struct Request {
    method: String,
    target: String,
    body: Vec<u8>,
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    let head_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HEAD_BYTES {
            return None;
        }
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.lines();
    let mut parts = lines.next()?.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            if key.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse::<usize>().ok()?;
            }
        }
    }
    if content_length > MAX_BODY_BYTES {
        return None;
    }
    let body_start = (head_end + 4).min(buf.len());
    let mut body = buf[body_start..].to_vec();
    while body.len() < content_length {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
        if body.len() >= MAX_BODY_BYTES {
            body.truncate(MAX_BODY_BYTES);
            break;
        }
    }
    body.truncate(content_length.min(MAX_BODY_BYTES));
    Some(Request {
        method,
        target,
        body,
    })
}

fn response_with(
    code: u16,
    reason: &str,
    content_type: &str,
    body: &str,
    headers: &[(&str, &str)],
) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 {code} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         Cache-Control: no-store\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\n",
        body.len()
    );
    for (key, value) in headers {
        out.push_str(&format!("{key}: {value}\r\n"));
    }
    out.push_str("\r\n");
    out.push_str(body);
    out.into_bytes()
}

fn response(code: u16, reason: &str, content_type: &str, body: &str) -> Vec<u8> {
    response_with(code, reason, content_type, body, &[])
}

fn html_page(
    code: u16,
    cfg: &PhoneConfig,
    message: Option<&str>,
    error: Option<&str>,
    value: &str,
) -> Vec<u8> {
    let host = html_escape(&crate::handoff::local_name());
    let agent = html_escape(&agent_label(cfg));
    let banner = match (message, error) {
        (Some(text), _) => format!("<div class=\"ok\">{}</div>", html_escape(text)),
        (None, Some(text)) => format!("<div class=\"err\">{}</div>", html_escape(text)),
        _ => String::new(),
    };
    let value = html_escape(value);
    let body = format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="theme-color" content="#0e1116">
<title>Lan Mouse Phone</title>
<style>{css}</style>
</head>
<body>
<main>
<div class="top">
<span class="pill">LAN MOUSE PHONE</span>
<h1>Your desk</h1>
<p class="sub">From your phone to {host} and all linked PCs.</p>
</div>
<div class="card feed-card">
<div class="feed-head"><span>Desk messages</span><span class="live">LIVE</span></div>
<ul id="feed" class="feed"><li class="empty">Loading messages...</li></ul>
</div>
{banner}
<div class="card">
<form method="post" action="/{token}/send" autocomplete="off">
<label for="prompt">Send a prompt to the agent</label>
<textarea id="prompt" name="prompt" maxlength="2000" required autofocus placeholder="For example: Check the build and fix the first error">{value}</textarea>
<button type="submit">Send prompt</button>
</form>
</div>
<div class="card note-card">
<form method="post" action="/{token}/note" class="note-form" autocomplete="off">
<label for="note">Quick note to all PCs</label>
<div class="note-row">
<input id="note" name="note" maxlength="500" required placeholder="For example: On my way">
<button type="submit" class="ghost">Send note</button>
</div>
</form>
</div>
<p class="hint">Prompts go to: {agent}. Notes show on every linked PC and in this feed. Works only at home while Lan Mouse runs. Keep the link private.</p>
</main>
<script>{js}</script>
</body>
</html>
"##,
        css = PHONE_CSS,
        js = PHONE_JS,
        host = host,
        banner = banner,
        token = cfg.token,
        value = value,
        agent = agent,
    );
    response_with(
        code,
        if code == 200 {
            "OK"
        } else if code == 400 {
            "Bad Request"
        } else if code == 429 {
            "Too Many Requests"
        } else {
            "Error"
        },
        "text/html; charset=utf-8",
        &body,
        &[],
    )
}

fn parse_linked_peers(json: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut list: Vec<serde_json::Value> = Vec::new();
    if let Some(peers) = v.get("peers").and_then(|p| p.as_array()) {
        list.extend(peers.iter().cloned());
    }
    if list.is_empty() {
        if let Some(peer) = v.get("peer").filter(|p| !p.is_null()) {
            list.push(peer.clone());
        }
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for p in list {
        let connected = p
            .get("connected")
            .and_then(|b| b.as_bool())
            .unwrap_or(false)
            || p.get("active").and_then(|b| b.as_bool()).unwrap_or(false);
        if !connected {
            continue;
        }
        let name = p
            .get("name")
            .and_then(|n| n.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .or_else(|| {
                p.get("ip")
                    .and_then(|n| n.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_string)
            });
        if let Some(name) = name {
            if seen.insert(name.clone()) {
                out.push(name);
            }
        }
    }
    out
}

fn linked_peer_names(exe: &Path) -> Result<Vec<String>, String> {
    let out = Command::new(exe)
        .args(["status", "--json"])
        .output()
        .map_err(|e| format!("Could not read linked PCs: {e}"))?;
    if !out.status.success() {
        return Err("Could not read linked PCs. Try Repair this PC.".to_string());
    }
    Ok(parse_linked_peers(&String::from_utf8_lossy(&out.stdout)))
}

fn send_note_all(note: &str) -> Result<String, String> {
    let exe = crate::current_exe().unwrap_or_else(|_| PathBuf::from("lan-mouse"));
    let peers = linked_peer_names(&exe)?;
    if peers.is_empty() {
        return Err("No linked PC is online. Pair or repair the PC first.".to_string());
    }
    let mut ok = 0usize;
    let mut errors = Vec::new();
    for target in &peers {
        match Command::new(&exe)
            .args(["send", "--to", target, "--topic", "note", "--", note])
            .output()
        {
            Ok(out) if out.status.success() => ok += 1,
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                errors.push(if err.is_empty() {
                    format!("{target}: send failed")
                } else {
                    format!("{target}: {err}")
                });
            }
            Err(e) => errors.push(format!("{target}: {e}")),
        }
    }
    if ok == 0 {
        return Err(errors
            .first()
            .cloned()
            .unwrap_or_else(|| "Could not send the note.".to_string()));
    }
    log::info!("phone page sent a note to {ok} PC(s)");
    Ok(format!(
        "Note sent to {ok} of {} linked PC(s).",
        peers.len()
    ))
}

fn route(req: &Request, cfg: &PhoneConfig, rate: &Mutex<Vec<Instant>>) -> Vec<u8> {
    let (path, query) = req.target.split_once('?').unwrap_or((&req.target, ""));
    let page_path = format!("/{}/", cfg.token);
    let bare_path = format!("/{}", cfg.token);
    let send_path = format!("/{}/send", cfg.token);
    let note_path = format!("/{}/note", cfg.token);
    let feed_path = format!("/{}/feed.json", cfg.token);

    if req.method == "GET" && path == "/favicon.ico" {
        return response(204, "No Content", "text/plain", "");
    }
    if req.method == "GET" && path == feed_path {
        let body = serde_json::to_string(&crate::desk::recent(FEED_LIMIT))
            .unwrap_or_else(|_| "[]".to_string());
        return response_with(
            200,
            "OK",
            "application/json; charset=utf-8",
            &body,
            &[("Cache-Control", "no-store")],
        );
    }
    if req.method == "GET" && (path == page_path || path == bare_path) {
        let sent = query.split('&').any(|kv| kv == "sent=1");
        let noted = query.split('&').any(|kv| kv == "noted=1");
        let message = if sent {
            Some("Prompt sent to the agent.")
        } else if noted {
            Some("Note sent to all linked PCs.")
        } else {
            None
        };
        return html_page(200, cfg, message, None, "");
    }
    if req.method == "POST" && path == send_path {
        let body = String::from_utf8_lossy(&req.body);
        let prompt = form_field(&body, "prompt").unwrap_or_default();
        let trimmed = prompt.trim();
        if trimmed.is_empty() {
            return html_page(400, cfg, None, Some("Type a prompt first."), "");
        }
        if trimmed.len() > MAX_PROMPT_BYTES {
            return html_page(
                400,
                cfg,
                None,
                Some("Prompt is too long. Keep it under 2000 bytes."),
                trimmed,
            );
        }
        if !allow_rate(rate) {
            return html_page(
                429,
                cfg,
                None,
                Some("Too many messages. Wait a minute and try again."),
                trimmed,
            );
        }
        return match send_prompt(cfg, trimmed) {
            Ok(_) => response_with(
                303,
                "See Other",
                "text/plain",
                "",
                &[("Location", &format!("/{}/?sent=1", cfg.token))],
            ),
            Err(err) => html_page(500, cfg, None, Some(&err), trimmed),
        };
    }
    if req.method == "POST" && path == note_path {
        let body = String::from_utf8_lossy(&req.body);
        let note = form_field(&body, "note").unwrap_or_default();
        let trimmed = note.trim();
        if trimmed.is_empty() {
            return html_page(400, cfg, None, Some("Type a note first."), "");
        }
        if trimmed.chars().count() > MAX_NOTE_CHARS {
            return html_page(
                400,
                cfg,
                None,
                Some("Note is too long. Keep it under 500 characters."),
                "",
            );
        }
        if !allow_rate(rate) {
            return html_page(
                429,
                cfg,
                None,
                Some("Too many messages. Wait a minute and try again."),
                "",
            );
        }
        return match send_note_all(trimmed) {
            Ok(_) => response_with(
                303,
                "See Other",
                "text/plain",
                "",
                &[("Location", &format!("/{}/?noted=1", cfg.token))],
            ),
            Err(err) => html_page(500, cfg, None, Some(&err), ""),
        };
    }
    if req.method == "GET" || req.method == "POST" {
        response(404, "Not Found", "text/plain; charset=utf-8", "Not found")
    } else {
        response(
            405,
            "Method Not Allowed",
            "text/plain; charset=utf-8",
            "Method not allowed",
        )
    }
}

fn handle_conn(
    mut stream: TcpStream,
    cfg: &PhoneConfig,
    config_dir: &Path,
    rate: &Mutex<Vec<Instant>>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let Some(req) = read_request(&mut stream) else {
        return;
    };
    let fresh = load_or_create(config_dir).unwrap_or_else(|_| cfg.clone());
    let reply = route(&req, &fresh, rate);
    let _ = stream.write_all(&reply);
    let _ = stream.flush();
}

/// Start the phone page listener in the background. Returns immediately; a
/// bind error is logged and does not stop the Lan Mouse daemon.
///
/// The listener runs only when `persistent` is true or the session extras
/// flag is on. Turning extras off closes the listening socket after the
/// current accept loop notices the flag.
pub fn spawn_server(config_dir: &Path, persistent: bool) {
    let dir = config_dir.to_path_buf();
    let spawn = std::thread::Builder::new()
        .name("phone-page".into())
        .spawn(move || {
            let mut last_bind_log = Instant::now() - Duration::from_secs(60);
            loop {
                if !persistent && !crate::extras::is_on() {
                    std::thread::sleep(Duration::from_millis(400));
                    continue;
                }
                let cfg = match load_or_create(&dir) {
                    Ok(cfg) => cfg,
                    Err(err) => {
                        log::error!("phone page: {err}");
                        std::thread::sleep(Duration::from_secs(5));
                        continue;
                    }
                };
                let listener = match TcpListener::bind(("0.0.0.0", cfg.port)) {
                    Ok(listener) => listener,
                    Err(err) => {
                        if last_bind_log.elapsed() >= Duration::from_secs(30) {
                            log::error!("phone page: cannot listen on port {}: {err}", cfg.port);
                            last_bind_log = Instant::now();
                        }
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    }
                };
                if let Err(err) = listener.set_nonblocking(true) {
                    log::error!("phone page: cannot set nonblocking: {err}");
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
                log::info!(
                    "phone page listening on port {} (link: run `lan-mouse phone`)",
                    cfg.port
                );
                let cfg = Arc::new(cfg);
                let rate = Arc::new(Mutex::new(Vec::new()));
                let active = Arc::new(AtomicUsize::new(0));
                while persistent || crate::extras::is_on() {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            let used = active.fetch_add(1, Ordering::SeqCst);
                            if used >= MAX_CONNECTIONS {
                                active.fetch_sub(1, Ordering::SeqCst);
                                continue;
                            }
                            let cfg = Arc::clone(&cfg);
                            let rate = Arc::clone(&rate);
                            let dir = dir.clone();
                            let active_worker = Arc::clone(&active);
                            let worker = std::thread::Builder::new()
                                .name("phone-http".into())
                                .spawn(move || {
                                    handle_conn(stream, &cfg, &dir, &rate);
                                    active_worker.fetch_sub(1, Ordering::SeqCst);
                                });
                            if worker.is_err() {
                                active.fetch_sub(1, Ordering::SeqCst);
                            }
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(120));
                        }
                        Err(err) => {
                            log::warn!("phone page accept: {err}");
                            break;
                        }
                    }
                }
                log::info!("phone page stopped");
            }
        });
    if let Err(err) = spawn {
        log::error!("phone page: cannot start thread: {err}");
    }
}

pub fn run(args: PhoneArgs, config_dir: &Path) -> Result<(), String> {
    let cfg = load_or_create(config_dir)?;
    let url = page_url(&page_host(), &cfg);
    let label = agent_label(&cfg);
    if args.json {
        let value = serde_json::json!({
            "url": url,
            "port": cfg.port,
            "agent": label,
        });
        println!(
            "{}",
            serde_json::to_string(&value).map_err(|e| e.to_string())?
        );
    } else {
        println!("Phone page: {url}");
        println!("Open it on your phone on the same Wi-Fi, then bookmark it.");
        println!("Prompts go to: {label}.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> PhoneConfig {
        PhoneConfig {
            port: 8787,
            token: "abcd1234".into(),
            agent: String::new(),
        }
    }

    #[test]
    fn tokens_are_hex_and_bad_tokens_are_replaced() {
        let token = generate_token();
        assert_eq!(token.len(), 16);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(sanitize_token("short").is_none());
        assert_eq!(
            sanitize_token(" /ab12-cd_34/ "),
            Some("ab12-cd_34".to_string())
        );
    }

    #[test]
    fn url_has_host_port_and_token() {
        assert_eq!(
            page_url("10.0.0.157", &cfg()),
            "http://10.0.0.157:8787/abcd1234/"
        );
    }

    #[test]
    fn omarchy_default_agent_command() {
        let cmd = agent_command(&cfg(), "  fix the build  ", true).unwrap();
        assert_eq!(cmd.program, "omarchy");
        assert_eq!(cmd.args, vec!["agent", "prompt", "fix the build"]);
        assert_eq!(cmd.label, "Omarchy default agent");
    }

    #[test]
    fn custom_agent_gets_prompt_as_last_arg() {
        let cfg = PhoneConfig {
            agent: "codex --yolo".into(),
            ..cfg()
        };
        let cmd = agent_command(&cfg, "hello world", true).unwrap();
        assert_eq!(cmd.program, "codex");
        assert_eq!(cmd.args, vec!["--yolo", "hello world"]);
        assert_eq!(cmd.label, "codex --yolo");
    }

    #[test]
    fn prompt_checks_and_missing_agent() {
        let cfg = cfg();
        assert!(agent_command(&cfg, "   ", true).is_err());
        assert!(agent_command(&cfg, &"x".repeat(MAX_PROMPT_BYTES + 1), true).is_err());
        assert!(agent_command(&cfg, "hi", false).is_err());
    }

    #[test]
    fn form_decoding_handles_unicode_and_plus() {
        assert_eq!(url_decode("hello+world%21"), "hello world!");
        assert_eq!(url_decode("%E4%BD%A0%E5%A5%BD"), "你好");
        assert_eq!(url_decode("100%"), "100%");
        let body = "prompt=fix+the+build%21&other=1";
        assert_eq!(
            form_field(body, "prompt").as_deref(),
            Some("fix the build!")
        );
        assert_eq!(form_field(body, "missing"), None);
    }

    #[test]
    fn html_is_escaped() {
        assert_eq!(
            html_escape("<script>&\"'"),
            "&lt;script&gt;&amp;&quot;&#39;"
        );
    }

    #[test]
    fn rate_limit_blocks_after_cap() {
        let base = Instant::now();
        let mut times = Vec::new();
        for i in 0..RATE_LIMIT {
            assert!(rate_allows(
                &mut times,
                base + Duration::from_secs(i as u64)
            ));
        }
        assert!(!rate_allows(&mut times, base + Duration::from_secs(10)));
        assert!(rate_allows(
            &mut times,
            base + RATE_WINDOW + Duration::from_secs(20)
        ));
    }

    #[test]
    fn config_roundtrip_keeps_token() {
        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-phone-test-{}-{}",
            std::process::id(),
            generate_token()
        ));
        let _ = fs::remove_dir_all(&dir);
        let first = load_or_create(&dir).unwrap();
        assert_eq!(first.port, DEFAULT_PORT);
        assert_eq!(first.token.len(), 16);
        let second = load_or_create(&dir).unwrap();
        assert_eq!(first, second);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn loose_phone_file_becomes_0600() {
        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-phone-perm-test-{}-{}",
            std::process::id(),
            generate_token()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = config_path(&dir);
        fs::write(&path, "port = 8787\ntoken = \"abcd1234\"\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            let loaded = load_or_create(&dir).unwrap();
            assert_eq!(loaded.token, "abcd1234");
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn page_requires_token_and_has_form() {
        let cfg = cfg();
        let rate = Mutex::new(Vec::new());
        let req = |method: &str, target: &str| Request {
            method: method.into(),
            target: target.into(),
            body: Vec::new(),
        };
        let page =
            String::from_utf8_lossy(&route(&req("GET", "/abcd1234/"), &cfg, &rate)).into_owned();
        assert!(page.starts_with("HTTP/1.1 200 OK"));
        assert!(page.contains("Send prompt"));
        assert!(page.contains("action=\"/abcd1234/send\""));
        assert!(page.contains("id=\"feed\""));
        assert!(page.contains("Desk messages"));
        assert!(page.contains("action=\"/abcd1234/note\""));
        assert!(page.contains("Quick note to all PCs"));
        let feed = String::from_utf8_lossy(&route(&req("GET", "/abcd1234/feed.json"), &cfg, &rate))
            .into_owned();
        assert!(feed.starts_with("HTTP/1.1 200 OK"));
        assert!(feed.contains("application/json"));
        let wrong =
            String::from_utf8_lossy(&route(&req("GET", "/wrong/"), &cfg, &rate)).into_owned();
        assert!(wrong.starts_with("HTTP/1.1 404"));
        let icon =
            String::from_utf8_lossy(&route(&req("GET", "/favicon.ico"), &cfg, &rate)).into_owned();
        assert!(icon.starts_with("HTTP/1.1 204"));
    }

    #[test]
    fn note_route_rejects_empty_and_long() {
        let cfg = cfg();
        let rate = Mutex::new(Vec::new());
        let req = |body: String| Request {
            method: "POST".into(),
            target: "/abcd1234/note".into(),
            body: body.into_bytes(),
        };
        let empty =
            String::from_utf8_lossy(&route(&req("note=+".into()), &cfg, &rate)).into_owned();
        assert!(empty.starts_with("HTTP/1.1 400"));
        assert!(empty.contains("Type a note first."));
        let long = format!("note={}", "x".repeat(MAX_NOTE_CHARS + 1));
        let resp = String::from_utf8_lossy(&route(&req(long), &cfg, &rate)).into_owned();
        assert!(resp.starts_with("HTTP/1.1 400"));
        assert!(resp.contains("Note is too long"));
    }

    #[test]
    fn linked_peers_parse_only_online() {
        let json = r#"{"peers":[
            {"name":"ASUS-TUF-Z790","ip":"10.0.0.184","connected":true,"active":true},
            {"name":"offline-pc","ip":"10.0.0.90","connected":false,"active":false},
            {"name":"","ip":"10.0.0.91","connected":true,"active":false}
        ]}"#;
        assert_eq!(
            parse_linked_peers(json),
            vec!["ASUS-TUF-Z790".to_string(), "10.0.0.91".to_string()]
        );
        let old = r#"{"peer":{"name":"OLD-PC","connected":true}}"#;
        assert_eq!(parse_linked_peers(old), vec!["OLD-PC".to_string()]);
        assert!(parse_linked_peers("not json").is_empty());
    }
}
