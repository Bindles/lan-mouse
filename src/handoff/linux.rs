//! Linux (Hyprland) side of window handoff.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    net::{SocketAddr, TcpListener as StdTcpListener, ToSocketAddrs, UdpSocket},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    rc::Rc,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc as std_mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use futures::StreamExt;
use input_emulation::{Backend as EmuBackend, InputEmulation};
use input_event::{BTN_LEFT, BTN_MIDDLE, BTN_RIGHT, Event, KeyboardEvent, PointerEvent};
use serde_json::Value;
use tokio::{
    io::{ReadHalf, WriteHalf},
    net::{TcpListener, TcpStream},
    sync::{mpsc as tok_sync_mpsc, watch},
};
use tokio_rustls::client::TlsStream as ClientTlsStream;

use super::{
    Auth, DEFAULT_OFFER_PORT, HandoffConfig, HandoffTarget, is_allowed, local_name,
    proto::{self, EncodedFrame, Hello, Input, Msg, Offer, ViewerFrame, ViewerInput, ViewerUpdate},
    tls,
};

const EMU_HANDLE: u64 = 1;
const EVDEV_LEFT: u32 = BTN_LEFT;
const EVDEV_RIGHT: u32 = BTN_RIGHT;
const EVDEV_MIDDLE: u32 = BTN_MIDDLE;

#[derive(Clone, Debug)]
struct HyprWindow {
    address: String,
    class: String,
    initial_class: String,
    title: String,
    pid: u32,
    at: (i32, i32),
    size: (u32, u32),
    floating: bool,
    workspace: String,
    focus_history: i64,
    fullscreen: Value,
}

impl HyprWindow {
    fn from_json(v: &Value) -> Option<Self> {
        let address = v.get("address")?.as_str()?.to_string();
        let at = v.get("at")?.as_array()?;
        let size = v.get("size")?.as_array()?;
        Some(Self {
            address,
            class: v
                .get("class")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            initial_class: v
                .get("initialClass")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            title: v
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            pid: v.get("pid").and_then(Value::as_u64).unwrap_or(0) as u32,
            at: (
                at.first().and_then(Value::as_i64).unwrap_or(0) as i32,
                at.get(1).and_then(Value::as_i64).unwrap_or(0) as i32,
            ),
            size: (
                size.first().and_then(Value::as_u64).unwrap_or(0) as u32,
                size.get(1).and_then(Value::as_u64).unwrap_or(0) as u32,
            ),
            floating: v.get("floating").and_then(Value::as_bool).unwrap_or(false),
            workspace: v
                .get("workspace")
                .and_then(|w| w.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            focus_history: v
                .get("focusHistoryID")
                .and_then(Value::as_i64)
                .unwrap_or(99),
            fullscreen: v.get("fullscreen").cloned().unwrap_or(Value::Bool(false)),
        })
    }

    fn proc_name(&self) -> String {
        if self.pid == 0 {
            return String::new();
        }
        fs::read_to_string(format!("/proc/{}/comm", self.pid))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    }

    fn allowed(&self, cfg: &HandoffConfig) -> bool {
        let proc = self.proc_name();
        is_allowed(&cfg.allow, &[&self.class, &self.initial_class, &proc])
    }
}

/// Send one request to the Hyprland IPC socket. Returns None when the socket
/// is missing or busy, so the caller can fall back to the `hyprctl` binary.
fn socket_request(req: &str) -> Option<String> {
    let path = hypr_socket()?;
    let mut stream = UnixStream::connect(path).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_millis(600)))
        .ok();
    stream
        .set_write_timeout(Some(Duration::from_millis(600)))
        .ok();
    use std::io::Write;
    stream.write_all(req.as_bytes()).ok()?;
    stream.shutdown(std::net::Shutdown::Write).ok();
    let mut out = String::new();
    stream.read_to_string(&mut out).ok()?;
    Some(out.trim().to_string())
}

fn run_hypr(args: &[&str]) -> Result<String, String> {
    // Use the Hyprland IPC socket for the hot queries. It skips a process
    // spawn on every watcher poll and keeps the handoff service close to idle.
    let request = match args {
        ["cursorpos"] => Some("cursorpos".to_string()),
        ["-j", "clients"] => Some("j/clients".to_string()),
        ["-j", "monitors"] => Some("j/monitors".to_string()),
        ["-j", "activewindow"] => Some("j/activewindow".to_string()),
        ["eval", code] => Some(format!("eval {code}")),
        _ => None,
    };
    if let Some(request) = request {
        if let Some(stdout) = socket_request(&request) {
            if stdout.starts_with("error:") || stdout.contains("unknown request") {
                return Err(format!("hyprctl {}: {stdout}", args.join(" ")));
            }
            return Ok(stdout);
        }
    }
    let out = Command::new("hyprctl")
        .args(args)
        .output()
        .map_err(|e| format!("hyprctl: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !out.status.success() {
        return Err(format!(
            "hyprctl {} failed: {stdout} {stderr}",
            args.join(" ")
        ));
    }
    if stdout.starts_with("error:") || stdout.contains("unknown request") {
        return Err(format!("hyprctl {}: {stdout}", args.join(" ")));
    }
    Ok(stdout)
}

fn eval(code: &str) -> Result<String, String> {
    let out = run_hypr(&["eval", code])?;
    if out.trim() != "ok" {
        return Err(format!("hypr eval failed: {out}"));
    }
    Ok(out)
}

fn clients_json() -> Result<Vec<Value>, String> {
    let out = run_hypr(&["-j", "clients"])?;
    serde_json::from_str::<Vec<Value>>(&out).map_err(|e| format!("clients json: {e}"))
}

fn monitors_json() -> Result<Vec<Value>, String> {
    let out = run_hypr(&["-j", "monitors"])?;
    serde_json::from_str::<Vec<Value>>(&out).map_err(|e| format!("monitors json: {e}"))
}

fn clients() -> Result<Vec<HyprWindow>, String> {
    Ok(clients_json()?
        .iter()
        .filter_map(HyprWindow::from_json)
        .collect())
}

fn find_client(address: &str) -> Result<Option<HyprWindow>, String> {
    Ok(clients()?.into_iter().find(|w| w.address == address))
}

fn active_window() -> Option<HyprWindow> {
    let out = run_hypr(&["-j", "activewindow"]).ok()?;
    let v: Value = serde_json::from_str(&out).ok()?;
    HyprWindow::from_json(&v)
}

fn cursor_pos() -> Result<(i32, i32), String> {
    let out = run_hypr(&["cursorpos"])?;
    let mut parts = out.split(',');
    let x = parts
        .next()
        .and_then(|s| s.trim().parse::<i32>().ok())
        .ok_or_else(|| format!("bad cursorpos: {out}"))?;
    let y = parts
        .next()
        .and_then(|s| s.trim().parse::<i32>().ok())
        .ok_or_else(|| format!("bad cursorpos: {out}"))?;
    Ok((x, y))
}

fn hypr_socket() -> Option<PathBuf> {
    static SOCK: OnceLock<Option<PathBuf>> = OnceLock::new();
    SOCK.get_or_init(|| {
        let runtime = std::env::var("XDG_RUNTIME_DIR").ok()?;
        let hyper = PathBuf::from(runtime).join("hypr");
        for entry in fs::read_dir(hyper).ok()? {
            let dir = entry.ok()?.path();
            let sock = dir.join(".socket.sock");
            if sock.exists() {
                return Some(sock);
            }
        }
        None
    })
    .clone()
}

fn socket_eval(code: &str) -> Result<(), String> {
    eval(code).map(|_| ())
}

fn cursor_move(x: i32, y: i32) -> Result<(), String> {
    socket_eval(&format!(
        "hl.dispatch(hl.dsp.cursor.move({{ x = {x}, y = {y} }}))"
    ))
}

fn is_fullscreen(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().unwrap_or(0) > 0,
        _ => false,
    }
}

fn eval_window_fullscreen(address: &str, action: &str) -> Result<(), String> {
    let addr = address.replace('"', "");
    eval(&format!(
        "hl.dispatch(hl.dsp.window.fullscreen({{ window = \"address:{addr}\", action = \"{action}\" }}))"
    ))
    .map(|_| ())
}

fn eval_window_float(address: &str, enable: bool) -> Result<(), String> {
    let addr = address.replace('"', "");
    let action = if enable { "enable" } else { "disable" };
    eval(&format!(
        "hl.dispatch(hl.dsp.window.float({{ window = \"address:{addr}\", action = \"{action}\" }}))"
    ))
    .map(|_| ())
}

fn eval_window_move_ws(address: &str, ws: &str) -> Result<(), String> {
    let addr = address.replace('"', "");
    let ws = ws.replace('\\', "\\\\").replace('"', "\\\"");
    eval(&format!(
        "hl.dispatch(hl.dsp.window.move({{ window = \"address:{addr}\", workspace = \"{ws}\", follow = false }}))"
    ))
    .map(|_| ())
}

fn eval_window_move_xy(address: &str, x: i32, y: i32) -> Result<(), String> {
    let addr = address.replace('"', "");
    eval(&format!(
        "hl.dispatch(hl.dsp.window.move({{ window = \"address:{addr}\", x = {x}, y = {y}, relative = false }}))"
    ))
    .map(|_| ())
}

fn eval_window_resize(address: &str, w: u32, h: u32) -> Result<(), String> {
    let addr = address.replace('"', "");
    eval(&format!(
        "hl.dispatch(hl.dsp.window.resize({{ window = \"address:{addr}\", x = {w}, y = {h}, relative = false }}))"
    ))
    .map(|_| ())
}

fn eval_focus(address: &str) -> Result<(), String> {
    let addr = address.replace('"', "");
    eval(&format!(
        "hl.dispatch(hl.dsp.focus({{ window = \"address:{addr}\" }}))"
    ))
    .map(|_| ())
}

fn cleanup_stale_headless() {
    let Ok(ms) = monitors_json() else { return };
    for m in ms {
        let Some(name) = m.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(pid) = name
            .strip_prefix("lm-handoff-")
            .and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        let alive = std::path::Path::new(&format!("/proc/{pid}")).exists();
        let is_lan_mouse = fs::read_to_string(format!("/proc/{pid}/comm"))
            .map(|s| s.trim() == "lan-mouse")
            .unwrap_or(false);
        if !alive || !is_lan_mouse {
            log::info!("removing stale handoff monitor {name}");
            let _ = run_hypr(&["output", "remove", name]);
        }
    }
}

