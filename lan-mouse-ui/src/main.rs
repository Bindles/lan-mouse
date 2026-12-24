#![cfg_attr(windows, windows_subsystem = "windows")]

mod text_input;

use std::{
    cell::RefCell,
    fs,
    net::IpAddr,
    path::PathBuf,
    process::Command,
    str::FromStr,
    time::{Duration, Instant},
};

use futures::StreamExt;
use gpui::{
    App, Bounds, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, FontWeight, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use lan_mouse_center::{CenterReport, format_bytes as center_bytes, format_duration};
use lan_mouse_ipc::{
    ClientConfig, ClientHandle, ClientState, FrontendEvent, FrontendRequest, Position, Status,
    StreamEvent, connect_async,
};
use tokio::sync::mpsc as tokio_mpsc;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

use crate::text_input::TextInput;

const BG: u32 = 0x0e1116;
const CARD: u32 = 0x171b22;
const CARD_INNER: u32 = 0x12161d;
const BORDER: u32 = 0x232a36;
const TEXT: u32 = 0xe6e8eb;
const MUTED: u32 = 0x8b93a1;
const ACCENT: u32 = 0x2563eb;
const OK_GREEN: u32 = 0x3ddc84;
const READY_BLUE: u32 = 0x60a5fa;

#[derive(Clone, Copy, PartialEq)]
enum TaskState {
    Done,
    Built,
    Next,
}

struct RoadTask {
    area: &'static str,
    title: &'static str,
    detail: &'static str,
    state: TaskState,
}

const ROAD_TASKS: &[RoadTask] = &[
    RoadTask {
        area: "Urgent",
        title: "Mouse and keyboard on both PCs",
        detail: "Mouse and keyboard share on both PCs. Linux starts at login; Windows starts with one click.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "Urgent",
        title: "Linux auto-start",
        detail: "Mouse sharing starts at graphical login on Linux. Handoff starts only while extras are on.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Urgent",
        title: "Start Lan Mouse (Windows manual)",
        detail: "Linux has an app launcher. Windows stays manual and has a Desktop and Start Menu shortcut.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Urgent",
        title: "F1 tap: Options",
        detail: "Tap F1 to open Options: lock the mouse to this PC (Game mode) or turn on Transfer mode with confirmation. Both start off.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Urgent",
        title: "Transfer mode: opt-in extras",
        detail: "Clipboard sync, file drag, window handoff, desk messages, phone page, Transfer and Game mode stay off. Turning on window handoff needs explicit confirmation in Options (F1).",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Next",
        title: "File drag to the edge",
        detail: "Hold the mouse near the edge to open the drop tab; progress card has Cancel. Two-PC check pending.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Next",
        title: "Drag process or window to other PC",
        detail: "Hold F1 and drag an allowed window to the edge to send it. Send back restores it. Two-PC check pending.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Next",
        title: "Reboot test on both PCs",
        detail: "Check Linux login start, manual Windows start, F1 tap opens Options, and the mouse link.",
        state: TaskState::Next,
    },
    RoadTask {
        area: "1.0 done",
        title: "Clipboard and files",
        detail: "Text, rich text, images and copied files work between the PCs.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "Finish 1.0",
        title: "FIN-01 Install Windows build",
        detail: "New build adds Start Lan Mouse and F1. Copy it, run handoff update, then check on Windows.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Finish 1.0",
        title: "FIN-02 Two-PC check scripts",
        detail: "Linux script passes 14/14 and Windows script passes 12/12.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "Finish 1.0",
        title: "FIN-03 Fix failures",
        detail: "Stuck Ctrl fixed: key-up pass-through, drag/Ctrl capture block, auto release on link loss.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "Finish 1.0",
        title: "FIN-04 File drag to the edge",
        detail: "Hold the mouse near the edge to open the drop tab; progress card has Cancel.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Finish 1.0",
        title: "FIN-05 Drop files on a viewer",
        detail: "Dropped files open on the source PC, no duplicates. Check pending.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Finish 1.0",
        title: "FIN-06 Viewer and settings look",
        detail: "Same dark header on both PCs; simple text in easy English.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Finish 1.0",
        title: "FIN-07 Reconnect and held keys",
        detail: "Link loss, no-ack and rescue release capture and keys; real drop check pending.",
        state: TaskState::Next,
    },
    RoadTask {
        area: "Finish 1.0",
        title: "FIN-08 Reboot test and 1.0 tag",
        detail: "Full check after a reboot on both PCs, then tag 1.0.",
        state: TaskState::Next,
    },
    RoadTask {
        area: "Setup",
        title: "SETUP-01 Find PCs on the LAN",
        detail: "UDP probe on 4243 lists Lan Mouse PCs and other LAN PCs.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "Setup",
        title: "SETUP-02 Public fingerprint",
        detail: "status --json shows self_fingerprint; no secrets.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "Setup",
        title: "SETUP-03 Remote install",
        detail: "install-on copies the binary over SSH or WinRM and starts services.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Setup",
        title: "SETUP-04 One-click pair",
        detail: "Both configs are written and the edge is set; no fingerprint typed.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Setup",
        title: "SETUP-05 PCs view",
        detail: "List PCs with state and one Install or Update button.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Setup",
        title: "SETUP-06 Firewall helper",
        detail: "Add only missing rules for 4242 and 4243; no silent elevation.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Setup",
        title: "SETUP-07 One-click update",
        detail: "Push this build, restart, and check the version.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "Setup",
        title: "SETUP-08 Safety and docs",
        detail: "Keys stay local; 4th PC refused; SETUP.md says what is sent.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "3 PCs",
        title: "PC3-01 Cap at 3 PCs",
        detail: "Self plus 2 peers max; a 4th PC gets one clear line. Unit tests pass.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "3 PCs",
        title: "PC3-02 Handoff per edge",
        detail: "One handoff target per edge; live check pending.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "3 PCs",
        title: "PC3-03 Three-way files",
        detail: "Copy once, paste on either PC; files go to every linked PC. Unit tests pass.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "3 PCs",
        title: "PC3-04 Status schema 2",
        detail: "peers list and handoff targets for 3 PCs.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "3 PCs",
        title: "PC3-05 Manager map",
        detail: "Simple desk map with 3 PCs and edges; remove works.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "3 PCs",
        title: "PC3-06 Three-PC real test",
        detail: "Full check with a 3rd PC at 10.0.0.168 right; no synthetic input on Windows.",
        state: TaskState::Next,
    },
    RoadTask {
        area: "Control center",
        title: "CC-01 Control center",
        detail: "Device manager, network manager and command runner in Settings; live look check passed.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "Control center",
        title: "CC-02 Command Center app",
        detail: "Lightweight window for all PCs; live check passed for single window, Ping all and Update all.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "PC bus",
        title: "BUS-01 Message frame",
        detail: "Short typed message over the existing TLS link. Live on both PCs.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "PC bus",
        title: "BUS-02 send and listen",
        detail: "lan-mouse send and listen --json give JSON lines.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "PC bus",
        title: "BUS-03 Peer targeting",
        detail: "Send to a PC by name, IP or client id; 3-PC check pending.",
        state: TaskState::Built,
    },
    RoadTask {
        area: "PC bus",
        title: "BUS-04 Docs and examples",
        detail: "Bash, Python and Go examples for other tools. Go snippets build.",
        state: TaskState::Done,
    },
    RoadTask {
        area: "PC bus",
        title: "BUS-05 BuffDeck hook",
        detail: "BuffDeck reads status and calls discover and install-on.",
        state: TaskState::Next,
    },
];

#[derive(Clone)]
struct PcRow {
    name: String,
    ip: String,
    os: String,
    version: String,
    installed: bool,
    mouse_active: bool,
    handoff_active: bool,
}

enum PcMsg {
    Discovered(Vec<PcRow>),
    InstallDone(String, bool),
    CommandDone(String, String, bool),
}

fn lan_mouse_exe() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for c in [dir.join("lan-mouse"), dir.join("lan-mouse.exe")] {
            if c.is_file() {
                return c;
            }
        }
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".local")
        .join("bin")
        .join("lan-mouse")
}

fn command_center_exe() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let c = dir.join("lan-mouse-command-center");
        if c.is_file() {
            return c;
        }
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".local")
        .join("bin")
        .join("lan-mouse-command-center")
}