fn pick_window(
    cfg: &HandoffConfig,
    address: Option<&str>,
    pattern: Option<&str>,
) -> Result<HyprWindow, String> {
    let all = clients()?;
    if let Some(address) = address {
        let win = all
            .into_iter()
            .find(|w| w.address == address)
            .ok_or_else(|| format!("window {address} not found"))?;
        if !win.allowed(cfg) {
            return Err(format!(
                "window {} ({}) is not authorized in handoff.toml",
                win.class, win.title
            ));
        }
        return Ok(win);
    }
    if let Some(pattern) = pattern {
        let p = pattern.to_lowercase();
        let win = all
            .into_iter()
            .find(|w| {
                w.allowed(cfg)
                    && (w.class.to_lowercase().contains(&p)
                        || w.title.to_lowercase().contains(&p)
                        || w.proc_name().to_lowercase().contains(&p))
            })
            .ok_or_else(|| format!("no authorized window matches {pattern:?}"))?;
        return Ok(win);
    }
    if let Some(active) = active_window() {
        if active.allowed(cfg) {
            return Ok(active);
        }
    }
    all.into_iter()
        .filter(|w| w.allowed(cfg))
        .min_by_key(|w| w.focus_history)
        .ok_or_else(|| "no authorized window found (see `lan-mouse handoff list`)".into())
}

pub fn list_windows(cfg: &HandoffConfig) -> Result<(), String> {
    for w in clients()? {
        let proc = w.proc_name();
        let mark = if w.allowed(cfg) { "ALLOWED" } else { "       " };
        println!(
            "{mark} {}  class={}  proc={}  ws={}  at={},{}  size={}x{}  pid={}  {:?}",
            w.address,
            w.class,
            proc,
            w.workspace,
            w.at.0,
            w.at.1,
            w.size.0,
            w.size.1,
            w.pid,
            w.title
        );
    }
    Ok(())
}

/// A window temporarily moved to a private headless monitor. Restores it on drop.
struct HandoffWindow {
    win: HyprWindow,
    orig_workspace: String,
    orig_floating: bool,
    orig_at: (i32, i32),
    orig_size: (u32, u32),
    orig_fullscreen: Value,
    old_active: Option<String>,
    old_cursor: (i32, i32),
    headless_name: String,
    mon_x: i32,
    mon_y: i32,
    region_x: i32,
    region_y: i32,
    width: u32,
    height: u32,
    restored: bool,
}

impl HandoffWindow {
    fn prepare(
        cfg: &HandoffConfig,
        address: Option<&str>,
        pattern: Option<&str>,
    ) -> Result<Self, String> {
        let win = pick_window(cfg, address, pattern)?;
        if win.size.0 < 40 || win.size.1 < 40 {
            return Err(format!("window too small: {}x{}", win.size.0, win.size.1));
        }
        let old_active = active_window()
            .map(|w| w.address)
            .filter(|a| *a != win.address);
        let old_cursor = cursor_pos().unwrap_or((0, 0));
        cleanup_stale_headless();
        let headless_name = format!("lm-handoff-{}", std::process::id());

        // clean up a stale output with the same name
        let _ = run_hypr(&["output", "remove", &headless_name]);
        run_hypr(&["output", "create", "headless", &headless_name])?;

        let mut this = Self {
            orig_workspace: win.workspace.clone(),
            orig_floating: win.floating,
            orig_at: win.at,
            orig_size: win.size,
            orig_fullscreen: win.fullscreen.clone(),
            old_active,
            old_cursor,
            headless_name,
            mon_x: 0,
            mon_y: 0,
            region_x: win.at.0,
            region_y: win.at.1,
            width: win.size.0,
            height: win.size.1,
            win,
            restored: false,
        };

        let setup = (|| -> Result<(), String> {
            let mut mon = None;
            for _ in 0..30 {
                if let Ok(ms) = monitors_json() {
                    if let Some(m) = ms.into_iter().find(|m| {
                        m.get("name").and_then(Value::as_str) == Some(this.headless_name.as_str())
                    }) {
                        mon = Some(m);
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(50));
            }
            let mon = mon.ok_or_else(|| "headless monitor did not appear".to_string())?;
            this.mon_x = mon.get("x").and_then(Value::as_i64).unwrap_or(0) as i32;
            this.mon_y = mon.get("y").and_then(Value::as_i64).unwrap_or(0) as i32;
            let mon_ws = mon
                .get("activeWorkspace")
                .and_then(|w| w.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if mon_ws.is_empty() {
                return Err("headless monitor has no workspace".into());
            }
            // Hyprland rejects float/move on a fullscreen window. Leave
            // fullscreen first; restore() sets it again when the window returns.
            if is_fullscreen(&this.orig_fullscreen) {
                eval_window_fullscreen(&this.win.address, "unset")
                    .map_err(|e| format!("leave fullscreen: {e}"))?;
                thread::sleep(Duration::from_millis(150));
            }
            eval_window_float(&this.win.address, true).map_err(|e| format!("float: {e}"))?;
            eval_window_move_ws(&this.win.address, &mon_ws)?;
            thread::sleep(Duration::from_millis(120));
            eval_window_float(&this.win.address, true)?;
            eval_window_move_xy(&this.win.address, this.mon_x, this.mon_y)?;
            eval_window_resize(&this.win.address, this.orig_size.0, this.orig_size.1)?;
            thread::sleep(Duration::from_millis(180));
            let moved = find_client(&this.win.address)?
                .ok_or_else(|| "window disappeared during handoff".to_string())?;
            if moved.workspace != mon_ws {
                return Err(format!(
                    "window did not move to headless workspace: {}",
                    moved.workspace
                ));
            }
            if moved.size.0 < 40 || moved.size.1 < 40 {
                return Err(format!(
                    "window became too small: {}x{}",
                    moved.size.0, moved.size.1
                ));
            }
            this.region_x = moved.at.0;
            this.region_y = moved.at.1;
            this.width = moved.size.0;
            this.height = moved.size.1;
            this.win.title = moved.title.clone();
            this.win.class = moved.class.clone();
            eval_focus(&this.win.address)?;
            thread::sleep(Duration::from_millis(60));
            // Focusing the hidden window can warp the pointer to the headless
            // monitor. Put it back on the visible screen while the window is away.
            let _ = cursor_move(this.old_cursor.0, this.old_cursor.1);
            Ok(())
        })();

        if let Err(e) = setup {
            this.restore();
            return Err(e);
        }
        Ok(this)
    }

    fn restore(&mut self) {
        if self.restored {
            return;
        }
        self.restored = true;
        let addr = &self.win.address;
        log::info!("restoring handoff window {addr}");
        let was_fullscreen = is_fullscreen(&self.orig_fullscreen);
        let still_fullscreen = find_client(addr)
            .ok()
            .flatten()
            .map(|w| is_fullscreen(&w.fullscreen))
            .unwrap_or(false);
        if still_fullscreen {
            let _ = eval_window_fullscreen(addr, "unset");
            thread::sleep(Duration::from_millis(120));
        }
        let _ = eval_window_move_ws(addr, &self.orig_workspace);
        thread::sleep(Duration::from_millis(120));
        if self.orig_floating {
            let _ = eval_window_float(addr, true);
            let _ = eval_window_move_xy(addr, self.orig_at.0, self.orig_at.1);
            let _ = eval_window_resize(addr, self.orig_size.0, self.orig_size.1);
        } else {
            let _ = eval_window_float(addr, false);
        }
        if was_fullscreen {
            let _ = eval_window_fullscreen(addr, "set");
        }
        let _ = run_hypr(&["output", "remove", &self.headless_name]);
        thread::sleep(Duration::from_millis(80));
        if let Some(old) = self.old_active.as_ref() {
            if find_client(old).ok().flatten().is_some() {
                let _ = eval_focus(old);
            }
        }
        let _ = cursor_move(self.old_cursor.0, self.old_cursor.1);
    }
}

impl Drop for HandoffWindow {
    fn drop(&mut self) {
        self.restore();
    }
}

fn encode_jpeg(rgb: &[u8], w: u32, h: u32, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((w as usize * h as usize / 16).max(1024));
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    enc.encode(rgb, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Parse a binary PPM (P6) into packed RGB.
fn parse_ppm(data: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut pos = 0usize;
    let mut tokens = Vec::new();
    while tokens.len() < 4 {
        while pos < data.len() && data[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos < data.len() && data[pos] == b'#' {
            while pos < data.len() && data[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        let start = pos;
        while pos < data.len() && !data[pos].is_ascii_whitespace() && data[pos] != b'#' {
            pos += 1;
        }
        if start == pos {
            return Err("truncated ppm header".into());
        }
        tokens.push(String::from_utf8_lossy(&data[start..pos]).to_string());
    }
    if tokens[0] != "P6" {
        return Err(format!("unexpected ppm magic: {}", tokens[0]));
    }
    let w: u32 = tokens[1].parse().map_err(|_| "bad ppm width")?;
    let h: u32 = tokens[2].parse().map_err(|_| "bad ppm height")?;
    if pos < data.len() {
        pos += 1; // one whitespace after maxval
    }
    let need = w as usize * h as usize * 3;
    if data.len() < pos + need {
        return Err(format!(
            "short ppm data: {} < {}",
            data.len().saturating_sub(pos),
            need
        ));
    }
    Ok((w, h, data[pos..pos + need].to_vec()))
}

/// Capture one region with grim (headless output is already off the visible desktop).
fn grim_capture(gx: i32, gy: i32, w: u32, h: u32) -> Result<(u32, u32, Vec<u8>), String> {
    let geometry = format!("{gx},{gy} {w}x{h}");
    let out = Command::new("grim")
        .args(["-g", &geometry, "-t", "ppm", "-"])
        .output()
        .map_err(|e| format!("grim: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "grim failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let (cw, ch, rgb) = parse_ppm(&out.stdout)?;
    if cw == w && ch == h {
        Ok((cw, ch, rgb))
    } else {
        // grim returns the output size if it could not crop; crop the top-left region.
        let mut cropped = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h.min(ch) {
            let start = (y * cw * 3) as usize;
            let end = start + (w.min(cw) * 3) as usize;
            cropped.extend_from_slice(&rgb[start..end.min(rgb.len())]);
        }
        while cropped.len() < (w * h * 3) as usize {
            cropped.push(0);
        }
        Ok((w, h, cropped))
    }
}

#[allow(clippy::too_many_arguments)]
fn capture_loop(
    gx: i32,
    gy: i32,
    w: u32,
    h: u32,
    quality: u8,
    max_fps: u32,
    frames: watch::Sender<Option<Arc<EncodedFrame>>>,
    stop: Arc<AtomicBool>,
) {
    let fps = max_fps.clamp(1, 60);
    let interval = Duration::from_millis((1000 / fps) as u64);
    let mut last_rgb: Option<Vec<u8>> = None;
    let mut last_sent = Instant::now() - Duration::from_secs(1);
    log::info!("handoff capture {w}x{h} at up to {fps} fps");
    while !stop.load(Ordering::Relaxed) {
        let start = Instant::now();
        match grim_capture(gx, gy, w, h) {
            Ok((cw, ch, rgb)) => {
                let changed = last_rgb.as_deref() != Some(rgb.as_slice());
                if changed || last_sent.elapsed() > Duration::from_secs(2) {
                    match encode_jpeg(&rgb, cw, ch, quality) {
                        Ok(jpeg) => {
                            let _ = frames.send(Some(Arc::new(EncodedFrame {
                                width: cw,
                                height: ch,
                                jpeg,
                            })));
                            last_sent = Instant::now();
                        }
                        Err(e) => log::warn!("handoff encode: {e}"),
                    }
                    last_rgb = Some(rgb);
                }
            }
            Err(e) => {
                log::warn!("handoff capture: {e}");
                thread::sleep(Duration::from_millis(200));
            }
        }
        let spent = start.elapsed();
        if spent < interval {
            thread::sleep(interval - spent);
        }
    }
    log::info!("handoff capture stopped");
}

fn resolve_peer_socket(peer: &str, port: u16) -> Result<SocketAddr, String> {
    let addr = format!("{peer}:{port}");
    let mut addrs = addr
        .to_socket_addrs()
        .map_err(|e| format!("resolve {addr}: {e}"))?;
    addrs
        .find(|a| a.is_ipv4())
        .or_else(|| format!("{peer}:{port}").to_socket_addrs().ok()?.next())
        .ok_or_else(|| format!("no address for {addr}"))
}

fn send_offer(
    peer: &str,
    cfg: &HandoffConfig,
    port: u16,
    width: u32,
    height: u32,
    title: &str,
) -> Result<(), String> {
    let dst = resolve_peer_socket(peer, cfg.offer_port)?;
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    let offer = Offer {
        magic: proto::OFFER_MAGIC.into(),
        port,
        name: local_name(),
        title: title.into(),
        width,
        height,
    };
    let data = serde_json::to_vec(&offer).map_err(|e| e.to_string())?;
    sock.send_to(&data, dst)
        .map_err(|e| format!("send offer to {dst}: {e}"))?;
    log::info!("handoff offer sent to {dst} (session port {port})");
    Ok(())
}

pub fn serve(cfg: &HandoffConfig, config_path: &std::path::Path) -> Result<(), String> {
    let sock = UdpSocket::bind(("0.0.0.0", cfg.offer_port))
        .map_err(|e| format!("bind udp {}: {e}", cfg.offer_port))?;
    log::info!("handoff offer listener on udp {}", cfg.offer_port);
    let mut buf = [0u8; 4096];
    loop {
        let (n, src) = match sock.recv_from(&mut buf) {
            Ok(v) => v,
            Err(e) => {
                log::warn!("offer recv: {e}");
                continue;
            }
        };
        if crate::discover::maybe_reply(&buf[..n], cfg, config_path, src, &sock) {
            continue;
        }
        let Ok(offer) = serde_json::from_slice::<Offer>(&buf[..n]) else {
            continue;
        };
        if offer.magic != proto::OFFER_MAGIC {
            continue;
        }
        let target = format!("{}:{}", src.ip(), offer.port);
        log::info!(
            "handoff offer from {} for {:?} ({}x{})",
            src.ip(),
            offer.title,
            offer.width,
            offer.height
        );
        let exe = crate::current_exe().map_err(|e| e.to_string())?;
        let mut child = Command::new(exe)
            .arg("--config")
            .arg(config_path)
            .args(["handoff", "view", &target])
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("spawn viewer: {e}"))?;
        // Do not block the offer listener while a viewer is open: it must
        // still answer discovery probes and accept new offers.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

fn acquire_send_lock() -> Result<std::fs::File, String> {
    use std::os::unix::io::AsRawFd;
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let path = PathBuf::from(runtime).join("lan-mouse-handoff.lock");
    let file = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("lock {}: {e}", path.display()))?;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        return Err("another handoff is already active".into());
    }
    Ok(file)
}

pub fn send_window(
    cfg: &HandoffConfig,
    auth: &Auth,
    peer: String,
    pattern: Option<String>,
    address: Option<String>,
) -> Result<(), String> {
    // Check the other PC before moving the window off this desktop.
    super::preflight_peer(cfg, &peer)?;
    let _lock = acquire_send_lock()?;
    let mut win = HandoffWindow::prepare(cfg, address.as_deref(), pattern.as_deref())?;
    let win_addr = win.win.address.clone();
    let event_title = win.win.title.clone();
    // Prefer the fixed handoff port so one firewall rule covers both directions.
    let listener = StdTcpListener::bind(("0.0.0.0", cfg.offer_port))
        .or_else(|_| StdTcpListener::bind("0.0.0.0:0"))
        .map_err(|e| format!("bind session: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();

    let (frame_tx, frame_rx) = watch::channel::<Option<Arc<EncodedFrame>>>(None);
    let stop = Arc::new(AtomicBool::new(false));
    let capture_stop = stop.clone();
    let capture_tx = frame_tx.clone();
    let (gx, gy, w, h) = (win.region_x, win.region_y, win.width, win.height);
    let quality = cfg.jpeg_quality.clamp(20, 98);
    let fps = cfg.max_fps;
    let capture_thread = thread::Builder::new()
        .name("handoff-capture".into())
        .spawn(move || capture_loop(gx, gy, w, h, quality, fps, capture_tx, capture_stop))
        .map_err(|e| e.to_string())?;

    // wait for a first frame, then tell the other PC
    let wait_start = Instant::now();
    while frame_rx.borrow().is_none() && wait_start.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(30));
    }
    if let Err(e) = send_offer(&peer, cfg, port, w, h, &win.win.title) {
        stop.store(true, Ordering::Relaxed);
        let _ = capture_thread.join();
        return Err(e);
    }
    lan_mouse_ipc::publish_event(lan_mouse_ipc::StreamEvent::Handoff {
        state: "started".into(),
        peer: peer.clone(),
        title: event_title.clone(),
    });

    let result = (|| -> Result<(), String> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        rt.block_on(async {
            let listener = TcpListener::from_std(listener).map_err(|e| e.to_string())?;
            let (shutdown_tx, mut shutdown_rx) = tokio::sync::watch::channel(false);
            tokio::spawn(async move {
                let mut term = tokio::signal::unix::signal(
                    tokio::signal::unix::SignalKind::terminate(),
                )
                .ok();
                let mut int = tokio::signal::unix::signal(
                    tokio::signal::unix::SignalKind::interrupt(),
                )
                .ok();
                tokio::select! {
                    _ = async {
                        match term.as_mut() {
                            Some(s) => { s.recv().await; }
                            None => std::future::pending::<()>().await,
                        }
                    } => {}
                    _ = async {
                        match int.as_mut() {
                            Some(s) => { s.recv().await; }
                            None => std::future::pending::<()>().await,
                        }
                    } => {}
                }
                let _ = shutdown_tx.send(true);
            });
            let first_accept = tokio::select! {
                _ = shutdown_rx.changed() => return Ok(()),
                r = tokio::time::timeout(super::VIEWER_WAIT, listener.accept()) => r,
            };
            let mut next_conn = Some(match first_accept {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => return Err(format!("accept viewer: {e}")),
                Err(_) => return Err("timed out waiting for the viewer on the other PC".to_string()),
            });
            let mut reconnect_deadline: Option<Instant> = None;
            loop {
                let (tcp, viewer_addr) = match next_conn.take() {
                    Some(v) => v,
                    None => {
                        let deadline = reconnect_deadline
                            .unwrap_or_else(|| Instant::now() + super::RECONNECT_WAIT);
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if remaining.is_zero() {
                            return Err("viewer disconnected and did not reconnect".into());
                        }
                        let accepted = tokio::select! {
                            _ = shutdown_rx.changed() => return Ok(()),
                            r = tokio::time::timeout(remaining, listener.accept()) => r,
                        };
                        match accepted {
                            Ok(Ok(v)) => v,
                            Ok(Err(e)) => return Err(format!("accept viewer: {e}")),
                            Err(_) => return Err("viewer disconnected and did not reconnect".into()),
                        }
                    }
                };
                log::info!("handoff viewer connected from {viewer_addr}");
                let session: Result<bool, String> = async {
            let tls = tls::accept(tcp, &auth.cert_path, &auth.authorized).await?;
            let (mut reader, mut writer) = tokio::io::split(tls);
            proto::server_magic(&mut reader, &mut writer).await?;

            let mut emu = InputEmulation::new(Some(EmuBackend::Wlroots))
                .await
                .map_err(|e| format!("input emulation: {e}"))?;
            if !emu.create(EMU_HANDLE).await {
                return Err("could not create virtual input".into());
            }

            let hello = Hello {
                name: local_name(),
                title: win.win.title.clone(),
                width: win.width,
                height: win.height,
            };
            proto::write_hello(&mut writer, &hello).await?;
            // Moving the cursor back to the visible screen in prepare() can
            // move focus away from the hidden window. Focus it again before
            // the viewer starts typing.
            let _ = eval_focus(&win_addr);

            let mut frames = frame_rx.clone();
            let mut msgs = proto::MsgStream::new(reader);
            let (gx, gy, w, h) = (win.region_x, win.region_y, win.width, win.height);
            let mut last_sent = Instant::now() - Duration::from_secs(1);
            let mut last_move_warn: Option<Instant> = None;
            let mut held_keys: HashSet<u32> = HashSet::new();
            let mut back = false;
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => { back = true; break; }
                    changed = frames.changed() => {
                        if changed.is_err() { break; }
                        let frame = frames.borrow_and_update().clone();
                        if let Some(frame) = frame {
                            if last_sent.elapsed() >= Duration::from_millis(1000 / fps.max(1) as u64) {
                                if let Err(e) = proto::write_msg(&mut writer, &Msg::Frame((*frame).clone())).await {
                                    log::warn!("handoff frame send: {e}");
                                    break;
                                }
                                last_sent = Instant::now();
                            }
                        }
                    }
                    msg = msgs.next() => {
                        match msg {
                            Ok(Msg::Input(input)) => {
                                match input {
                                    Input::PointerMove { x, y } => {
                                        let x = x.clamp(0.0, 1.0);
                                        let y = y.clamp(0.0, 1.0);
                                        let px = gx + (x * w as f32).round() as i32;
                                        let py = gy + (y * h as f32).round() as i32;
                                        if let Err(e) = cursor_move(px, py) {
                                            if last_move_warn
                                                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
                                            {
                                                last_move_warn = Some(Instant::now());
                                                log::warn!("handoff cursor move: {e}");
                                            }
                                        }
                                    }
                                    Input::PointerButton { button, state } => {
                                        let ev = Event::Pointer(PointerEvent::Button {
                                            time: 0, button, state: state as u32,
                                        });
                                        let _ = emu.consume(ev, EMU_HANDLE).await;
                                    }
                                    Input::Scroll { dx, dy } => {
                                        if dy.abs() > 0.01 {
                                            let steps = (dy * 120.0).round() as i32;
                                            if steps != 0 {
                                                let ev = Event::Pointer(PointerEvent::AxisDiscrete120 { axis: 0, value: steps });
                                                let _ = emu.consume(ev, EMU_HANDLE).await;
                                            }
                                        }
                                        if dx.abs() > 0.01 {
                                            let steps = (dx * 120.0).round() as i32;
                                            if steps != 0 {
                                                let ev = Event::Pointer(PointerEvent::AxisDiscrete120 { axis: 1, value: steps });
                                                let _ = emu.consume(ev, EMU_HANDLE).await;
                                            }
                                        }
                                    }
                                    Input::Key { code, state } => {
                                        log::debug!("source key code={code} state={state}");
                                        if code > 0 {
                                            if state == 1 {
                                                // Keep the hidden window focused even if a
                                                // local notification or click moved focus.
                                                let _ = eval_focus(&win_addr);
                                            }
                                            if state != 0 {
                                                held_keys.insert(code);
                                            } else {
                                                held_keys.remove(&code);
                                            }
                                            let ev = Event::Keyboard(KeyboardEvent::Key { time: 0, key: code, state });
                                            let _ = emu.consume(ev, EMU_HANDLE).await;
                                        }
                                    }
                                }
                            }
                            Ok(Msg::Back) => { back = true; break; }
                            Ok(_) => {}
                            Err(e) => { log::debug!("handoff source read: {e}"); break; }
                        }
                    }
                }
            }
                    // Release keys if the viewer or link closed mid-command.
                    for code in held_keys.drain() {
                        let ev = Event::Keyboard(KeyboardEvent::Key { time: 0, key: code, state: 0 });
                        let _ = emu.consume(ev, EMU_HANDLE).await;
                    }
                    emu.destroy(EMU_HANDLE).await;
                    emu.terminate().await;
                    Ok(back)
                }
                .await;
                match session {
                    Ok(true) => return Ok(()),
                    Ok(false) => {
                        log::info!("handoff viewer lost; restoring the window in 15 s if nobody reconnects");
                        reconnect_deadline = Some(Instant::now() + super::RECONNECT_WAIT);
                    }
                    Err(e) => {
                        // A port probe or a failed handshake must not end the
                        // handoff before a real viewer connects.
                        let deadline = *reconnect_deadline
                            .get_or_insert_with(|| Instant::now() + super::RECONNECT_WAIT);
                        log::warn!("handoff viewer connection failed: {e}");
                        if Instant::now() >= deadline {
                            return Err(e);
                        }
                    }
                }
            }
        })
    })();

    stop.store(true, Ordering::Relaxed);
    let _ = capture_thread.join();
    win.restore();
    lan_mouse_ipc::publish_event(lan_mouse_ipc::StreamEvent::Handoff {
        state: if result.is_ok() { "ended" } else { "failed" }.into(),
        peer,
        title: event_title,
    });
    result
}

fn viewer_network(
    auth: Auth,
    target: String,
    mut input_rx: tok_sync_mpsc::UnboundedReceiver<ViewerInput>,
    updates: std_mpsc::Sender<ViewerUpdate>,
    latest_frame: Arc<std::sync::Mutex<Option<ViewerFrame>>>,
) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = updates.send(ViewerUpdate::Closed(Some(e.to_string())));
            return;
        }
    };
    let mut deadline: Option<Instant> = None;
    loop {
        let mut established = false;
        let attempt = rt.block_on(async {
            let tcp = tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(&target))
                .await
                .map_err(|_| format!("connect {target}: timed out"))?
                .map_err(|e| format!("connect {target}: {e}"))?;
            let tls = tls::connect(tcp, &auth.cert_path, &auth.authorized).await?;
            let (mut reader, mut writer): (
                ReadHalf<ClientTlsStream<TcpStream>>,
                WriteHalf<ClientTlsStream<TcpStream>>,
            ) = tokio::io::split(tls);
            proto::client_magic(&mut reader, &mut writer).await?;
            established = true;
            proto::run_viewer(
                &mut reader,
                &mut writer,
                &mut input_rx,
                &updates,
                &latest_frame,
            )
            .await
        });
        match attempt {
            Ok(_) => {
                let _ = updates.send(ViewerUpdate::Closed(None));
                return;
            }
            Err(e) => {
                if established {
                    deadline = Some(Instant::now() + Duration::from_secs(35));
                    log::info!("handoff viewer link lost ({e}); retrying");
                    let _ = updates.send(ViewerUpdate::Status(
                        "Connection lost. Reconnecting...".into(),
                    ));
                } else {
                    let dl =
                        *deadline.get_or_insert_with(|| Instant::now() + Duration::from_secs(35));
                    if Instant::now() >= dl {
                        let _ = updates.send(ViewerUpdate::Closed(Some(e)));
                        return;
                    }
                    log::info!("handoff viewer connect failed ({e}); retrying");
                }
                let wait_until = Instant::now() + Duration::from_secs(1);
                while Instant::now() < wait_until {
                    match input_rx.try_recv() {
                        Ok(ViewerInput::Back) => {
                            let _ = updates.send(ViewerUpdate::Closed(None));
                            return;
                        }
                        Ok(_) => {}
                        Err(_) => thread::sleep(Duration::from_millis(50)),
                    }
                }
            }
        }
    }
}

fn map_button(gtk_button: u32) -> Option<u32> {
    match gtk_button {
        1 => Some(EVDEV_LEFT),
        2 => Some(EVDEV_MIDDLE),
        3 => Some(EVDEV_RIGHT),
        _ => None,
    }
}

fn float_own_window(pid: u32, desired_w: u32, desired_h: u32) {
    let mut win = None;
    for _ in 0..30 {
        thread::sleep(Duration::from_millis(100));
        if let Ok(all) = clients() {
            if let Some(found) = all.into_iter().find(|w| w.pid == pid) {
                win = Some(found);
                break;
            }
        }
    }
    let Some(win) = win else {
        log::warn!("handoff viewer: could not find own window to float");
        return;
    };
    let cursor = cursor_pos().unwrap_or((200, 120));
    let visible = |m: &Value| -> bool {
        !m.get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .starts_with("lm-handoff-")
    };
    let mon = monitors_json().ok().and_then(|ms| {
        ms.into_iter().filter(|m| visible(m)).find(|m| {
            let x = m.get("x").and_then(Value::as_i64).unwrap_or(0) as i32;
            let y = m.get("y").and_then(Value::as_i64).unwrap_or(0) as i32;
            let w = m.get("width").and_then(Value::as_i64).unwrap_or(1920) as i32;
            let h = m.get("height").and_then(Value::as_i64).unwrap_or(1080) as i32;
            cursor.0 >= x && cursor.0 < x + w && cursor.1 >= y && cursor.1 < y + h
        })
    });
    let (mx, my, mw, mh) = mon
        .as_ref()
        .map(|m| {
            (
                m.get("x").and_then(Value::as_i64).unwrap_or(0) as i32,
                m.get("y").and_then(Value::as_i64).unwrap_or(0) as i32,
                m.get("width").and_then(Value::as_i64).unwrap_or(1920) as i32,
                m.get("height").and_then(Value::as_i64).unwrap_or(1080) as i32,
            )
        })
        .unwrap_or((0, 0, 1920, 1080));
    let w = (desired_w as i32).min(mw - 80).max(320);
    let h = (desired_h as i32).min(mh - 100).max(240);
    let x = (cursor.0 - w / 2).clamp(mx + 20, mx + mw - w - 20);
    let y = (cursor.1 - 24).clamp(my + 40, my + mh - h - 20);
    if is_fullscreen(&win.fullscreen) {
        let _ = eval_window_fullscreen(&win.address, "unset");
    }
    if let Err(e) = eval_window_float(&win.address, true) {
        log::warn!("handoff viewer float: {e}");
        return;
    }
    if let Err(e) = eval_window_move_xy(&win.address, x, y) {
        if e.contains("fullscreen") {
            let _ = eval_window_fullscreen(&win.address, "unset");
            let _ = eval_window_float(&win.address, true);
            if let Err(e) = eval_window_move_xy(&win.address, x, y) {
                log::warn!("handoff viewer move: {e}");
            }
        } else {
            log::warn!("handoff viewer move: {e}");
        }
    }
}

fn run_viewer_gtk(auth: Auth, target: String) -> Result<(), String> {
    use gtk::prelude::*;
    use gtk::{gdk, glib};

    let source_ip = target
        .rsplit_once(':')
        .map(|(host, _)| host.to_string())
        .unwrap_or_else(|| target.clone());
    glib::set_prgname(Some("lan-mouse-handoff"));
    gtk::init().map_err(|e| format!("gtk init: {e}"))?;
    if let Some(display) = gdk::Display::default() {
        let css = gtk::CssProvider::new();
        css.load_from_data(
            "headerbar.handoff { background: #171b22; color: #e6e8eb; min-height: 54px; padding: 0 10px; border: none; box-shadow: none; }\n\
             headerbar.handoff button.send-back { background: #2563eb; color: #ffffff; font-weight: 700; padding: 9px 24px; border-radius: 10px; border: none; }\n\
             headerbar.handoff button.send-back:hover { background: #3b82f6; }\n\
             headerbar.handoff button.send-back:disabled { background: #3a4150; color: #9aa3b2; }\n\
             .viewer-title { font-weight: 700; font-size: 15px; }\n\
             .viewer-sub { font-size: 11px; color: #8b93a1; }\n\
             .viewer-status { background: rgba(14,17,22,0.9); color: #e6e8eb; font-size: 15px; padding: 14px 24px; border-radius: 12px; border: 1px solid #2c3340; }",
        );
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let (input_tx, input_rx) = tok_sync_mpsc::unbounded_channel::<ViewerInput>();
    let (upd_tx, upd_rx) = std_mpsc::channel::<ViewerUpdate>();
    let latest_frame: Arc<std::sync::Mutex<Option<ViewerFrame>>> =
        Arc::new(std::sync::Mutex::new(None));

    let network = {
        let auth = auth.clone();
        let target = target.clone();
        let upd_tx = upd_tx.clone();
        let latest_frame = latest_frame.clone();
        thread::Builder::new()
            .name("handoff-viewer".into())
            .spawn(move || viewer_network(auth, target, input_rx, upd_tx, latest_frame))
            .map_err(|e| e.to_string())?
    };

    let window = gtk::Window::new();
    window.set_title(Some("Lan Mouse Handoff"));
    window.set_default_size(900, 650);
    window.set_can_focus(true);

    let header = gtk::HeaderBar::new();
    header.set_show_title_buttons(false);
    header.add_css_class("handoff");
    let title_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    title_box.set_valign(gtk::Align::Center);
    title_box.set_hexpand(true);
    let title_label = gtk::Label::new(Some("Lan Mouse Handoff"));
    title_label.add_css_class("viewer-title");
    title_label.set_xalign(0.0);
    let sub_label = gtk::Label::new(Some("Connecting to the other PC..."));
    sub_label.add_css_class("viewer-sub");
    sub_label.set_xalign(0.0);
    title_box.append(&title_label);
    title_box.append(&sub_label);
    let back_btn = gtk::Button::with_label("Send back");
    back_btn.add_css_class("send-back");
    back_btn.set_valign(gtk::Align::Center);
    back_btn.set_tooltip_text(Some("Return the window to its own PC"));
    header.set_title_widget(Some(&title_box));
    header.pack_end(&back_btn);
    window.set_titlebar(Some(&header));

    let picture = gtk::Picture::new();
    picture.set_hexpand(true);
    picture.set_vexpand(true);
    picture.set_can_shrink(true);
    picture.set_content_fit(gtk::ContentFit::Contain);
    picture.set_focusable(true);
    {
        // Files dropped on a handed-off window go back to the source PC and
        // open there. Duplicate paths in one drop are sent once.
        let source_ip = source_ip.clone();
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drop.connect_drop(move |_, value, _, _| {
            let Ok(list) = value.get::<gdk::FileList>() else {
                return false;
            };
            let mut seen = HashSet::new();
            let paths: Vec<String> = list
                .files()
                .iter()
                .filter_map(|f| f.path())
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|p| seen.insert(p.clone()))
                .collect();
            if !paths.is_empty() {
                let source_ip = source_ip.clone();
                let _ = thread::Builder::new()
                    .name("handoff-drop".into())
                    .spawn(move || {
                        if let Ok((_rx, mut tx)) = lan_mouse_ipc::try_connect() {
                            let _ = tx.request(lan_mouse_ipc::FrontendRequest::SendFiles {
                                paths,
                                to: Some(source_ip),
                                open: true,
                            });
                            thread::sleep(Duration::from_millis(150));
                        }
                    });
            }
            true
        });
        window.add_controller(drop);
    }
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&picture));
    let status_label = gtk::Label::new(Some("Connecting to the other PC..."));
    status_label.add_css_class("viewer-status");
    status_label.set_halign(gtk::Align::Center);
    status_label.set_valign(gtk::Align::Center);
    overlay.add_overlay(&status_label);
    window.set_child(Some(&overlay));

    let dims = Rc::new(Cell::new((0u32, 0u32)));
    let map_pointer = {
        let picture = picture.clone();
        let dims = dims.clone();
        move |x: f64, y: f64| -> Input {
            let (iw, ih) = dims.get();
            let ww = picture.width().max(1) as f64;
            let wh = picture.height().max(1) as f64;
            let (fx, fy, dw, dh) = if iw > 0 && ih > 0 {
                let scale = (ww / iw as f64).min(wh / ih as f64);
                let dw = iw as f64 * scale;
                let dh = ih as f64 * scale;
                ((ww - dw) / 2.0, (wh - dh) / 2.0, dw, dh)
            } else {
                (0.0, 0.0, ww, wh)
            };
            let nx = ((x - fx) / dw.max(1.0)).clamp(0.0, 1.0) as f32;
            let ny = ((y - fy) / dh.max(1.0)).clamp(0.0, 1.0) as f32;
            Input::PointerMove { x: nx, y: ny }
        }
    };

    {
        let input_tx = input_tx.clone();
        let map_pointer = map_pointer.clone();
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(move |_, x, y| {
            let _ = input_tx.send(ViewerInput::Event(map_pointer(x, y)));
        });
        picture.add_controller(motion);
    }
    {
        let input_tx = input_tx.clone();
        let map_pointer = map_pointer.clone();
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let press_tx = input_tx.clone();
        let map_press = map_pointer.clone();
        click.connect_pressed(move |gesture, _n, x, y| {
            let _ = press_tx.send(ViewerInput::Event(map_press(x, y)));
            if let Some(button) = map_button(gesture.current_button()) {
                let _ = press_tx.send(ViewerInput::Event(Input::PointerButton {
                    button,
                    state: 1,
                }));
            }
        });
        click.connect_released(move |gesture, _n, x, y| {
            let _ = input_tx.send(ViewerInput::Event(map_pointer(x, y)));
            if let Some(button) = map_button(gesture.current_button()) {
                let _ = input_tx.send(ViewerInput::Event(Input::PointerButton {
                    button,
                    state: 0,
                }));
            }
        });
        picture.add_controller(click);
    }
    {
        let input_tx = input_tx.clone();
        let scroll = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::HORIZONTAL,
        );
        scroll.connect_scroll(move |_, dx, dy| {
            log::debug!("viewer scroll dx={dx} dy={dy}");
            let _ = input_tx.send(ViewerInput::Event(Input::Scroll {
                dx: dx as f32,
                dy: dy as f32,
            }));
            glib::Propagation::Proceed
        });
        picture.add_controller(scroll);
    }
    // Keys pressed in the viewer. Release them if focus leaves or the viewer
    // closes, so no key stays held on the other PC.
    let held_keys: Rc<RefCell<HashSet<u32>>> = Rc::new(RefCell::new(HashSet::new()));
    let release_keys = move |tx: &tok_sync_mpsc::UnboundedSender<ViewerInput>,
                             held: &Rc<RefCell<HashSet<u32>>>| {
        let codes: Vec<u32> = held.borrow_mut().drain().collect();
        for code in codes {
            let _ = tx.send(ViewerInput::Event(Input::Key { code, state: 0 }));
        }
    };
    {
        let input_tx = input_tx.clone();
        let key = gtk::EventControllerKey::new();
        let press_tx = input_tx.clone();
        let press_held = held_keys.clone();
        key.connect_key_pressed(move |_, keyval, keycode, _state| {
            log::debug!("viewer key press keyval={keyval:?} keycode={keycode}");
            // GDK reports hardware keycodes as Linux evdev keycodes + 8.
            let code = keycode.saturating_sub(8);
            if code > 0 {
                press_held.borrow_mut().insert(code);
                let _ = press_tx.send(ViewerInput::Event(Input::Key { code, state: 1 }));
            }
            glib::Propagation::Stop
        });
        let release_held = held_keys.clone();
        key.connect_key_released(move |_, keyval, keycode, _state| {
            log::debug!("viewer key release keyval={keyval:?} keycode={keycode}");
            let code = keycode.saturating_sub(8);
            if code > 0 {
                release_held.borrow_mut().remove(&code);
                let _ = input_tx.send(ViewerInput::Event(Input::Key { code, state: 0 }));
            }
        });
        window.add_controller(key);
    }
    {
        let input_tx = input_tx.clone();
        let held = held_keys.clone();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(move |_| {
            release_keys(&input_tx, &held);
        });
        window.add_controller(focus);
    }
    let error_mode = Rc::new(Cell::new(false));
    {
        let input_tx = input_tx.clone();
        let held = held_keys.clone();
        let error_mode = error_mode.clone();
        let window = window.clone();
        back_btn.connect_clicked(move |button| {
            if error_mode.get() {
                window.close();
                return;
            }
            release_keys(&input_tx, &held);
            let _ = input_tx.send(ViewerInput::Back);
            button.set_sensitive(false);
            button.set_label("Sending back...");
        });
    }

    let main_loop = glib::MainLoop::new(None, false);
    {
        let main_loop = main_loop.clone();
        let input_tx = input_tx.clone();
        let held = held_keys.clone();
        window.connect_close_request(move |_| {
            release_keys(&input_tx, &held);
            let _ = input_tx.send(ViewerInput::Back);
            main_loop.quit();
            glib::Propagation::Proceed
        });
    }

    let pid = std::process::id();
    // Poll updates from the network thread.
    {
        let picture = picture.clone();
        let title_label = title_label.clone();
        let sub_label = sub_label.clone();
        let status_label = status_label.clone();
        let back_btn = back_btn.clone();
        let error_mode = error_mode.clone();
        let window = window.clone();
        let main_loop = main_loop.clone();
        let dims = dims.clone();
        let latest_frame = latest_frame.clone();
        let upd_rx = RefCell::new(upd_rx);
        glib::timeout_add_local(Duration::from_millis(16), move || {
            let rx = upd_rx.borrow();
            // Drain state updates, but paint only the newest decoded frame.
            // The network thread replaces one frame slot, so a slow viewer
            // never queues frames or blocks the GTK loop.
            let mut frame_ready = false;
            let mut processed = 0usize;
            while processed < 200 {
                let Ok(update) = rx.try_recv() else {
                    break;
                };
                processed += 1;
                match update {
                    ViewerUpdate::Hello {
                        name,
                        title,
                        width,
                        height,
                    } => {
                        title_label.set_text(&title);
                        sub_label.set_text(&format!("From {name}"));
                        window.set_title(Some(&format!("Lan Mouse Handoff: {title}")));
                        status_label.set_visible(false);
                        let scale = (1100.0 / width.max(1) as f64)
                            .min(800.0 / height.max(1) as f64)
                            .min(1.0);
                        let w = (width as f64 * scale).round().max(320.0) as i32;
                        let h = (height as f64 * scale).round().max(240.0) as i32;
                        window.set_default_size(w, h);
                        // The size changed after the first placement; keep it on screen.
                        let _ = thread::Builder::new()
                            .name("handoff-float-fit".into())
                            .spawn(move || {
                                thread::sleep(Duration::from_millis(140));
                                float_own_window(pid, w as u32, h as u32);
                            });
                    }
                    ViewerUpdate::FrameReady => {
                        frame_ready = true;
                    }
                    ViewerUpdate::Status(msg) => {
                        status_label.set_text(&msg);
                        status_label.set_visible(true);
                        if msg.contains("Reconnecting") {
                            sub_label.set_text("Reconnecting...");
                        } else {
                            sub_label.set_text(&msg);
                        }
                    }
                    ViewerUpdate::Closed(reason) => {
                        if let Some(reason) = reason {
                            log::warn!("handoff viewer closed: {reason}");
                            error_mode.set(true);
                            status_label.set_text(&format!("Connection closed: {reason}"));
                            status_label.set_visible(true);
                            sub_label.set_text("Disconnected");
                            back_btn.set_label("Close");
                            back_btn.set_sensitive(true);
                            window.set_title(Some("Lan Mouse Handoff: disconnected"));
                            return glib::ControlFlow::Continue;
                        }
                        main_loop.quit();
                    }
                }
            }
            if frame_ready {
                let frame = latest_frame.lock().ok().and_then(|mut slot| slot.take());
                if let Some(frame) = frame {
                    let width = frame.width as i32;
                    let height = frame.height as i32;
                    dims.set((frame.width, frame.height));
                    let bytes = glib::Bytes::from_owned(frame.rgba);
                    let texture = gdk::MemoryTexture::new(
                        width,
                        height,
                        gdk::MemoryFormat::R8g8b8a8,
                        &bytes,
                        width as usize * 4,
                    );
                    picture.set_paintable(Some(&texture));
                    if !error_mode.get() {
                        status_label.set_visible(false);
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }

    window.present();
    picture.grab_focus();
    let _ = thread::Builder::new()
        .name("handoff-float".into())
        .spawn(move || float_own_window(pid, 900, 650));

    main_loop.run();
    // give the network thread a moment to send Back and close
    window.close();
    drop(window);
    drop(picture);
    drop(back_btn);
    drop(header);
    drop(title_label);
    drop(input_tx);
    drop(upd_tx);
    let _ = network.join();
    Ok(())
}

pub fn run_viewer(auth: &Auth, target: &str) -> Result<(), String> {
    run_viewer_gtk(auth.clone(), target.to_string())
}

// ---------------- Edge drop tab and file transfer progress card ----------------

#[derive(Clone)]
struct DropHover {
    edge: String,
    peer: String,
    name: String,
    cursor: (i32, i32),
    monitor: (i32, i32, i32, i32),
}

fn format_bytes(n: u64) -> String {
    const KIB: f64 = 1024.0;
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / KIB)
    } else if n < 1024 * 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (KIB * KIB))
    } else {
        format!("{:.2} GB", n as f64 / (KIB * KIB * KIB))
    }
}