fn parse_pcs(json: &str) -> Vec<PcRow> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    v.get("pcs")
        .and_then(|p| p.as_array())
        .map(|list| {
            list.iter()
                .map(|p| PcRow {
                    name: p
                        .get("name")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    ip: p
                        .get("ip")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    os: p
                        .get("os")
                        .and_then(|x| x.as_str())
                        .unwrap_or("unknown")
                        .to_string(),
                    version: p
                        .get("version")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    installed: p
                        .get("installed")
                        .and_then(|x| x.as_bool())
                        .unwrap_or(false),
                    mouse_active: p
                        .get("mouse_active")
                        .and_then(|x| x.as_bool())
                        .unwrap_or(false),
                    handoff_active: p
                        .get("handoff_active")
                        .and_then(|x| x.as_bool())
                        .unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn pc_json_message(out: &str, ok: bool) -> String {
    let line = out
        .lines()
        .rev()
        .find(|l| l.trim_start().starts_with('{'))
        .unwrap_or("");
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(line)
        && let Some(m) = v.get("message").and_then(|x| x.as_str())
        && !m.is_empty()
    {
        return m.to_string();
    }
    if ok {
        "Done".into()
    } else {
        "Could not finish. Check the other PC and try again.".into()
    }
}

struct HandoffInfo {
    allow: Vec<String>,
    peer: String,
    edge: String,
    quality: u8,
    max_fps: u32,
    download_dir: String,
}

fn config_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(".config")
        .join("lan-mouse")
}

fn load_handoff_info() -> HandoffInfo {
    let dir = config_dir();
    let mut info = HandoffInfo {
        allow: Vec::new(),
        peer: "-".into(),
        edge: "-".into(),
        quality: 82,
        max_fps: 20,
        download_dir: "Downloads/Lan Mouse".into(),
    };
    if let Ok(text) = fs::read_to_string(dir.join("handoff.toml"))
        && let Ok(v) = text.parse::<toml::Value>()
    {
        if let Some(a) = v.get("allow").and_then(|x| x.as_array()) {
            info.allow = a
                .iter()
                .filter_map(|x| x.as_str().map(str::to_owned))
                .collect();
        }
        if let Some(p) = v.get("peer_ip").and_then(|x| x.as_str()) {
            info.peer = p.to_string();
        }
        if let Some(e) = v.get("edge").and_then(|x| x.as_str()) {
            info.edge = e.to_string();
        }
        if let Some(q) = v.get("jpeg_quality").and_then(|x| x.as_integer()) {
            info.quality = q as u8;
        }
        if let Some(f) = v.get("max_fps").and_then(|x| x.as_integer()) {
            info.max_fps = f as u32;
        }
    }
    if let Some(dir) = dir.parent().map(|p| p.join("lan-mouse"))
        && let Ok(text) = fs::read_to_string(dir.join("config.toml"))
        && let Ok(v) = text.parse::<toml::Value>()
    {
        if let Some(client) = v
            .get("clients")
            .and_then(|c| c.as_array())
            .and_then(|c| c.first())
        {
            if info.peer == "-"
                && let Some(ip) = client
                    .get("ips")
                    .and_then(|i| i.as_array())
                    .and_then(|i| i.first())
                    .and_then(|x| x.as_str())
            {
                info.peer = ip.to_string();
            }
            if info.edge == "-"
                && let Some(pos) = client.get("position").and_then(|x| x.as_str())
            {
                info.edge = pos.to_string();
            }
        }
        if let Some(dir) = v.get("download_dir").and_then(|x| x.as_str()) {
            info.download_dir = dir.to_string();
        }
    }
    info
}

fn run_handoff_ensure() -> bool {
    let candidates = [
        PathBuf::from("lan-mouse"),
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".local")
            .join("bin")
            .join("lan-mouse"),
    ];
    for exe in candidates {
        if let Ok(status) = Command::new(&exe).arg("start").status()
            && status.success()
        {
            return true;
        }
    }
    false
}

enum BridgeMsg {
    Connected,
    Disconnected,
    Event(Box<FrontendEvent>),
}

/// Talk to the running daemon over its local socket (Unix) or loopback TCP
/// (Windows), and forward events to the GPUI thread.
fn spawn_bridge(
    tx: tokio_mpsc::UnboundedSender<BridgeMsg>,
) -> tokio_mpsc::UnboundedSender<FrontendRequest> {
    let (req_tx, mut req_rx) = tokio_mpsc::unbounded_channel::<FrontendRequest>();
    std::thread::Builder::new()
        .name("lan-mouse-ipc".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = tx.send(BridgeMsg::Event(Box::new(FrontendEvent::Error(format!(
                        "cannot start runtime: {e}"
                    )))));
                    return;
                }
            };
            rt.block_on(async move {
                let mut was_connected = false;
                loop {
                    match connect_async(Some(Duration::from_millis(700))).await {
                        Ok((mut rx, mut writer)) => {
                            let _ = tx.send(BridgeMsg::Connected);
                            let _ = writer.request(FrontendRequest::Sync).await;
                            loop {
                                tokio::select! {
                                    ev = rx.next() => match ev {
                                        Some(Ok(ev)) => {
                                            if tx.send(BridgeMsg::Event(Box::new(ev))).is_err() {
                                                return;
                                            }
                                        }
                                        _ => break,
                                    },
                                    req = req_rx.recv() => match req {
                                        Some(req) => {
                                            if writer.request(req).await.is_err() {
                                                break;
                                            }
                                        }
                                        None => return,
                                    },
                                }
                            }
                            let _ = tx.send(BridgeMsg::Disconnected);
                            was_connected = false;
                        }
                        Err(_) => {
                            if was_connected {
                                let _ = tx.send(BridgeMsg::Disconnected);
                                was_connected = false;
                            }
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(900)).await;
                }
            });
        })
        .expect("spawn ipc bridge thread");
    req_tx
}

struct PendingNewClient {
    hostname: Option<String>,
    ips: Vec<IpAddr>,
    position: Position,
}

struct TransferCard {
    direction: String,
    peer: String,
    name: String,
    items: u64,
    bytes: u64,
    total: u64,
    percent: u8,
    state: String,
    hide_at: Option<Instant>,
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

fn info_row(label: &str, value: impl Into<String>) -> Div {
    div()
        .flex()
        .items_start()
        .gap_2()
        .text_sm()
        .child(
            div()
                .w(px(66.))
                .flex_none()
                .text_color(rgb(MUTED))
                .child(label.to_string()),
        )
        .child(div().flex_1().min_w(px(0.)).child(value.into()))
}

fn usage_bar(percent: u8, color: u32) -> Div {
    let pct = percent.min(100) as f32;
    div()
        .w_full()
        .h(px(6.))
        .rounded_full()
        .bg(rgb(CARD_INNER))
        .child(
            div()
                .h(px(6.))
                .w(px(180.0 * pct / 100.0))
                .rounded_full()
                .bg(rgb(color)),
        )
}

fn clip_line(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push_str("...");
    }
    out
}

fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn limit_output(text: &str) -> String {
    let mut out = String::new();
    let mut cut = false;
    for (count, line) in text.lines().enumerate() {
        if count >= 16 {
            cut = true;
            break;
        }
        if count > 0 {
            out.push('\n');
        }
        out.push_str(&clip_line(line, 140));
    }
    if cut {
        out.push_str("\n...");
    }
    if out.chars().count() > 1800 {
        out = clip_line(&out, 1800);
    }
    out.trim().to_string()
}

fn run_shell_command(cmd: &str) -> (String, bool) {
    #[cfg(unix)]
    let out = Command::new("timeout")
        .args(["--kill-after=3s", "15s", "sh", "-c", cmd])
        .output()
        .or_else(|_| Command::new("sh").args(["-c", cmd]).output());
    #[cfg(windows)]
    let out = Command::new("cmd").args(["/C", cmd]).output();
    match out {
        Ok(out) => {
            let ok = out.status.success();
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let mut text = String::new();
            if !stdout.trim().is_empty() {
                text.push_str(stdout.trim());
            }
            if !stderr.trim().is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(stderr.trim());
            }
            if text.is_empty() {
                text = if ok {
                    "Done. No output.".to_string()
                } else {
                    format!(
                        "Command failed with exit code {}.",
                        out.status.code().unwrap_or(-1)
                    )
                };
            } else if !ok {
                let code = out.status.code().unwrap_or(-1);
                if code == 124 {
                    text.push_str("\n[Stopped after 15 seconds]");
                } else {
                    text.push_str(&format!("\n[exit code {code}]"));
                }
            }
            (limit_output(&text), ok)
        }
        Err(e) => (format!("Could not start the command: {e}"), false),
    }
}