fn transfer_card_text(ev: &lan_mouse_ipc::StreamEvent) -> (String, String) {
    let lan_mouse_ipc::StreamEvent::Transfer {
        direction,
        peer,
        name,
        items,
        bytes,
        total,
        percent,
        state,
    } = ev
    else {
        return ("File transfer".into(), String::new());
    };
    let sent = direction.as_str() == "sent";
    let state = state.as_str();
    let title = match state {
        "done" => {
            if sent {
                format!("Sent to {peer}")
            } else {
                format!("Received from {peer}")
            }
        }
        "cancelled" => {
            if sent {
                "Send cancelled".into()
            } else {
                "Receive cancelled".into()
            }
        }
        "failed" => {
            if sent {
                "Send failed".into()
            } else {
                "Receive failed".into()
            }
        }
        _ => {
            if sent {
                format!("Sending to {peer}")
            } else {
                format!("Receiving from {peer}")
            }
        }
    };
    let what = if *items > 1 {
        format!("{name} and {} more", *items - 1)
    } else {
        name.to_string()
    };
    let detail = if state == "cancelled" || state == "failed" {
        what
    } else {
        format!(
            "{what}  -  {percent}%  -  {} of {}",
            format_bytes(*bytes),
            format_bytes(*total)
        )
    };
    (title, detail)
}

fn send_request_bg(req: lan_mouse_ipc::FrontendRequest) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    rt.block_on(async move {
        match lan_mouse_ipc::connect_async(Some(Duration::from_millis(600))).await {
            Ok((_rx, mut tx)) => {
                if let Err(e) = tx.request(req).await {
                    log::warn!("handoff drop: send request failed: {e}");
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            Err(e) => log::warn!("handoff drop: daemon not reachable: {e}"),
        }
    });
}

fn own_window_address(pid: u32, title: &str) -> Option<String> {
    clients()
        .ok()?
        .into_iter()
        .find(|w| w.pid == pid && w.title == title)
        .map(|w| w.address)
}

/// Float a helper window once, then keep it at `(x, y)`.
fn place_own_window(
    addr_cache: &Rc<RefCell<Option<String>>>,
    last: &Rc<RefCell<(i32, i32, bool)>>,
    pid: u32,
    title: &str,
    x: i32,
    y: i32,
) {
    let mut last = last.borrow_mut();
    if last.2 && last.0 == x && last.1 == y {
        return;
    }
    if addr_cache.borrow().is_none() {
        if let Some(addr) = own_window_address(pid, title) {
            let _ = eval_window_float(&addr, true);
            *addr_cache.borrow_mut() = Some(addr);
        }
    }
    if let Some(addr) = addr_cache.borrow().clone() {
        if eval_window_move_xy(&addr, x, y).is_ok() {
            *last = (x, y, true);
        } else {
            *addr_cache.borrow_mut() = None;
        }
    }
}

fn run_edge_drop_gtk(hover: Arc<std::sync::Mutex<Option<DropHover>>>) -> Result<(), String> {
    use gtk::prelude::*;
    use gtk::{gdk, glib};
    glib::set_prgname(Some("lan-mouse-drop"));
    gtk::init().map_err(|e| format!("gtk init: {e}"))?;
    if let Some(display) = gdk::Display::default() {
        let css = gtk::CssProvider::new();
        css.load_from_data(
            ".drop-card { background: rgba(23,27,34,0.96); color: #e6e8eb; border-radius: 12px; border: 1px solid #3b82f6; padding: 10px 14px; }\n\
             .drop-title { font-weight: 700; font-size: 14px; }\n\
             .drop-sub { font-size: 11px; color: #b6becc; }\n\
             .progress-card { background: rgba(14,17,22,0.97); color: #e6e8eb; border-radius: 12px; border: 1px solid #2c3340; padding: 12px 16px; }\n\
             .progress-title { font-weight: 700; font-size: 14px; }\n\
             .progress-detail { font-size: 12px; color: #b6becc; }\n\
             progressbar trough { min-height: 6px; border-radius: 3px; background: #232a36; }\n\
             progressbar progress { min-height: 6px; border-radius: 3px; background: #3b82f6; }\n\
             button.cancel-send { background: #3a1d1d; color: #fca5a5; border-radius: 8px; border: none; padding: 4px 12px; }\n\
             button.cancel-send:hover { background: #4a2222; }",
        );
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    // Small drop tab at the facing edge. It stays where it first appears
    // while the pointer is near the edge, so a moving window cannot dodge
    // the drop.
    let drop_win = gtk::Window::new();
    drop_win.set_title(Some("Lan Mouse Drop"));
    // Force CSD negotiation first, then turn CSD off. Without an explicit
    // titlebar, Hyprland draws a server-side titlebar even when decorated
    // is false.
    let drop_empty = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    drop_win.set_titlebar(Some(&drop_empty));
    drop_win.set_decorated(false);
    drop_win.set_resizable(false);
    drop_win.set_default_size(220, 92);
    drop_win.set_focusable(false);
    let drop_box = gtk::Box::new(gtk::Orientation::Vertical, 3);
    drop_box.set_hexpand(true);
    drop_box.set_vexpand(true);
    drop_box.add_css_class("drop-card");
    let drop_title = gtk::Label::new(Some("Drop files or folders"));
    drop_title.add_css_class("drop-title");
    drop_title.set_xalign(0.0);
    let drop_sub = gtk::Label::new(Some(""));
    drop_sub.add_css_class("drop-sub");
    drop_sub.set_xalign(0.0);
    drop_box.append(&drop_title);
    drop_box.append(&drop_sub);
    drop_win.set_child(Some(&drop_box));
    let drop_peer: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    {
        let drop_peer = drop_peer.clone();
        let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        drop.set_propagation_phase(gtk::PropagationPhase::Capture);
        drop.connect_accept(|target, drag| {
            log::info!(
                "handoff drop: drag over tab (target {:?}, drag {:?})",
                target.formats(),
                drag.formats()
            );
            true
        });
        drop.connect_drop(move |_, value, _, _| {
            let Ok(list) = value.get::<gdk::FileList>() else {
                log::warn!("handoff drop: dropped data is not a file list");
                return false;
            };
            let mut seen = HashSet::new();
            let paths: Vec<String> = list
                .files()
                .iter()
                .filter_map(|f| f.path())
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|p| seen.insert(p.clone()))
                .collect();
            let peer = drop_peer.borrow().clone();
            log::info!(
                "handoff drop: {} item(s) for {peer} (paths: {:?})",
                paths.len(),
                paths
            );
            if paths.is_empty() || peer.is_empty() {
                return false;
            }
            thread::spawn(move || {
                send_request_bg(lan_mouse_ipc::FrontendRequest::SendFiles {
                    paths,
                    to: Some(peer),
                    open: false,
                });
            });
            true
        });
        drop_box.add_controller(drop);
    }

    // Progress card for sending and receiving files.
    let card_win = gtk::Window::new();
    card_win.set_title(Some("Lan Mouse Transfer"));
    let card_empty = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    card_win.set_titlebar(Some(&card_empty));
    card_win.set_decorated(false);
    card_win.set_resizable(false);
    card_win.set_default_size(340, 104);
    card_win.set_focusable(false);
    let card_box = gtk::Box::new(gtk::Orientation::Vertical, 5);
    card_box.add_css_class("progress-card");
    let card_title = gtk::Label::new(Some("File transfer"));
    card_title.add_css_class("progress-title");
    card_title.set_xalign(0.0);
    let card_detail = gtk::Label::new(Some(""));
    card_detail.add_css_class("progress-detail");
    card_detail.set_xalign(0.0);
    card_detail.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    let card_bar = gtk::ProgressBar::new();
    card_bar.set_show_text(false);
    card_bar.set_fraction(0.0);
    card_bar.set_hexpand(true);
    card_bar.set_valign(gtk::Align::Center);
    let card_cancel = gtk::Button::with_label("Cancel");
    card_cancel.add_css_class("cancel-send");
    card_cancel.set_visible(false);
    let card_bottom = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    card_bottom.append(&card_bar);
    card_bottom.append(&card_cancel);
    card_box.append(&card_title);
    card_box.append(&card_detail);
    card_box.append(&card_bottom);
    card_win.set_child(Some(&card_box));
    card_cancel.connect_clicked(move |button| {
        button.set_sensitive(false);
        button.set_label("Stopping...");
        thread::spawn(move || {
            send_request_bg(lan_mouse_ipc::FrontendRequest::CancelTransfer);
        });
    });

    let (tx, rx) = std_mpsc::channel::<lan_mouse_ipc::StreamEvent>();
    let _ = thread::Builder::new()
        .name("handoff-drop-ipc".into())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                loop {
                    if let Ok((mut ev_rx, mut req_tx)) =
                        lan_mouse_ipc::connect_async(Some(Duration::from_millis(600))).await
                    {
                        let _ = req_tx.request(lan_mouse_ipc::FrontendRequest::Sync).await;
                        while let Some(ev) = ev_rx.next().await {
                            match ev {
                                Ok(lan_mouse_ipc::FrontendEvent::Stream(
                                    e @ lan_mouse_ipc::StreamEvent::Transfer { .. },
                                )) => {
                                    let _ = tx.send(e);
                                }
                                Ok(_) => {}
                                Err(_) => break,
                            }
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(1000)).await;
                }
            });
        });

    let pid = std::process::id();
    let drop_addr: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let card_addr: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let last_drop_pos = Rc::new(RefCell::new((0i32, 0i32, false)));
    let last_card_pos = Rc::new(RefCell::new((0i32, 0i32, false)));
    let drop_shown = Rc::new(Cell::new(false));
    let card_shown = Rc::new(Cell::new(false));
    let card_hide_at: Rc<RefCell<Option<Instant>>> = Rc::new(RefCell::new(None));
    let last_monitor = Rc::new(Cell::new((0i32, 0i32, 1920i32, 1080i32)));

    let main_loop = glib::MainLoop::new(None, false);
    glib::timeout_add_local(Duration::from_millis(120), move || {
        // Show the drop tab near the pointer while it is close to a facing edge.
        let h = hover.lock().ok().and_then(|g| g.clone());
        if let Some(h) = h {
            *drop_peer.borrow_mut() = h.peer.clone();
            drop_sub.set_text(&format!("Send to {}", h.name));
            last_monitor.set(h.monitor);
            if !drop_shown.get() {
                // Show without asking for focus: taking focus during a file
                // drag makes the file manager cancel the drag.
                log::info!("handoff drop: tab open near {} edge for {}", h.edge, h.peer);
                drop_win.set_visible(true);
                drop_shown.set(true);
            }
            // Place the tab once at the edge, flush with the screen edge, and
            // leave it still while the pointer is near that edge. A window
            // that chases the pointer can dodge the drop.
            if !last_drop_pos.borrow().2 {
                let (mx, my, mw, mh) = h.monitor;
                let (x, y) = match h.edge.as_str() {
                    "left" => (mx, (h.cursor.1 - 46).clamp(my + 40, my + mh - 132)),
                    "right" => (
                        mx + mw - 220,
                        (h.cursor.1 - 46).clamp(my + 40, my + mh - 132),
                    ),
                    "top" => ((h.cursor.0 - 110).clamp(mx + 20, mx + mw - 240), my),
                    "bottom" => (
                        (h.cursor.0 - 110).clamp(mx + 20, mx + mw - 240),
                        my + mh - 92,
                    ),
                    _ => (mx, my + 40),
                };
                place_own_window(&drop_addr, &last_drop_pos, pid, "Lan Mouse Drop", x, y);
            }
        } else if drop_shown.get() {
            drop_win.set_visible(false);
            drop_shown.set(false);
            *drop_addr.borrow_mut() = None;
            *last_drop_pos.borrow_mut() = (0, 0, false);
        }

        while let Ok(ev) = rx.try_recv() {
            let lan_mouse_ipc::StreamEvent::Transfer {
                direction,
                percent,
                state,
                ..
            } = &ev
            else {
                continue;
            };
            let (title, detail) = transfer_card_text(&ev);
            card_title.set_text(&title);
            card_detail.set_text(&detail);
            card_bar.set_fraction(*percent as f64 / 100.0);
            let sending = direction.as_str() == "sent"
                && (state.as_str() == "started" || state.as_str() == "progress");
            card_cancel.set_visible(sending);
            if sending {
                card_cancel.set_sensitive(true);
                card_cancel.set_label("Cancel");
            }
            if state.as_str() == "started" || state.as_str() == "progress" {
                *card_hide_at.borrow_mut() = None;
            } else {
                *card_hide_at.borrow_mut() = Some(Instant::now() + Duration::from_secs(4));
            }
            if !card_shown.get() {
                card_win.set_visible(true);
                card_shown.set(true);
            }
        }

        if card_shown.get() {
            let hide = card_hide_at
                .borrow()
                .map(|t| Instant::now() >= t)
                .unwrap_or(false);
            if hide {
                card_win.set_visible(false);
                card_shown.set(false);
                *card_hide_at.borrow_mut() = None;
                *card_addr.borrow_mut() = None;
                *last_card_pos.borrow_mut() = (0, 0, false);
            } else {
                let (mx, my, mw, _mh) = last_monitor.get();
                place_own_window(
                    &card_addr,
                    &last_card_pos,
                    pid,
                    "Lan Mouse Transfer",
                    mx + mw - 360,
                    my + 18,
                );
            }
        }
        glib::ControlFlow::Continue
    });
    main_loop.run();
    Ok(())
}