struct SettingsApp {
    req_tx: tokio_mpsc::UnboundedSender<FrontendRequest>,
    connected: bool,
    fingerprint: String,
    port: u16,
    authorized: Vec<(String, String)>,
    clients: Vec<(ClientHandle, ClientConfig, ClientState)>,
    pending: Vec<String>,
    new_pos: Position,
    new_client_pending: Option<PendingNewClient>,
    client_input: Entity<TextInput>,
    auth_input: Entity<TextInput>,
    status: String,
    capture_enabled: bool,
    emulation_enabled: bool,
    game_mode: bool,
    handoff: HandoffInfo,
    advanced: bool,
    pcs: Vec<PcRow>,
    transfer: Option<TransferCard>,
    pc_busy: bool,
    pc_tx: std::sync::mpsc::Sender<PcMsg>,
    pc_rx: std::sync::mpsc::Receiver<PcMsg>,
    center_report: Option<CenterReport>,
    center_next_refresh: Instant,
    command_input: Entity<TextInput>,
    command_title: String,
    command_output: String,
    command_ok: Option<bool>,
    command_busy: bool,
    focus_handle: FocusHandle,
    _tray: Option<TrayIcon>,
}

impl Focusable for SettingsApp {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SettingsApp {
    fn new(
        cx: &mut Context<Self>,
        req_tx: tokio_mpsc::UnboundedSender<FrontendRequest>,
        msg_rx: tokio_mpsc::UnboundedReceiver<BridgeMsg>,
        advanced: bool,
    ) -> Self {
        let client_input =
            cx.new(|cx| TextInput::new(cx, "Windows hostname or IP (for example 10.0.0.42)"));
        let auth_input = cx.new(|cx| TextInput::new(cx, "Paste peer fingerprint (aa:bb:cc:...)"));
        let command_input = cx.new(|cx| TextInput::new(cx, "Command..."));

        let tray = build_tray();
        let (pc_tx, pc_rx) = std::sync::mpsc::channel::<PcMsg>();

        cx.spawn(async move |this, cx| {
            let mut msg_rx = msg_rx;
            while let Some(msg) = msg_rx.recv().await {
                if this.update(cx, |app, cx| app.on_msg(msg, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let _ = this.update(cx, |app, cx| app.poll_pc(cx));
                let _ = this.update(cx, |app, cx| app.poll_center(cx));
                while let Ok(ev) = MenuEvent::receiver().try_recv() {
                    let id = ev.id.0.clone();
                    if id == "quit" {
                        let _ = this.update(cx, |_, cx| cx.quit());
                        return;
                    }
                    let _ = this.update(cx, |app, cx| app.on_tray_menu(&id, cx));
                }
            }
        })
        .detach();

        Self {
            req_tx,
            connected: false,
            fingerprint: String::new(),
            port: 4242,
            authorized: Vec::new(),
            clients: Vec::new(),
            pending: Vec::new(),
            new_pos: Position::Right,
            new_client_pending: None,
            client_input,
            auth_input,
            status: "Waiting for the Lan Mouse daemon...".into(),
            capture_enabled: false,
            emulation_enabled: false,
            game_mode: false,
            handoff: load_handoff_info(),
            advanced,
            pcs: Vec::new(),
            transfer: None,
            pc_busy: false,
            pc_tx,
            pc_rx,
            center_report: Some(lan_mouse_center::collect()),
            center_next_refresh: Instant::now() + Duration::from_secs(3),
            command_input,
            command_title: String::new(),
            command_output: String::new(),
            command_ok: None,
            command_busy: false,
            focus_handle: cx.focus_handle(),
            _tray: tray,
        }
    }

    fn poll_pc(&mut self, cx: &mut Context<Self>) {
        if self
            .transfer
            .as_ref()
            .and_then(|t| t.hide_at)
            .is_some_and(|t| Instant::now() >= t)
        {
            self.transfer = None;
            cx.notify();
        }
        while let Ok(msg) = self.pc_rx.try_recv() {
            match msg {
                PcMsg::Discovered(pcs) => {
                    self.pcs = pcs;
                    self.pc_busy = false;
                    self.status = if self.pcs.is_empty() {
                        "No other PC found on this network.".into()
                    } else {
                        format!("Found {} PC(s).", self.pcs.len())
                    };
                }
                PcMsg::InstallDone(msg, ok) => {
                    self.pc_busy = false;
                    self.handoff = load_handoff_info();
                    self.status = if ok {
                        msg
                    } else {
                        format!("Setup failed: {msg}")
                    };
                    self.start_discover(cx);
                }
                PcMsg::CommandDone(title, output, ok) => {
                    self.command_busy = false;
                    self.command_title = title;
                    self.command_output = output;
                    self.command_ok = Some(ok);
                    self.status = if ok {
                        "Command finished.".into()
                    } else {
                        "Command failed. Read the output.".into()
                    };
                }
            }
            cx.notify();
        }
    }

    fn poll_center(&mut self, cx: &mut Context<Self>) {
        if Instant::now() >= self.center_next_refresh {
            self.center_report = Some(lan_mouse_center::collect());
            self.center_next_refresh = Instant::now() + Duration::from_secs(3);
            cx.notify();
        }
    }

    fn run_command(&mut self, cmd: String, cx: &mut Context<Self>) {
        let cmd = cmd.trim().to_string();
        if cmd.is_empty() {
            self.status = "Type a command first.".into();
            cx.notify();
            return;
        }
        if self.command_busy {
            return;
        }
        self.command_busy = true;
        let title = clip_line(&cmd, 80);
        self.status = format!("Running: {title}");
        let tx = self.pc_tx.clone();
        cx.notify();
        std::thread::spawn(move || {
            let (output, ok) = run_shell_command(&cmd);
            let _ = tx.send(PcMsg::CommandDone(title, output, ok));
        });
    }

    fn start_discover(&mut self, cx: &mut Context<Self>) {
        if self.pc_busy {
            return;
        }
        self.pc_busy = true;
        self.status = "Looking for PCs on this network...".into();
        let tx = self.pc_tx.clone();
        cx.notify();
        std::thread::spawn(move || {
            let out = Command::new(lan_mouse_exe())
                .args(["discover", "--json", "--timeout-ms", "1200"])
                .output();
            let pcs = out
                .ok()
                .map(|o| parse_pcs(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or_default();
            let _ = tx.send(PcMsg::Discovered(pcs));
        });
    }

    fn start_install(&mut self, target: String, cx: &mut Context<Self>) {
        if self.pc_busy {
            return;
        }
        self.pc_busy = true;
        self.status = format!("Setting up {target}...");
        let tx = self.pc_tx.clone();
        let edge = if self.handoff.edge == "-" {
            "left".to_string()
        } else {
            self.handoff.edge.clone()
        };
        cx.notify();
        std::thread::spawn(move || {
            let out = Command::new(lan_mouse_exe())
                .args(["install-on", &target, "--edge", &edge, "--json"])
                .output();
            match out {
                Ok(o) => {
                    let ok = o.status.success();
                    let text = String::from_utf8_lossy(&o.stdout).into_owned();
                    let msg = pc_json_message(&text, ok);
                    let _ = tx.send(PcMsg::InstallDone(msg, ok));
                }
                Err(e) => {
                    let _ = tx.send(PcMsg::InstallDone(format!("{e}"), false));
                }
            }
        });
    }

    fn start_update(&mut self, target: String, cx: &mut Context<Self>) {
        if self.pc_busy {
            return;
        }
        self.pc_busy = true;
        self.status = format!("Updating {target}...");
        let tx = self.pc_tx.clone();
        cx.notify();
        std::thread::spawn(move || {
            let out = Command::new(lan_mouse_exe())
                .args(["update-on", &target, "--json"])
                .output();
            match out {
                Ok(o) => {
                    let ok = o.status.success();
                    let text = String::from_utf8_lossy(&o.stdout).into_owned();
                    let msg = pc_json_message(&text, ok);
                    let _ = tx.send(PcMsg::InstallDone(msg, ok));
                }
                Err(e) => {
                    let _ = tx.send(PcMsg::InstallDone(format!("{e}"), false));
                }
            }
        });
    }

    fn on_tray_menu(&mut self, id: &str, cx: &mut Context<Self>) {
        match id {
            "open" => {
                cx.activate(true);
                self.status = "Settings window opened".into();
            }
            "save" => {
                let _ = self.req_tx.send(FrontendRequest::SaveConfiguration);
                self.status = "Configuration saved".into();
            }
            "game" => {
                let _ = self.req_tx.send(FrontendRequest::ToggleGameMode);
                self.status = "Toggling game mode...".into();
            }
            _ => {}
        }
        cx.notify();
    }

    fn on_msg(&mut self, msg: BridgeMsg, cx: &mut Context<Self>) {
        match msg {
            BridgeMsg::Connected => {
                self.connected = true;
                self.status = "Connected to daemon".into();
            }
            BridgeMsg::Disconnected => {
                if self.connected {
                    self.status = "Daemon not reachable; retrying...".into();
                }
                self.connected = false;
            }
            BridgeMsg::Event(ev) => self.on_event(*ev),
        }
        cx.notify();
    }

    fn on_event(&mut self, ev: FrontendEvent) {
        match ev {
            FrontendEvent::Created(handle, cfg, state) => {
                self.clients.push((handle, cfg, state));
                if let Some(p) = self.new_client_pending.take() {
                    if let Some(h) = p.hostname {
                        let _ = self
                            .req_tx
                            .send(FrontendRequest::UpdateHostname(handle, Some(h)));
                    }
                    if !p.ips.is_empty() {
                        let _ = self
                            .req_tx
                            .send(FrontendRequest::UpdateFixIps(handle, p.ips));
                    }
                    let _ = self
                        .req_tx
                        .send(FrontendRequest::UpdatePosition(handle, p.position));
                    let _ = self.req_tx.send(FrontendRequest::Activate(handle, true));
                    let _ = self.req_tx.send(FrontendRequest::SaveConfiguration);
                    self.status = "Client added and activated".into();
                } else {
                    self.status = format!("Client {handle} created");
                }
            }
            FrontendEvent::State(handle, cfg, state) => {
                if let Some(slot) = self.clients.iter_mut().find(|(h, _, _)| *h == handle) {
                    slot.1 = cfg;
                    slot.2 = state;
                } else {
                    self.clients.push((handle, cfg, state));
                }
            }
            FrontendEvent::NoSuchClient(handle) => {
                self.status = format!("No such client: {handle}");
            }
            FrontendEvent::Deleted(handle) => {
                self.clients.retain(|(h, _, _)| *h != handle);
                self.status = format!("Client {handle} removed");
            }
            FrontendEvent::PortChanged(port, err) => {
                self.port = port;
                if let Some(e) = err {
                    self.status = format!("Port error: {e}");
                }
            }
            FrontendEvent::Enumerate(list) => {
                self.clients = list;
            }
            FrontendEvent::Error(e) => {
                self.status = e;
            }
            FrontendEvent::CaptureStatus(s) => {
                self.capture_enabled = s == Status::Enabled;
            }
            FrontendEvent::EmulationStatus(s) => {
                self.emulation_enabled = s == Status::Enabled;
            }
            FrontendEvent::AuthorizedUpdated(map) => {
                let mut v: Vec<(String, String)> = map.into_iter().collect();
                v.sort_by(|a, b| a.1.cmp(&b.1));
                self.authorized = v;
                let authorized = &self.authorized;
                self.pending
                    .retain(|fp| !authorized.iter().any(|(k, _)| k.eq_ignore_ascii_case(fp)));
            }
            FrontendEvent::PublicKeyFingerprint(fp) => {
                self.fingerprint = fp;
            }
            FrontendEvent::ConnectionAttempt { fingerprint } => {
                self.status = "New device asks for permission".into();
                let known = self
                    .authorized
                    .iter()
                    .any(|(k, _)| k.eq_ignore_ascii_case(&fingerprint))
                    || self
                        .pending
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(&fingerprint));
                if !known {
                    self.pending.push(fingerprint);
                }
            }
            FrontendEvent::DeviceConnected { addr, fingerprint } => {
                self.status = format!("Device connected: {addr} ({})", short_fp(&fingerprint));
            }
            FrontendEvent::DeviceEntered {
                fingerprint,
                addr,
                pos,
            } => {
                self.status = format!(
                    "Input from {addr} ({}) entered at {pos}",
                    short_fp(&fingerprint)
                );
            }
            FrontendEvent::IncomingDisconnected(addr) => {
                self.status = format!("Incoming device {addr} disconnected");
            }
            FrontendEvent::Stream(StreamEvent::Transfer {
                direction,
                peer,
                name,
                items,
                bytes,
                total,
                percent,
                state,
            }) => {
                let active = state == "started" || state == "progress";
                self.transfer = Some(TransferCard {
                    direction,
                    peer,
                    name,
                    items,
                    bytes,
                    total,
                    percent,
                    state,
                    hide_at: (!active).then(|| Instant::now() + Duration::from_secs(4)),
                });
            }
            FrontendEvent::Stream(_)
            | FrontendEvent::SendResult { .. }
            | FrontendEvent::DoorReply { .. } => {}
            FrontendEvent::SwitchResult { message, .. } => {
                self.status = message;
            }
            FrontendEvent::GameMode(on) => {
                self.game_mode = on;
                self.status = if on {
                    "Game mode on: mouse and keyboard stay on this PC".into()
                } else {
                    "Game mode off: edge switching is back".into()
                };
            }
        }
    }

    fn on_add_client(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let raw = self.client_input.read(cx).content().trim().to_string();
        if raw.is_empty() {
            self.status = "Enter a hostname or IP address first".into();
            cx.notify();
            return;
        }
        let pending = match IpAddr::from_str(&raw) {
            Ok(ip) => PendingNewClient {
                hostname: None,
                ips: vec![ip],
                position: self.new_pos,
            },
            Err(_) => PendingNewClient {
                hostname: Some(raw.clone()),
                ips: Vec::new(),
                position: self.new_pos,
            },
        };
        self.new_client_pending = Some(pending);
        let _ = self.req_tx.send(FrontendRequest::Create);
        self.status = format!("Adding client {raw}...");
        cx.notify();
    }

    fn on_authorize_manual(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let fp = self
            .auth_input
            .read(cx)
            .content()
            .trim()
            .to_ascii_lowercase();
        if fp.is_empty() {
            self.status = "Paste a fingerprint first".into();
            cx.notify();
            return;
        }
        let desc = format!("Device {}", short_fp(&fp));
        let _ = self.req_tx.send(FrontendRequest::AuthorizeKey(desc, fp));
        self.status = "Fingerprint authorized".into();
        cx.notify();
    }
}

fn short_fp(fp: &str) -> String {
    let bytes: Vec<&str> = fp.split(':').collect();
    if bytes.len() >= 6 {
        format!("{}:{}:{}...", bytes[0], bytes[1], bytes[2])
    } else {
        fp.to_string()
    }
}

fn next_position(p: Position) -> Position {
    match p {
        Position::Left => Position::Right,
        Position::Right => Position::Top,
        Position::Top => Position::Bottom,
        Position::Bottom => Position::Left,
    }
}

fn build_tray() -> Option<TrayIcon> {
    let open = MenuItem::with_id("open", "Open Settings", true, None);
    let game = MenuItem::with_id("game", "Toggle Game Mode", true, None);
    let save = MenuItem::with_id("save", "Save Config", true, None);
    let separator = PredefinedMenuItem::separator();
    let quit = MenuItem::with_id("quit", "Quit", true, None);
    let menu = Menu::with_items(&[&open, &game, &save, &separator, &quit]).ok()?;
    let icon = Icon::from_rgba(tray_rgba(32), 32, 32).ok()?;
    TrayIconBuilder::new()
        .with_tooltip("Lan Mouse")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .build()
        .ok()
}

fn tray_rgba(size: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let c = (size as f32 - 1.0) / 2.0;
    let outer = size as f32 * 0.46;
    let inner = size as f32 * 0.28;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let r = (dx * dx + dy * dy).sqrt();
            let (red, green, blue, alpha) = if r <= outer {
                if (dx.abs() < size as f32 * 0.035 || dy.abs() < size as f32 * 0.035) && r <= inner
                {
                    (0xf0, 0xf4, 0xff, 0xff)
                } else {
                    (0x3b, 0x82, 0xf6, 0xff)
                }
            } else {
                (0, 0, 0, 0)
            };
            rgba.extend_from_slice(&[red, green, blue, alpha]);
        }
    }
    rgba
}

impl Render for SettingsApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        macro_rules! button {
            ($id:expr, $label:expr) => {
                div()
                    .id($id)
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(0x2c3340))
                    .bg(rgb(0x202531))
                    .hover(|s| s.bg(rgb(0x2b3344)))
                    .cursor_pointer()
                    .text_sm()
                    .child($label)
            };
        }