fn start_edge_drop(hover: Arc<std::sync::Mutex<Option<DropHover>>>) {
    let _ = thread::Builder::new()
        .name("handoff-drop-ui".into())
        .spawn(move || {
            if let Err(e) = run_edge_drop_gtk(hover) {
                log::warn!("handoff edge drop UI: {e}");
            }
        });
}

/// Start both user services if they are not running yet.
fn service_exe_deleted(unit: &str) -> bool {
    let out = std::process::Command::new("systemctl")
        .args(["--user", "show", "-p", "MainPID", "--value", unit])
        .output();
    let Ok(out) = out else { return false };
    let Ok(pid) = String::from_utf8_lossy(&out.stdout).trim().parse::<u32>() else {
        return false;
    };
    if pid == 0 {
        return false;
    }
    std::fs::read_link(format!("/proc/{pid}/exe"))
        .map(|p| p.to_string_lossy().ends_with(" (deleted)"))
        .unwrap_or(false)
}

/// Make sure the app launcher has a clickable "Start Lan Mouse" entry.
/// Login auto-start is set up by `ensure_login_start`.
fn ensure_launcher() {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return;
    };
    let launcher = home.join(".local/bin/lan-mouse-start");
    let script = "#!/bin/sh\nexec \"$HOME/.local/bin/lan-mouse\" start\n";
    if let Some(dir) = launcher.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if fs::read_to_string(&launcher).ok().as_deref() != Some(script)
        && fs::write(&launcher, script).is_ok()
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755));
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"));
    let apps = data.join("applications");
    let _ = fs::create_dir_all(&apps);
    let desktop = apps.join("lan-mouse-start.desktop");
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Start Lan Mouse\nComment=Start basic mouse, keyboard and clipboard sharing. Stops window handoff and clears Transfer mode.\nExec={}\nIcon=input-mouse\nTerminal=false\nCategories=Utility;Network;\nStartupNotify=false\n",
        launcher.display()
    );
    if fs::read_to_string(&desktop).ok().as_deref() != Some(text.as_str()) {
        let _ = fs::write(&desktop, text);
    }
}

/// Enable the Linux mouse service for the graphical login session. Windows
/// stays manual. The handoff unit is never enabled: it starts only while
/// Transfer mode is on for this session.
fn ensure_login_start() {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return;
    };
    let config_home = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    let unit_dir = config_home.join("systemd/user");
    let unit = unit_dir.join("lan-mouse.service");
    if !unit.is_file() {
        return;
    }
    let wants = unit_dir.join("graphical-session.target.wants");
    let _ = fs::create_dir_all(&wants);
    let link = wants.join("lan-mouse.service");
    if fs::read_link(&link).ok().as_deref() != Some(unit.as_path()) {
        let _ = fs::remove_file(&link);
        let _ = std::os::unix::fs::symlink(&unit, &link);
    }
    // The wake timer starts the mouse service again after idle shutdown as
    // soon as the paired PC answers ping.
    let wake_unit = unit_dir.join("lan-mouse-wake.timer");
    let wake_link = wants.join("lan-mouse-wake.timer");
    if wake_unit.is_file() {
        if fs::read_link(&wake_link).ok().as_deref() != Some(wake_unit.as_path()) {
            let _ = fs::remove_file(&wake_link);
            let _ = std::os::unix::fs::symlink(&wake_unit, &wake_link);
        }
    } else {
        let _ = fs::remove_file(&wake_link);
    }
    let _ = fs::remove_file(wants.join("lan-mouse-handoff.service"));
    for dir in ["default.target.wants", "multi-user.target.wants"] {
        for name in [
            "lan-mouse.service",
            "lan-mouse-handoff.service",
            "lan-mouse-wake.timer",
        ] {
            let _ = fs::remove_file(unit_dir.join(dir).join(name));
        }
    }
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .output();
    let _ = std::process::Command::new("systemctl")
        .args(["--user", "disable", "lan-mouse-handoff.service"])
        .output();
    if wake_unit.is_file() {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "start", "lan-mouse-wake.timer"])
            .output();
    }
}

/// Basic start: enable login start, stop window handoff, clear Transfer mode,
/// restart mouse sharing. Old config values cannot turn extras on.
pub fn start_basic(_config: &crate::config::Config) -> Result<(), String> {
    crate::extras::clear();
    ensure_launcher();
    ensure_login_start();
    let _ = Command::new("systemctl")
        .args(["--user", "enable", "lan-mouse.service"])
        .output();
    let _ = Command::new("systemctl")
        .args(["--user", "stop", "lan-mouse-handoff.service"])
        .output();
    let status = Command::new("systemctl")
        .args(["--user", "restart", "lan-mouse.service"])
        .status()
        .map_err(|e| format!("systemctl: {e}"))?;
    if !status.success() {
        return Err("could not start Lan Mouse service".into());
    }
    log::info!("basic start: mouse service restarted, window handoff stopped");
    Ok(())
}

pub fn ensure(config: &crate::config::Config) -> Result<(), String> {
    ensure_launcher();
    ensure_login_start();
    // After an update the old daemon keeps running from the replaced inode.
    // Restart instead of leaving that stale process in place.
    let stale = service_exe_deleted("lan-mouse.service")
        || service_exe_deleted("lan-mouse-handoff.service");
    let action = if stale { "restart" } else { "start" };
    if stale {
        log::info!("restarting Lan Mouse services: binary was replaced on disk");
    }
    let status = std::process::Command::new("systemctl")
        .args(["--user", action, "lan-mouse.service"])
        .status()
        .map_err(|e| format!("systemctl: {e}"))?;
    if !status.success() {
        return Err("could not start Lan Mouse service".into());
    }
    if crate::extras::handoff_allowed(config) {
        let status = std::process::Command::new("systemctl")
            .args(["--user", action, "lan-mouse-handoff.service"])
            .status()
            .map_err(|e| format!("systemctl: {e}"))?;
        if !status.success() {
            return Err("could not start Lan Mouse handoff service".into());
        }
    } else {
        let _ = std::process::Command::new("systemctl")
            .args(["--user", "stop", "lan-mouse-handoff.service"])
            .output();
    }
    Ok(())
}

fn state_path(name: &str) -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(name)
}

fn left_state_path() -> PathBuf {
    state_path("lan-mouse-left")
}

fn install_input_hook(left_path: &Path) {
    let left_path = left_path
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let script = format!(
        r#"if _G.lm_hook_v2 and _G.lm_mouse_binds and _G.lm_drop_rules then return "ok" end
local left_path = "{left_path}"
local s = {{ left = false }}
local function write_left()
  local out = io.open(left_path, "w"); if out then out:write(s.left and "1" or "0"); out:close() end
end
write_left()
_G.lm_clear_mouse = function()
  s.left = false
  write_left()
end
if not _G.lm_mouse_binds then
  local press = hl.bind("mouse:272", function()
    if not s.left then s.left = true; write_left() end
  end, {{ non_consuming = true }})
  local release = hl.bind("mouse:272", function()
    if s.left then s.left = false; write_left() end
  end, {{ release = true, non_consuming = true }})
  _G.lm_mouse_binds = {{ press, release }}
end
if not _G.lm_drop_rules then
  _G.lm_drop_rules = hl.window_rule({{
    name = "lan-mouse-drop",
    match = {{ title = "^(Lan Mouse Drop|Lan Mouse Transfer)$" }},
    float = true,
    no_initial_focus = true,
    no_focus = true,
    no_anim = true,
    suppress_event = "activate activatefocus",
  }})
end
_G.lm_hook_v2 = true
return "ok""#
    );
    match socket_request(&format!("eval {script}")) {
        Some(out) if out == "ok" => {}
        Some(out) => log::warn!("handoff input hook: {out}"),
        None => {
            let _ = Command::new("hyprctl").arg("eval").arg(script).output();
        }
    }
}

fn state_marked(path: &Path) -> bool {
    fs::read_to_string(path)
        .map(|s| s.trim() == "1")
        .unwrap_or(false)
}

/// Clear the Lua left-button flag after the pointer went to the other PC,
/// where the release event cannot reach the local Hyprland hook.
fn reset_left_hook() {
    let _ = socket_eval("if _G.lm_clear_mouse then _G.lm_clear_mouse() end");
}

fn edge_near(cursor: (i32, i32), mon: (i32, i32, i32, i32), edge: &str) -> bool {
    let (mx, my, mw, mh) = mon;
    match edge {
        "left" => cursor.0 <= mx + 160,
        "right" => cursor.0 >= mx + mw - 160,
        "top" => cursor.1 <= my + 160,
        "bottom" => cursor.1 >= my + mh - 160,
        _ => false,
    }
}