        let connection_pill = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(if self.connected {
                rgb(0x12301f)
            } else {
                rgb(0x3a1d1d)
            })
            .child(
                div()
                    .w(px(8.))
                    .h(px(8.))
                    .rounded_full()
                    .bg(if self.connected {
                        rgb(0x3ddc84)
                    } else {
                        rgb(0xf87171)
                    }),
            )
            .child(if self.connected {
                "Lan Mouse is on"
            } else {
                "Lan Mouse is off"
            });

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Lan Mouse"),
                    )
                    .child(div().text_sm().text_color(rgb(MUTED)).child(
                        "Share your mouse, keyboard, files and more. Manage this PC from one window.",
                    )),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(connection_pill)
                    .child(
                        button!(
                            "ensure-handoff-top",
                            if self.connected {
                                "Fix connection"
                            } else {
                                "Start Lan Mouse"
                            }
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let ok = run_handoff_ensure();
                            this.handoff = load_handoff_info();
                            this.status = if ok {
                                "Services checked. Reconnecting...".into()
                            } else {
                                "Could not start services. Try again in a moment.".into()
                            };
                            cx.notify();
                        })),
                    )
                    .child(
                        button!(
                            "toggle-advanced",
                            if self.advanced {
                                "Simple view"
                            } else {
                                "Advanced"
                            }
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.advanced = !this.advanced;
                            cx.notify();
                        })),
                    ),
            );

        let has_client = !self.clients.is_empty();
        let online = self.clients.iter().any(|(_, _, st)| st.active && st.alive);
        let online_peers = self
            .clients
            .iter()
            .filter(|(_, _, st)| st.active && st.alive)
            .count();
        let paired_names: Vec<String> = self
            .clients
            .iter()
            .map(|(_, cfg, _)| {
                cfg.hostname.clone().unwrap_or_else(|| {
                    cfg.fix_ips
                        .first()
                        .map(|ip| ip.to_string())
                        .unwrap_or_else(|| "PC".into())
                })
            })
            .collect();
        let peer_name = self
            .clients
            .iter()
            .find_map(|(_, cfg, _)| cfg.hostname.clone())
            .unwrap_or_else(|| {
                if self.handoff.peer == "-" {
                    "Not paired yet".to_string()
                } else {
                    self.handoff.peer.clone()
                }
            });
        let (state_title, state_color, state_detail) = if !self.connected {
            (
                "Lan Mouse is off",
                MUTED,
                "Click Start Lan Mouse to start mouse and keyboard sharing. On Linux, it also starts at login."
                    .to_string(),
            )
        } else if online {
            let detail = if self.clients.len() > 1 {
                format!(
                    "{online_peers} of {} paired PCs are online. Move your mouse to a screen edge to use one of them.",
                    self.clients.len()
                )
            } else {
                format!(
                    "Move your mouse to the {} edge of this screen to use {peer_name}.",
                    self.handoff.edge
                )
            };
            ("Connected", OK_GREEN, detail)
        } else if has_client {
            (
                "Waiting for the other PC",
                READY_BLUE,
                format!(
                    "{peer_name} is paired but not connected. Check that {peer_name} is on and that Lan Mouse runs there."
                ),
            )
        } else {
            (
                "Not paired yet",
                MUTED,
                "Open Advanced to pair the other PC.".to_string(),
            )
        };
        let edge = if self.handoff.edge == "-" {
            "facing"
        } else {
            self.handoff.edge.as_str()
        };
        let edge_label = edge;
        let mut pc_rows = div().flex().flex_col().gap_2();
        for (i, pc) in self.pcs.iter().enumerate() {
            let name = if pc.name.is_empty() {
                pc.ip.clone()
            } else {
                format!("{} ({})", pc.name, pc.ip)
            };
            let state = if !pc.installed {
                "Not installed".to_string()
            } else if pc.mouse_active {
                // Handoff is opt-in, so mouse sharing means the PC is ready.
                format!(
                    "Ready{}",
                    if pc.version.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", pc.version)
                    }
                )
            } else if pc.handoff_active {
                "Needs repair".to_string()
            } else {
                "Stopped".to_string()
            };
            let target = if pc.name.is_empty() {
                pc.ip.clone()
            } else {
                pc.name.clone()
            };
            let label = if !pc.installed {
                "Install"
            } else if pc.mouse_active {
                "Update"
            } else {
                "Repair"
            };
            let is_update = label == "Update";
            let name_row = format!("{}  -  {}  -  {}", name, pc.os, state);
            pc_rows = pc_rows.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(CARD_INNER))
                    .border_1()
                    .border_color(rgb(0x1f2530))
                    .child(div().flex_1().text_sm().child(name_row))
                    .child(
                        button!(format!("pc-install-{i}"), label).on_click(cx.listener(
                            move |this, _, _, cx| {
                                if is_update {
                                    this.start_update(target.clone(), cx);
                                } else {
                                    this.start_install(target.clone(), cx);
                                }
                            },
                        )),
                    ),
            );
        }
        if self.pcs.is_empty() {
            pc_rows = pc_rows.child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("No PCs listed yet. Select Scan network."),
            );
        }
        let pcs_section = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("PCs on your network"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(MUTED))
                                    .child(format!(
                                        "Select Scan network. Then select Install on a PC. The new PC connects on the {edge_label} edge. Lan Mouse works with up to 3 PCs."
                                    )),
                            ),
                    )
                    .child(button!("scan-pcs", if self.pc_busy { "Working..." } else { "Scan network" }).on_click(
                        cx.listener(|this, _, _, cx| this.start_discover(cx)),
                    )),
            )
            .child(pc_rows);
        let overview_section = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(10.)).h(px(10.)).rounded_full().bg(rgb(state_color)))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(state_title),
                    ),
            )
            .child(div().text_sm().text_color(rgb(MUTED)).child(state_detail))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(CARD_INNER))
                    .child(
                        div().text_sm().text_color(rgb(MUTED)).child(if self.clients.len() > 1 {
                            format!("Paired PCs: {}", paired_names.join(", "))
                        } else {
                            format!("Other PC: {peer_name}")
                        }),
                    )
                    .child(
                        div().text_sm().child(if self.clients.len() > 1 {
                            "Hold F1 and drag a window to the edge toward the PC you want, then Send back returns it. Without F1, the window stays here.".to_string()
                        } else {
                            format!(
                                "Hold F1 and drag a window to the {edge} edge to send it to the other PC. Without F1, the window stays here."
                            )
                        }),
                    )
                    .child(
                        div().text_sm().text_color(rgb(MUTED)).child(format!(
                            "{} The drop tab opens while you hold the mouse button near the edge. Copy files on one PC and paste them on another PC. Files you receive go to {}.",
                            if self.clients.len() > 1 {
                                "Drag files to the edge toward the PC you want.".to_string()
                            } else {
                                format!("Drag files to the {edge} edge to send them.")
                            },
                            self.handoff.download_dir
                        )),
                    ),
            );

        let mut left_tiles = div().flex().flex_col().gap_2();
        let mut right_tiles = div().flex().flex_col().gap_2();
        let mut top_tiles = div().flex().flex_row().gap_2();
        let mut bottom_tiles = div().flex().flex_row().gap_2();
        let mut top_count = 0usize;
        let mut bottom_count = 0usize;
        for (_, cfg, st) in self.clients.iter() {
            let ip = cfg
                .fix_ips
                .first()
                .map(|ip| ip.to_string())
                .unwrap_or_else(|| "no IP".into());
            let name = cfg.hostname.clone().unwrap_or_else(|| ip.clone());
            let (state, dot_color) = if st.active && st.alive {
                ("Online", OK_GREEN)
            } else if st.alive {
                ("Paused", READY_BLUE)
            } else {
                ("Offline", MUTED)
            };
            let tile = div()
                .w(px(210.))
                .p_3()
                .rounded_md()
                .bg(rgb(CARD_INNER))
                .border_1()
                .border_color(rgb(if st.active && st.alive {
                    0x2c4a7a
                } else {
                    0x1f2530
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(rgb(dot_color)))
                        .child(
                            div()
                                .flex_1()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(name),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(MUTED))
                        .child(format!("{state}  -  {ip}")),
                );
            match cfg.pos {
                Position::Left => left_tiles = left_tiles.child(tile),
                Position::Right => right_tiles = right_tiles.child(tile),
                Position::Top => {
                    top_count += 1;
                    top_tiles = top_tiles.child(tile);
                }
                Position::Bottom => {
                    bottom_count += 1;
                    bottom_tiles = bottom_tiles.child(tile);
                }
            }
        }
        let local_tile = div()
            .w(px(210.))
            .p_3()
            .rounded_md()
            .bg(rgb(0x142033))
            .border_1()
            .border_color(rgb(0x2c4a7a))
            .child(div().text_sm().text_color(rgb(READY_BLUE)).child("THIS PC"))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("This PC"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(match self.clients.len() {
                        0 => "No paired PCs yet".to_string(),
                        1 if online_peers == 1 => "1 PC online".to_string(),
                        1 => "1 PC paired, offline".to_string(),
                        n => format!("{online_peers} of {n} PCs online"),
                    }),
            );
        let map_row = div()
            .flex()
            .items_center()
            .justify_center()
            .gap_3()
            .child(left_tiles)
            .child(local_tile)
            .child(right_tiles);
        let mut map = div().flex().flex_col().items_center().gap_3();
        if top_count > 0 {
            map = map.child(top_tiles);
        }
        map = map.child(map_row);
        if bottom_count > 0 {
            map = map.child(bottom_tiles);
        }
        let desk_map_section = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Desk map"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(if self.clients.is_empty() {
                        "No PCs paired yet. Use Scan network below and select Install, or pair in Advanced."
                    } else {
                        "Each paired PC is shown on its edge. Lan Mouse works with up to 3 PCs. Remove a PC in Advanced."
                    }),
            )
            .child(map);

        let report = self.center_report.clone().unwrap_or_default();
        let memory_used = report
            .memory
            .total_bytes
            .saturating_sub(report.memory.available_bytes);
        let memory_pct = if report.memory.total_bytes > 0 {
            ((memory_used as f64 / report.memory.total_bytes as f64) * 100.0).round() as u8
        } else {
            0
        };
        let mut device_col = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Device manager"),
            )
            .child(info_row(
                "System",
                if report.kernel.is_empty() {
                    report.os.clone()
                } else {
                    format!("{} - kernel {}", report.os, report.kernel)
                },
            ))
            .child(info_row("Uptime", format_duration(report.uptime_secs)))
            .child(info_row(
                "CPU",
                if report.cpu.model.is_empty() {
                    "Unknown processor".to_string()
                } else {
                    format!(
                        "{} ({} cores, load {:.2})",
                        report.cpu.model, report.cpu.cores, report.cpu.load1
                    )
                },
            ));
        if let Some(temp) = report.cpu.temperature_c {
            device_col = device_col.child(info_row("CPU temp", format!("{temp:.0} C")));
        }
        if report.memory.total_bytes > 0 {
            device_col = device_col
                .child(info_row(
                    "Memory",
                    format!(
                        "{} / {} ({}%)",
                        center_bytes(memory_used),
                        center_bytes(report.memory.total_bytes),
                        memory_pct
                    ),
                ))
                .child(usage_bar(
                    memory_pct,
                    if memory_pct >= 90 {
                        0xf87171
                    } else {
                        READY_BLUE
                    },
                ));
        }
        device_col = device_col.child(info_row(
            "GPU",
            if report.gpus.is_empty() {
                "None found".to_string()
            } else {
                report.gpus.join(" / ")
            },
        ));
        if report.disks.is_empty() {
            device_col = device_col.child(info_row("Disks", "No mounted disks"));
        } else {
            for disk in report.disks.iter().take(3) {
                device_col = device_col
                    .child(div().flex().flex_col().gap_1().child(info_row(
                        "Disk",
                        format!(
                            "{} ({}): {} / {} ({}%)",
                            disk.mount,
                            disk.filesystem,
                            center_bytes(disk.used_bytes),
                            center_bytes(disk.total_bytes),
                            disk.percent
                        ),
                    )))
                    .child(usage_bar(
                        disk.percent,
                        if disk.percent >= 90 {
                            0xf87171
                        } else {
                            OK_GREEN
                        },
                    ));
            }
        }
        let usb_names: Vec<String> = report
            .devices
            .iter()
            .take(5)
            .map(|d| d.name.clone())
            .collect();
        let usb_line = if usb_names.is_empty() {
            "No USB devices found".to_string()
        } else {
            format!(
                "{}: {}{}",
                report.devices.len(),
                usb_names.join(", "),
                if report.devices.len() > 5 {
                    ", ..."
                } else {
                    ""
                }
            )
        };
        device_col = device_col.child(info_row("USB", usb_line));
        if !report.temperatures.is_empty() {
            let temps = report
                .temperatures
                .iter()
                .take(3)
                .map(|t| format!("{} {:.0} C", t.name, t.temp_c))
                .collect::<Vec<_>>()
                .join(", ");
            device_col = device_col.child(info_row("Sensors", temps));
        }

        let net = &report.network;
        let mut net_col = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Network manager"),
            )
            .child(info_row(
                "This PC",
                format!(
                    "{} ({})",
                    net.primary_ip.as_deref().unwrap_or("No IP"),
                    net.primary_iface.as_deref().unwrap_or("network")
                ),
            ))
            .child(info_row(
                "Gateway",
                net.gateway.clone().unwrap_or_else(|| "None".to_string()),
            ));
        if let Some(ssid) = &net.wifi_ssid {
            let suffix = net
                .wifi_signal
                .map(|s| format!(" (signal {s}%)"))
                .unwrap_or_default();
            net_col = net_col.child(info_row("Wi-Fi", format!("{ssid}{suffix}")));
        }
        if !net.dns.is_empty() {
            net_col = net_col.child(info_row("DNS", net.dns.join(", ")));
        }
        net_col = net_col.child(info_row(
            "Lan Mouse",
            format!(
                "{} of {} paired PCs online",
                online_peers,
                self.clients.len()
            ),
        ));
        for iface in net.interfaces.iter().take(4) {
            let addr = iface
                .ipv4
                .first()
                .cloned()
                .or_else(|| iface.ipv6.first().cloned())
                .unwrap_or_else(|| "no IP".to_string());
            let mut detail = addr;
            if let Some(mac) = &iface.mac {
                detail.push_str(&format!(" - {mac}"));
            }
            net_col = net_col.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .child(format!("{} ({}) - {}", iface.name, iface.kind, iface.state)),
                    )
                    .child(div().text_sm().text_color(rgb(MUTED)).child(detail)),
            );
        }
        let copy_ip = net.primary_ip.clone().unwrap_or_default();
        let ping_cmd = net
            .gateway
            .as_ref()
            .map(|gw| format!("ping -c 3 -W 2 {gw}"));
        net_col = net_col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(button!("copy-ip", "Copy IP").on_click(cx.listener(
                    move |this, _, _, cx| {
                        if !copy_ip.is_empty() {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_ip.clone()));
                            this.status = "IP address copied".into();
                            cx.notify();
                        }
                    },
                )))
                .child(
                    button!(
                        "scan-from-center",
                        if self.pc_busy {
                            "Working..."
                        } else {
                            "Scan PCs"
                        }
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.start_discover(cx))),
                ),
        );
        if let Some(cmd) = ping_cmd {
            net_col = net_col
                .child(button!("ping-gateway", "Ping gateway").on_click(
                    cx.listener(move |this, _, _, cx| this.run_command(cmd.clone(), cx)),
                ));
        }

        let status_cmd = format!("{} status", shell_quote(&lan_mouse_exe().to_string_lossy()));
        let network_cmd = "ip -brief addr; echo; ip route".to_string();
        let disk_cmd = "df -hT /".to_string();
        let services_cmd =
            "systemctl --user --no-pager --lines=8 status lan-mouse.service lan-mouse-handoff.service"
                .to_string();
        let mut cmd_col = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Command center"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("Commands run on this PC only. Output stops after 15 seconds."),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button!("cmd-status", "Status").on_click(cx.listener({
                        let cmd = status_cmd.clone();
                        move |this, _, _, cx| this.run_command(cmd.clone(), cx)
                    })))
                    .child(button!("cmd-network", "Network").on_click(cx.listener({
                        let cmd = network_cmd.clone();
                        move |this, _, _, cx| this.run_command(cmd.clone(), cx)
                    }))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(button!("cmd-disk", "Disk").on_click(cx.listener({
                        let cmd = disk_cmd.clone();
                        move |this, _, _, cx| this.run_command(cmd.clone(), cx)
                    })))
                    .child(button!("cmd-services", "Services").on_click(cx.listener({
                        let cmd = services_cmd.clone();
                        move |this, _, _, cx| this.run_command(cmd.clone(), cx)
                    }))),
            );
        let output_title = if self.command_title.is_empty() {
            "No command run yet.".to_string()
        } else {
            format!("$ {}", self.command_title)
        };
        let output_color = match self.command_ok {
            Some(true) => OK_GREEN,
            Some(false) => 0xf87171,
            None => MUTED,
        };
        let mut output_box = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .rounded_md()
            .bg(rgb(CARD_INNER))
            .border_1()
            .border_color(rgb(0x1f2530))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(output_color))
                    .child(output_title),
            );
        if self.command_output.is_empty() {
            output_box = output_box.child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("Output shows here."),
            );
        } else {
            for line in self.command_output.lines().take(16) {
                output_box = output_box.child(div().text_sm().child(line.to_string()));
            }
        }
        if !self.command_output.is_empty() {
            let copy_out = self.command_output.clone();
            output_box = output_box.child(div().flex().child(
                button!("copy-output", "Copy output").on_click(cx.listener(
                    move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_out.clone()));
                        this.status = "Command output copied".into();
                        cx.notify();
                    },
                )),
            ));
        }
        cmd_col = cmd_col
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(self.command_input.clone()),
                    )
                    .child(
                        button!(
                            "run-command",
                            if self.command_busy {
                                "Running..."
                            } else {
                                "Run"
                            }
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let cmd = this.command_input.read(cx).content().trim().to_string();
                            this.run_command(cmd, cx);
                        })),
                    ),
            )
            .child(output_box);

        let center_section = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Control center"),
                    )
                    .child(
                        button!("open-command-center", "Open Command Center").on_click(
                            cx.listener(|this, _, _, cx| {
                                match Command::new(command_center_exe()).spawn() {
                                    Ok(_) => this.status = "Command Center opened".into(),
                                    Err(e) => {
                                        this.status =
                                            format!("Could not open Command Center: {e}")
                                    }
                                }
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("This PC: device manager, network manager and command runner. Open the Command Center to run all PCs on your network together. Local info only; no new service or port."),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(device_col)
                    .child(net_col)
                    .child(cmd_col),
            );

        let device_section =
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_4()
                .rounded_lg()
                .bg(rgb(CARD))
                .border_1()
                .border_color(rgb(BORDER))
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("This device"),
                )
                .child(div().text_sm().text_color(rgb(MUTED)).child(
                    "Share this fingerprint with the other machine so it can authorize you.",
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .text_sm()
                                .child(if self.fingerprint.is_empty() {
                                    "(waiting for daemon)".to_string()
                                } else {
                                    self.fingerprint.clone()
                                }),
                        )
                        .child(button!("copy-fp", "Copy").on_click(cx.listener(
                            |this, _, _, cx| {
                                if !this.fingerprint.is_empty() {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        this.fingerprint.clone(),
                                    ));
                                    this.status = "Fingerprint copied".into();
                                    cx.notify();
                                }
                            },
                        ))),
                )
                .child(div().text_sm().text_color(rgb(MUTED)).child(format!(
                    "Port {}  -  Capture {}  -  Emulation {}",
                    self.port,
                    if self.capture_enabled {
                        "enabled"
                    } else {
                        "disabled"
                    },
                    if self.emulation_enabled {
                        "enabled"
                    } else {
                        "disabled"
                    }
                )));

        let mut authorized_list = div().flex().flex_col();
        for (i, (fp, desc)) in self.authorized.iter().enumerate() {
            let fp_remove = fp.clone();
            authorized_list = authorized_list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(0x1f2530))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .child(div().text_sm().child(desc.clone()))
                            .child(div().text_sm().text_color(rgb(MUTED)).child(fp.clone())),
                    )
                    .child(
                        button!(format!("rm-auth-{i}"), "Remove").on_click(cx.listener(
                            move |this, _, _, cx| {
                                let _ = this
                                    .req_tx
                                    .send(FrontendRequest::RemoveAuthorizedKey(fp_remove.clone()));
                                this.status = "Authorization removed".into();
                                cx.notify();
                            },
                        )),
                    ),
            );
        }
        if self.authorized.is_empty() {
            authorized_list = authorized_list.child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("No devices authorized yet."),
            );
        }

        let authorized_section = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Authorized devices"),
            )
            .child(authorized_list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(self.auth_input.clone()))
                    .child(
                        button!("authorize-manual", "Authorize")
                            .on_click(cx.listener(Self::on_authorize_manual)),
                    ),
            );

        let pending_section = if self.pending.is_empty() {
            div()
        } else {
            let mut rows = div().flex().flex_col().gap_2();
            for (i, fp) in self.pending.iter().enumerate() {
                let fp_ok = fp.clone();
                rows = rows.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .p_3()
                        .rounded_md()
                        .bg(rgb(CARD_INNER))
                        .border_1()
                        .border_color(rgb(0x4a3b17))
                        .child(div().flex_1().text_sm().child(fp.clone()))
                        .child(button!(format!("auth-pending-{i}"), "Authorize").on_click(
                            cx.listener(move |this, _, _, cx| {
                                let desc = format!("Device {}", short_fp(&fp_ok));
                                let _ = this
                                    .req_tx
                                    .send(FrontendRequest::AuthorizeKey(desc, fp_ok.clone()));
                                this.status = "Device authorized".into();
                                cx.notify();
                            }),
                        )),
                );
            }
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_4()
                .rounded_lg()
                .bg(rgb(0x1d1a12))
                .border_1()
                .border_color(rgb(0x4a3b17))
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Permission requests"),
                )
                .child(rows)
        };

        let mut client_rows = div().flex().flex_col().gap_2();
        for (i, (handle, cfg, state)) in self.clients.iter().enumerate() {
            let handle = *handle;
            let name = cfg
                .hostname
                .clone()
                .unwrap_or_else(|| "Unnamed client".to_string());
            let ips = cfg
                .fix_ips
                .iter()
                .map(|ip| ip.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            let address = state
                .active_addr
                .map(|a| a.to_string())
                .unwrap_or_else(|| "not connected".into());
            let pos = cfg.pos;
            let active = state.active;
            let alive = state.alive;
            let info = format!(
                "Position: {pos}  -  Port: {}  -  IPs: {}  -  Address: {}  -  {}",
                cfg.port,
                if ips.is_empty() { "-" } else { &ips },
                address,
                if alive { "online" } else { "offline" }
            );
            client_rows = client_rows.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(CARD_INNER))
                    .border_1()
                    .border_color(rgb(0x1f2530))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(format!("#{handle}  {name}")),
                                    )
                                    .child(div().text_sm().text_color(rgb(MUTED)).child(info)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        button!(format!("pos-{i}"), format!("Pos: {pos}"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let next = next_position(pos);
                                                let _ = this.req_tx.send(
                                                    FrontendRequest::UpdatePosition(handle, next),
                                                );
                                                let _ = this
                                                    .req_tx
                                                    .send(FrontendRequest::SaveConfiguration);
                                                this.status = format!(
                                                    "Client {handle} position set to {next}"
                                                );
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        button!(
                                            format!("toggle-{i}"),
                                            if active { "Deactivate" } else { "Activate" }
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let _ = this.req_tx.send(
                                                    FrontendRequest::Activate(handle, !active),
                                                );
                                                let _ = this
                                                    .req_tx
                                                    .send(FrontendRequest::SaveConfiguration);
                                                this.status = format!(
                                                    "Client {handle} {}",
                                                    if active {
                                                        "deactivated"
                                                    } else {
                                                        "activated"
                                                    }
                                                );
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(button!(format!("del-{i}"), "Remove").on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            let _ =
                                                this.req_tx.send(FrontendRequest::Delete(handle));
                                            this.status = format!("Removing client {handle}");
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    ),
            );
        }
        if self.clients.is_empty() {
            client_rows = client_rows.child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("No remote screens yet. Add the other machine below."),
            );
        }

        let clients_section = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Screens"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("Position is where the other screen sits relative to this screen. Activate to allow the cursor to cross."),
            )
            .child(client_rows)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(self.client_input.clone()))
                    .child(
                        button!("new-pos", format!("New pos: {}", self.new_pos)).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.new_pos = next_position(this.new_pos);
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        button!("add-client", "Add client")
                            .on_click(cx.listener(Self::on_add_client)),
                    ),
            );

        let allow_text = if self.handoff.allow.is_empty() {
            "(none)".to_string()
        } else {
            self.handoff.allow.join(", ")
        };
        let handoff_section = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Window handoff"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(button!("refresh-handoff", "Refresh").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.handoff = load_handoff_info();
                                    this.status = "Handoff card refreshed".into();
                                    cx.notify();
                                })
                            ))
                            .child(button!("ensure-handoff", "Start services").on_click(
                                cx.listener(|this, _, _, cx| {
                                    let ok = run_handoff_ensure();
                                    this.handoff = load_handoff_info();
                                    this.status = if ok {
                                        "Services started".into()
                                    } else {
                                        "Could not start services. Run lan-mouse start.".into()
                                    };
                                    cx.notify();
                                })
                            )),
                    ),
            )
            .child(
                div()
                    .text_sm()
                    .child(format!(
                        "Other PC: {}  -  Edge: {}",
                        self.handoff.peer, self.handoff.edge
                    )),
            )
            .child(div().text_sm().child(format!("Allowed apps: {allow_text}")))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(format!(
                        "Quality {}  -  Up to {} frames each second  -  Hold F1 and drag a window to the edge to send it",
                        self.handoff.quality, self.handoff.max_fps
                    )),
            );

        let done = ROAD_TASKS
            .iter()
            .filter(|t| t.state == TaskState::Done)
            .count();
        let built = ROAD_TASKS
            .iter()
            .filter(|t| t.state == TaskState::Built)
            .count();
        let next = ROAD_TASKS
            .iter()
            .filter(|t| t.state == TaskState::Next)
            .count();
        let total = ROAD_TASKS.len();
        let bar_w = 760.0 * done as f32 / total as f32;
        let mut cards = div().flex().flex_wrap().gap_3();
        for task in ROAD_TASKS {
            let (state_text, state_color) = match task.state {
                TaskState::Done => ("Done", OK_GREEN),
                TaskState::Built => ("Built - to check", READY_BLUE),
                TaskState::Next => ("Next", MUTED),
            };
            cards = cards.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .w(px(246.))
                    .rounded_md()
                    .bg(rgb(CARD_INNER))
                    .border_1()
                    .border_color(rgb(0x1f2530))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(div().text_sm().text_color(rgb(MUTED)).child(task.area))
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(0x202531))
                                    .text_sm()
                                    .text_color(rgb(state_color))
                                    .child(state_text),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(task.title),
                    )
                    .child(div().text_sm().text_color(rgb(MUTED)).child(task.detail)),
            );
        }
        let road_section = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_lg()
            .bg(rgb(CARD))
            .border_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Road to 1.0"),
                    )
                    .child(div().text_sm().text_color(rgb(MUTED)).child(format!(
                        "{done} done  -  {built} built, to check  -  {next} next"
                    ))),
            )
            .child(
                div()
                    .h(px(8.))
                    .w(px(760.))
                    .rounded_full()
                    .bg(rgb(CARD_INNER))
                    .child(
                        div()
                            .h(px(8.))
                            .w(px(bar_w))
                            .rounded_full()
                            .bg(rgb(OK_GREEN)),
                    ),
            )
            .child(cards);

        let transfer_section = self.transfer.as_ref().map(|t| {
            let sent = t.direction == "sent";
            let active = t.state == "started" || t.state == "progress";
            let title = match t.state.as_str() {
                "done" => {
                    if sent {
                        format!("Sent to {}", t.peer)
                    } else {
                        format!("Received from {}", t.peer)
                    }
                }
                "cancelled" => {
                    if sent {
                        "Send cancelled".to_string()
                    } else {
                        "Receive cancelled".to_string()
                    }
                }
                "failed" => {
                    if sent {
                        "Send failed".to_string()
                    } else {
                        "Receive failed".to_string()
                    }
                }
                _ => {
                    if sent {
                        format!("Sending to {}", t.peer)
                    } else {
                        format!("Receiving from {}", t.peer)
                    }
                }
            };
            let what = if t.items > 1 {
                format!("{} and {} more", t.name, t.items - 1)
            } else {
                t.name.clone()
            };
            let detail = if active || t.state == "done" {
                format!(
                    "{what}  -  {}%  -  {} of {}",
                    t.percent,
                    format_bytes(t.bytes),
                    format_bytes(t.total)
                )
            } else {
                what
            };
            let bar_color = match t.state.as_str() {
                "done" => OK_GREEN,
                "failed" => 0xf87171,
                "cancelled" => MUTED,
                _ => ACCENT,
            };
            let mut head = div().flex().items_center().justify_between().gap_3().child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_sm().text_color(rgb(MUTED)).child(detail)),
            );
            if sent && active {
                head = head.child(button!("cancel-transfer", "Cancel").on_click(cx.listener(
                    |this, _, _, cx| {
                        let _ = this.req_tx.send(FrontendRequest::CancelTransfer);
                        this.status = "Stopping the file send...".into();
                        cx.notify();
                    },
                )));
            }
            div()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .rounded_lg()
                .bg(rgb(CARD))
                .border_1()
                .border_color(rgb(if active { 0x2c4a7a } else { BORDER }))
                .child(head)
                .child(
                    div()
                        .h(px(8.))
                        .w(px(760.))
                        .rounded_full()
                        .bg(rgb(CARD_INNER))
                        .child(
                            div()
                                .h(px(8.))
                                .w(px(760.0 * t.percent as f32 / 100.0))
                                .rounded_full()
                                .bg(rgb(bar_color)),
                        ),
                )
        });

        let status_bar = div()
            .text_sm()
            .text_color(rgb(MUTED))
            .child(self.status.clone());

        let mut root = div()
            .id("root")
            .track_focus(&self.focus_handle(cx))
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .overflow_y_scroll()
            .child(header);
        if let Some(section) = transfer_section {
            root = root.child(section);
        }
        root = root
            .child(overview_section)
            .child(desk_map_section)
            .child(center_section)
            .child(pcs_section)
            .child(pending_section);
        if self.advanced {
            root = root
                .child(device_section)
                .child(handoff_section)
                .child(authorized_section)
                .child(clients_section)
                .child(road_section);
        }
        root.child(status_bar)
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let start_advanced = std::env::args()
        .skip(1)
        .any(|arg| arg == "--advanced" || arg == "advanced");
    application().run(move |cx: &mut App| {
        text_input::bind_keys(cx);
        let (msg_tx, msg_rx) = tokio_mpsc::unbounded_channel();
        let req_tx = spawn_bridge(msg_tx);
        let msg_rx = RefCell::new(Some(msg_rx));
        let bounds = Bounds::centered(None, size(px(1000.0), px(760.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Lan Mouse Settings".into()),
                    ..Default::default()
                }),
                app_id: Some("lan-mouse-ui".into()),
                ..Default::default()
            },
            move |_window, cx| {
                let msg_rx = msg_rx.borrow_mut().take().expect("message receiver");
                cx.new(|cx| SettingsApp::new(cx, req_tx.clone(), msg_rx, start_advanced))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