/// Smaller band for the drop tab, which is about as wide as this zone.
fn drop_edge_near(cursor: (i32, i32), mon: (i32, i32, i32, i32), edge: &str) -> bool {
    let (mx, my, mw, mh) = mon;
    match edge {
        "left" => cursor.0 <= mx + 100,
        "right" => cursor.0 >= mx + mw - 100,
        "top" => cursor.1 <= my + 100,
        "bottom" => cursor.1 >= my + mh - 100,
        _ => false,
    }
}

fn window_at_edge(w: &HyprWindow, mon: (i32, i32, i32, i32), edge: &str) -> bool {
    let (mx, my, mw, mh) = mon;
    match edge {
        "left" => w.at.0 <= mx + 16,
        "right" => w.at.0 + w.size.0 as i32 >= mx + mw - 16,
        "top" => w.at.1 <= my + 16,
        "bottom" => w.at.1 + w.size.1 as i32 >= my + mh - 16,
        _ => false,
    }
}

pub fn watch(
    cfg: &HandoffConfig,
    config_path: &std::path::Path,
    targets: Vec<HandoffTarget>,
    persistent: bool,
    mouse_port: u16,
    idle_minutes: u64,
) -> Result<(), String> {
    let summary: Vec<String> = targets
        .iter()
        .map(|t| format!("{} ({}) on {}", t.name, t.peer, t.edge))
        .collect();
    log::info!("handoff watcher ready: {}", summary.join(", "));
    if targets.is_empty() {
        return Err("no handoff targets configured".into());
    }
    cleanup_stale_headless();
    let hover: Arc<std::sync::Mutex<Option<DropHover>>> = Arc::new(std::sync::Mutex::new(None));
    start_edge_drop(hover.clone());
    let left_path = left_state_path();
    let capture_path = crate::runtime_state_path("lan-mouse-captured");
    let drop_armed_path = crate::runtime_state_path("lan-mouse-drop");
    let f1_path = crate::runtime_state_path(crate::extras::F1_HELD_FILE);
    let _ = fs::remove_file(&drop_armed_path);
    install_input_hook(&left_path);
    let mut last_input_hook = Instant::now();
    let mut last_left_reset = Instant::now() - Duration::from_secs(2);
    let mut last_left_touch = Instant::now() - Duration::from_secs(2);
    let mut moved_at: HashMap<String, (i32, i32, Instant)> = HashMap::new();
    let mut triggered: HashSet<String> = HashSet::new();
    let mut cooldown_until = Instant::now() - Duration::from_secs(1);
    let mut monitors: Vec<Value> = Vec::new();
    let mut last_monitors = Instant::now() - Duration::from_secs(10);
    let mut last_peer_seen = Instant::now();
    let mut last_idle_check = Instant::now();
    let idle_limit =
        (idle_minutes > 0).then(|| Duration::from_secs(idle_minutes.saturating_mul(60)));
    let exe = crate::current_exe().map_err(|e| e.to_string())?;
    loop {
        // Poll slowly and only enumerate windows while the pointer is near the
        // facing edge. This keeps the watcher almost idle on the CPU.
        thread::sleep(Duration::from_millis(90));
        if last_idle_check.elapsed() >= super::IDLE_CHECK {
            last_idle_check = Instant::now();
            if super::peer_contact(&targets, cfg.offer_port, mouse_port) {
                last_peer_seen = Instant::now();
            } else if idle_limit.is_some_and(|limit| last_peer_seen.elapsed() >= limit) {
                log::warn!(
                    "no peer detected for {idle_minutes} minute(s); shutting Lan Mouse handoff off"
                );
                crate::extras::clear();
                return Ok(());
            }
        }
        if last_input_hook.elapsed() >= Duration::from_secs(2) {
            last_input_hook = Instant::now();
            install_input_hook(&left_path);
        }
        if !persistent && !crate::extras::is_on() {
            if let Ok(mut guard) = hover.lock() {
                *guard = None;
            }
            let _ = fs::remove_file(&drop_armed_path);
            triggered.clear();
            continue;
        }
        let Ok(cursor) = cursor_pos() else { continue };
        if last_monitors.elapsed() >= Duration::from_secs(1) {
            last_monitors = Instant::now();
            monitors = monitors_json()
                .unwrap_or_default()
                .into_iter()
                .filter(|m| {
                    !m.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .starts_with("lm-handoff-")
                })
                .collect();
        }
        if monitors.is_empty() {
            continue;
        }
        let mon = monitors
            .iter()
            .find(|m| {
                let x = m.get("x").and_then(Value::as_i64).unwrap_or(0) as i32;
                let y = m.get("y").and_then(Value::as_i64).unwrap_or(0) as i32;
                let w = m.get("width").and_then(Value::as_i64).unwrap_or(1920) as i32;
                let h = m.get("height").and_then(Value::as_i64).unwrap_or(1080) as i32;
                cursor.0 >= x && cursor.0 < x + w && cursor.1 >= y && cursor.1 < y + h
            })
            .or_else(|| monitors.first());
        let (mx, my, mw, mh) = mon
            .map(|m| {
                (
                    m.get("x").and_then(Value::as_i64).unwrap_or(0) as i32,
                    m.get("y").and_then(Value::as_i64).unwrap_or(0) as i32,
                    m.get("width").and_then(Value::as_i64).unwrap_or(1920) as i32,
                    m.get("height").and_then(Value::as_i64).unwrap_or(1080) as i32,
                )
            })
            .unwrap_or((0, 0, 1920, 1080));
        // Pointer sharing can move the cursor to the other PC at the edge, so
        // also accept a drag that pushes the window itself to a facing edge.
        let bounds = (mx, my, mw, mh);
        let captured = state_marked(&capture_path);
        let left_down = state_marked(&left_path);
        if left_down && !captured && last_left_touch.elapsed() >= Duration::from_millis(300) {
            last_left_touch = Instant::now();
            // Keep the left-button block fresh while the watcher runs. A
            // stopped watcher stops refreshing it, so the mouse daemon lets
            // the marker expire instead of blocking screen edges forever.
            if let Ok(file) = fs::File::options().write(true).open(&left_path) {
                let _ = file.set_modified(std::time::SystemTime::now());
            }
        }
        if captured && left_down && last_left_reset.elapsed() >= Duration::from_secs(2) {
            last_left_reset = Instant::now();
            reset_left_hook();
        }
        // The drop tab opens only while the left mouse button is held near a
        // facing edge and this PC is not forwarding the pointer to the other
        // PC. Normal pointer movement over the edge stays clean.
        let drop_ok = !captured && left_down && Instant::now() >= cooldown_until;
        let near_edge = targets.iter().any(|t| edge_near(cursor, bounds, &t.edge));
        let drop_target = if drop_ok {
            targets
                .iter()
                .find(|t| drop_edge_near(cursor, bounds, &t.edge))
                .cloned()
        } else {
            None
        };
        if let Ok(mut guard) = hover.lock() {
            *guard = drop_target.as_ref().map(|t| DropHover {
                edge: t.edge.clone(),
                peer: t.peer.clone(),
                name: t.name.clone(),
                cursor,
                monitor: bounds,
            });
        }
        // Keep the mouse daemon from forwarding the pointer across this edge
        // while the drop tab is open, so the drag can reach the tab.
        match drop_target.as_ref() {
            Some(t) => {
                let _ = fs::write(&drop_armed_path, &t.edge);
            }
            None => {
                let _ = fs::remove_file(&drop_armed_path);
            }
        }
        if !near_edge {
            triggered.clear();
            continue;
        }
        let Ok(all) = clients() else { continue };
        let now = Instant::now();
        for w in all {
            if !w.allowed(cfg) {
                moved_at.remove(&w.address);
                continue;
            }
            let on_visible = monitors.iter().any(|m| {
                let x = m.get("x").and_then(Value::as_i64).unwrap_or(0) as i32;
                let y = m.get("y").and_then(Value::as_i64).unwrap_or(0) as i32;
                let mon_w = m.get("width").and_then(Value::as_i64).unwrap_or(1920) as i32;
                let mon_h = m.get("height").and_then(Value::as_i64).unwrap_or(1080) as i32;
                w.at.0 < x + mon_w
                    && w.at.0 + w.size.0 as i32 > x
                    && w.at.1 < y + mon_h
                    && w.at.1 + w.size.1 as i32 > y
            });
            if !on_visible {
                // On the hidden handoff monitor: keep the trigger state so a
                // restored window at the edge is not sent out again.
                continue;
            }
            let entry = moved_at.entry(w.address.clone()).or_insert((
                w.at.0,
                w.at.1,
                now - Duration::from_secs(10),
            ));
            if entry.0 != w.at.0 || entry.1 != w.at.1 {
                *entry = (w.at.0, w.at.1, now);
            }
            let moved_recently = entry.2.elapsed() < Duration::from_millis(600);
            let pad = 40i32;
            let inside = cursor.0 >= w.at.0 - pad
                && cursor.0 <= w.at.0 + w.size.0 as i32 + pad
                && cursor.1 >= w.at.1 - pad
                && cursor.1 <= w.at.1 + w.size.1 as i32 + pad;
            let Some(target) = targets.iter().find(|t| {
                edge_near(cursor, bounds, &t.edge) && window_at_edge(&w, bounds, &t.edge)
            }) else {
                triggered.remove(&w.address);
                continue;
            };
            if moved_recently && inside {
                // Moving an allowed window to the edge is a window handoff,
                // not a file drop. Keep the drop tab out of the way.
                if let Ok(mut guard) = hover.lock() {
                    *guard = None;
                }
                let _ = fs::remove_file(&drop_armed_path);
            }
            let ready = now >= cooldown_until;
            if super::should_handoff(
                state_marked(&f1_path),
                moved_recently,
                inside,
                triggered.contains(&w.address),
                ready,
            ) {
                triggered.insert(w.address.clone());
                cooldown_until = now + Duration::from_secs(3);
                let edge = target.edge.clone();
                let peer = target.peer.clone();
                log::info!(
                    "F1 held at {edge} edge: handing off {} ({}) to {peer}",
                    w.class,
                    w.title
                );
                let exe = exe.clone();
                let addr = w.address.clone();
                let config_path = config_path.to_path_buf();
                let _ = thread::Builder::new()
                    .name("handoff-trigger".into())
                    .spawn(move || {
                        let status = Command::new(exe)
                            .arg("--config")
                            .arg(&config_path)
                            .args(["handoff", "send", "--address", &addr, "--peer", &peer])
                            .status();
                        if let Err(e) = status {
                            log::warn!("handoff send: {e}");
                        }
                    });
            } else if moved_recently && inside && !triggered.contains(&w.address) && ready {
                triggered.insert(w.address.clone());
                log::info!(
                    "window at edge without F1: keeping {} ({}) on this PC",
                    w.class,
                    w.title
                );
            }
        }
    }
}

#[allow(dead_code)]
fn _offer_port_default() -> u16 {
    DEFAULT_OFFER_PORT
}
