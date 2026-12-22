//! Windows side of window handoff.

use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    fs,
    mem::size_of,
    net::{
        SocketAddr, TcpListener as StdTcpListener, TcpStream as StdTcpStream, ToSocketAddrs,
        UdpSocket,
    },
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

use input_event::scancode;
use tokio::{
    io::{ReadHalf, WriteHalf},
    net::{TcpListener, TcpStream},
    sync::{mpsc as tok_sync_mpsc, watch},
};
use tokio_rustls::client::TlsStream as ClientTlsStream;
use windows::{
    Win32::{
        Foundation::{COLORREF, CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{
                BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CreateSolidBrush, DIB_RGB_COLORS,
                DT_CENTER, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint,
                FillRect, GetMonitorInfoW, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST,
                MONITORINFO, MonitorFromPoint, PAINTSTRUCT, SRCCOPY, SetBkMode, SetTextColor,
                StretchDIBits, TRANSPARENT,
            },
        },
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{
                HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, RegCloseKey,
                RegCreateKeyExW, RegDeleteValueW,
            },
            Threading::{
                AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_TERMINATE,
                TerminateProcess,
            },
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
                KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_ABSOLUTE,
                MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
                MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
                MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
                MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, SetFocus, VK_CONTROL, VK_LBUTTON,
            },
            WindowsAndMessaging::{
                BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
                GetClientRect, GetCursorPos, GetForegroundWindow, GetMessageW, GetSystemMetrics,
                GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HWND_NOTOPMOST,
                HWND_TOPMOST, LWA_ALPHA, LoadCursorW, MSG, PostMessageW, PostQuitMessage,
                RegisterClassExW, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
                SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow, SetLayeredWindowAttributes,
                SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage,
                WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP,
                WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
                WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN,
                WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WNDCLASSEXW, WS_EX_LAYERED,
                WS_OVERLAPPEDWINDOW, WS_VISIBLE,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};
use windows_capture::{
    capture::{Context, GraphicsCaptureApiHandler},
    frame::Frame,
    graphics_capture_api::InternalCaptureControl,
    settings::{
        ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
        MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
    },
    window::Window,
};

use super::{
    Auth, HandoffConfig, HandoffTarget, is_allowed, local_name,
    proto::{self, EncodedFrame, Hello, Input, Msg, Offer, ViewerInput},
    tls,
};

const WM_APP_FRAME: u32 = WM_APP + 1;
const WM_APP_CLOSED: u32 = WM_APP + 2;
const BAR_H: i32 = 44;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn window_title(w: &Window) -> String {
    w.title().unwrap_or_default()
}

fn window_proc(w: &Window) -> String {
    w.process_name().unwrap_or_default()
}

fn win_allowed(cfg: &HandoffConfig, w: &Window) -> bool {
    let title = window_title(w);
    let proc = window_proc(w);
    is_allowed(&cfg.allow, &[&proc, &title])
}

fn hwnd_of(w: &Window) -> HWND {
    HWND(w.as_raw_hwnd())
}

fn window_from_hex(s: &str) -> Option<Window> {
    let s = s.trim().trim_start_matches("0x");
    let val = usize::from_str_radix(s, 16).ok()?;
    let hwnd = HWND(val as *mut c_void);
    let w = Window::from_raw_hwnd(hwnd.0);
    if w.is_valid() { Some(w) } else { None }
}

fn pick_window(
    cfg: &HandoffConfig,
    pattern: Option<&str>,
    address: Option<&str>,
) -> Result<Window, String> {
    if let Some(addr) = address {
        let w = window_from_hex(addr).ok_or_else(|| format!("window {addr} not found"))?;
        if !win_allowed(cfg, &w) {
            return Err(format!(
                "window {} ({}) is not authorized in handoff.toml",
                window_proc(&w),
                window_title(&w)
            ));
        }
        return Ok(w);
    }
    if let Some(pattern) = pattern {
        let p = pattern.to_lowercase();
        let windows = Window::enumerate().map_err(|e| e.to_string())?;
        for w in windows {
            if !w.is_valid() {
                continue;
            }
            let title = window_title(&w).to_lowercase();
            let proc = window_proc(&w).to_lowercase();
            if win_allowed(cfg, &w) && (title.contains(&p) || proc.contains(&p)) {
                return Ok(w);
            }
        }
        return Err(format!("no authorized window matches {pattern:?}"));
    }
    if let Ok(fg) = Window::foreground() {
        if fg.is_valid() && win_allowed(cfg, &fg) {
            return Ok(fg);
        }
    }
    for w in Window::enumerate().map_err(|e| e.to_string())? {
        if w.is_valid() && win_allowed(cfg, &w) {
            return Ok(w);
        }
    }
    Err("no authorized window found (see `lan-mouse handoff list`)".into())
}

pub fn list_windows(cfg: &HandoffConfig) -> Result<(), String> {
    let windows = Window::enumerate().map_err(|e| e.to_string())?;
    for w in windows {
        if !w.is_valid() {
            continue;
        }
        let mark = if win_allowed(cfg, &w) {
            "ALLOWED"
        } else {
            "       "
        };
        let rect = w
            .rect()
            .map(|r| (r.left, r.top, r.right - r.left, r.bottom - r.top))
            .unwrap_or((0, 0, 0, 0));
        println!(
            "{mark} 0x{:x}  proc={}  rect={},{} {}x{}  {:?}",
            w.as_raw_hwnd() as usize,
            window_proc(&w),
            rect.0,
            rect.1,
            rect.2,
            rect.3,
            window_title(&w)
        );
    }
    Ok(())
}

// ---------------- Win32 input injection ----------------

fn send_inputs(inputs: &[INPUT]) {
    let _ = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
}

fn send_mouse_abs(x: i32, y: i32) {
    let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1);
    let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(1);
    let nx = ((x - vx) as i64 * 65535 / (vw - 1).max(1) as i64).clamp(0, 65535) as i32;
    let ny = ((y - vy) as i64 * 65535 / (vh - 1).max(1) as i64).clamp(0, 65535) as i32;
    let mi = MOUSEINPUT {
        dx: nx,
        dy: ny,
        mouseData: 0,
        dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        time: 0,
        dwExtraInfo: 0,
    };
    send_inputs(&[INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi },
    }]);
}

fn send_mouse_button(left: bool, right: bool, middle: bool, state: u8) {
    let flags = if left {
        if state != 0 {
            MOUSEEVENTF_LEFTDOWN
        } else {
            MOUSEEVENTF_LEFTUP
        }
    } else if right {
        if state != 0 {
            MOUSEEVENTF_RIGHTDOWN
        } else {
            MOUSEEVENTF_RIGHTUP
        }
    } else if middle {
        if state != 0 {
            MOUSEEVENTF_MIDDLEDOWN
        } else {
            MOUSEEVENTF_MIDDLEUP
        }
    } else {
        return;
    };
    let mi = MOUSEINPUT {
        dx: 0,
        dy: 0,
        mouseData: 0,
        dwFlags: flags,
        time: 0,
        dwExtraInfo: 0,
    };
    send_inputs(&[INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi },
    }]);
}

fn send_wheel(vertical: bool, clicks: f32) {
    if clicks.abs() < 0.01 {
        return;
    }
    let mi = MOUSEINPUT {
        dx: 0,
        dy: 0,
        mouseData: (clicks * 120.0).round() as u32,
        dwFlags: if vertical {
            MOUSEEVENTF_WHEEL
        } else {
            MOUSEEVENTF_HWHEEL
        },
        time: 0,
        dwExtraInfo: 0,
    };
    send_inputs(&[INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi },
    }]);
}

fn send_key(linux_key: u32, state: u8) {
    let Ok(linux) = scancode::Linux::try_from(linux_key) else {
        return;
    };
    let Ok(win) = scancode::Windows::try_from(linux) else {
        return;
    };
    let raw = win as u16;
    let extended = raw > 0xff;
    let mut flags = KEYEVENTF_SCANCODE;
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if state == 0 {
        flags |= KEYEVENTF_KEYUP;
    }
    let ki = KEYBDINPUT {
        wVk: Default::default(),
        wScan: raw & 0xff,
        dwFlags: flags,
        time: 0,
        dwExtraInfo: 0,
    };
    send_inputs(&[INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki },
    }]);
}

fn force_foreground(hwnd: HWND) {
    unsafe {
        let fg = GetForegroundWindow();
        if fg == hwnd {
            return;
        }
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let cur_thread = GetCurrentThreadId();
        if fg_thread != 0 && fg_thread != cur_thread {
            let _ = AttachThreadInput(cur_thread, fg_thread, true);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        if fg_thread != 0 && fg_thread != cur_thread {
            let _ = AttachThreadInput(cur_thread, fg_thread, false);
        }
    }
}

// ---------------- Windows source capture ----------------

struct WinCapture {
    tx: watch::Sender<Option<Arc<EncodedFrame>>>,
    quality: u8,
    first: bool,
    rgb: Vec<u8>,
}

impl GraphicsCaptureApiHandler for WinCapture {
    type Flags = (watch::Sender<Option<Arc<EncodedFrame>>>, u8);
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let (tx, quality) = ctx.flags;
        Ok(Self {
            tx,
            quality,
            first: false,
            rgb: Vec::new(),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let mut buf = frame.buffer().map_err(|e| {
            log::warn!("handoff capture buffer: {e}");
            e
        })?;
        let w = buf.width();
        let h = buf.height();
        if w == 0 || h == 0 {
            return Ok(());
        }
        // Settings request ColorFormat::Rgba8; frame buffers are packed RGBA8.
        let data = buf.as_nopadding_buffer().map_err(|e| {
            log::warn!("handoff capture padding: {e}");
            e
        })?;
        if !self.first {
            self.first = true;
            log::info!(
                "handoff capture first frame {}x{} bytes={}",
                w,
                h,
                data.len()
            );
        }
        let need = (w * h * 3) as usize;
        self.rgb.clear();
        self.rgb.reserve(need);
        for px in data.chunks_exact(4) {
            self.rgb.extend_from_slice(&px[..3]);
        }
        let mut jpeg = Vec::with_capacity(need / 16);
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, self.quality);
        enc.encode(&self.rgb, w, h, image::ExtendedColorType::Rgb8)
            .map_err(|e| {
                log::warn!("handoff capture jpeg: {e}");
                e
            })?;
        let _ = self.tx.send(Some(Arc::new(EncodedFrame {
            width: w,
            height: h,
            jpeg,
        })));
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        log::warn!("handoff capture item closed");
        Ok(())
    }
}

impl Drop for WinCapture {
    fn drop(&mut self) {
        log::info!("handoff capture handler dropped");
    }
}

fn frame_rect(hwnd: HWND) -> RECT {
    let mut rect = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
        .is_err()
        {
            let _ = GetWindowRect(hwnd, &mut rect);
        }
    }
    rect
}

struct WinHandoff {
    hwnd: HWND,
    orig_ex: isize,
    restored: bool,
}

impl WinHandoff {
    fn hide(hwnd: HWND) -> Self {
        let orig_ex = unsafe {
            GetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE)
        };
        unsafe {
            let layered = orig_ex | WS_EX_LAYERED.0 as isize;
            SetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
                layered,
            );
            // Alpha 1 is visually invisible, but unlike alpha 0 it still receives
            // mouse input and keeps DWM updating the WGC capture surface.
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOACTIVATE
                    | SWP_SHOWWINDOW
                    | windows::Win32::UI::WindowsAndMessaging::SWP_FRAMECHANGED,
            );
            force_foreground(hwnd);
        }
        Self {
            hwnd,
            orig_ex,
            restored: false,
        }
    }

    fn restore(&mut self) {
        if self.restored {
            return;
        }
        self.restored = true;
        unsafe {
            let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), 255, LWA_ALPHA);
            let _ = SetWindowLongPtrW(
                self.hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
                self.orig_ex,
            );
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOACTIVATE
                    | SWP_SHOWWINDOW
                    | windows::Win32::UI::WindowsAndMessaging::SWP_FRAMECHANGED,
            );
        }
    }
}

impl Drop for WinHandoff {
    fn drop(&mut self) {
        self.restore();
    }
}

struct SendLock {
    path: PathBuf,
}

impl SendLock {
    fn acquire() -> Result<Self, String> {
        let dir = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join("lan-mouse");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("handoff.lock");
        if path.exists() {
            if let Ok(meta) = fs::metadata(&path) {
                if meta
                    .modified()
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .unwrap_or(Duration::ZERO)
                    > Duration::from_secs(30)
                {
                    let _ = fs::remove_file(&path);
                }
            }
        }
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => Ok(Self { path }),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                Err("another handoff is already active".into())
            }
            Err(e) => Err(format!("lock {}: {e}", path.display())),
        }
    }
}

impl Drop for SendLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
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
    write_handoff_marker(config_path);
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
        log::info!("handoff offer from {} for {:?}", src.ip(), offer.title);
        let exe = crate::current_exe().map_err(|e| e.to_string())?;
        let mut child = Command::new(exe)
            .arg("--config")
            .arg(config_path)
            .args(["handoff", "view", &target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("spawn viewer: {e}"))?;
        // Do not block the offer listener while a viewer is open: it must
        // still answer discovery probes and accept new offers.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

fn map_input(input: Input, rect: RECT) -> Result<(), String> {
    match input {
        Input::PointerMove { x, y } => {
            let px = rect.left + (x * (rect.right - rect.left - 1) as f32) as i32;
            let py = rect.top + (y * (rect.bottom - rect.top - 1) as f32) as i32;
            send_mouse_abs(px, py);
        }
        Input::PointerButton { button, state } => match button {
            x if x == input_event::BTN_LEFT => send_mouse_button(true, false, false, state),
            x if x == input_event::BTN_RIGHT => send_mouse_button(false, true, false, state),
            x if x == input_event::BTN_MIDDLE => send_mouse_button(false, false, true, state),
            _ => {}
        },
        Input::Scroll { dx, dy } => {
            if dy.abs() > 0.01 {
                send_wheel(true, -dy);
            }
            if dx.abs() > 0.01 {
                send_wheel(false, dx);
            }
        }
        Input::Key { code, state } => send_key(code, state),
    }
    Ok(())
}

pub fn send_window(
    cfg: &HandoffConfig,
    auth: &Auth,
    peer: String,
    pattern: Option<String>,
    address: Option<String>,
) -> Result<(), String> {
    // Check the other PC before touching the window.
    super::preflight_peer(cfg, &peer)?;
    let _lock = SendLock::acquire()?;
    let win = pick_window(cfg, pattern.as_deref(), address.as_deref())?;
    let hwnd = hwnd_of(&win);
    let title = window_title(&win);
    let rect = frame_rect(hwnd);
    let width = (rect.right - rect.left).max(1) as u32;
    let height = (rect.bottom - rect.top).max(1) as u32;

    // Stay visible until a real viewer finishes the handshake. No window is
    // hidden just because an offer was sent.
    let mut handoff: Option<WinHandoff> = None;

    // Prefer the fixed handoff port so one firewall rule covers both directions.
    let listener = StdTcpListener::bind(("0.0.0.0", cfg.offer_port))
        .or_else(|_| StdTcpListener::bind("0.0.0.0:0"))
        .map_err(|e| format!("bind session: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();

    let (frame_tx, frame_rx) = watch::channel::<Option<Arc<EncodedFrame>>>(None);
    let quality = cfg.jpeg_quality.clamp(20, 98);
    let interval = Duration::from_millis(1000 / cfg.max_fps.clamp(1, 60) as u64);
    let settings = Settings::new(
        win,
        CursorCaptureSettings::WithoutCursor,
        DrawBorderSettings::WithoutBorder,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Custom(interval),
        DirtyRegionSettings::Default,
        ColorFormat::Rgba8,
        (frame_tx.clone(), quality),
    );
    let capture = WinCapture::start_free_threaded(settings)
        .map_err(|e| format!("start window capture: {e}"))?;

    let wait_start = Instant::now();
    while frame_rx.borrow().is_none() && wait_start.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(30));
    }
    if frame_rx.borrow().is_none() {
        log::warn!(
            "handoff capture first frame not ready after 2s (finished={})",
            capture.is_finished()
        );
    }
    if let Err(e) = send_offer(&peer, cfg, port, width, height, &title) {
        let _ = capture.stop();
        return Err(e);
    }
    lan_mouse_ipc::publish_event(lan_mouse_ipc::StreamEvent::Handoff {
        state: "started".into(),
        peer: peer.clone(),
        title: title.clone(),
    });

    let result = (|| -> Result<(), String> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        rt.block_on(async {
            let listener = TcpListener::from_std(listener).map_err(|e| e.to_string())?;
            let first_accept = tokio::time::timeout(super::VIEWER_WAIT, listener.accept()).await;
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
                        match tokio::time::timeout(remaining, listener.accept()).await {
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
                    if handoff.is_none() {
                        handoff = Some(WinHandoff::hide(hwnd));
                    }
                    let hello = Hello {
                        name: local_name(),
                        title: title.clone(),
                        width,
                        height,
                    };
                    proto::write_hello(&mut writer, &hello).await?;
                    log::info!("handoff session started (capture_finished={})", capture.is_finished());

                    let mut frames = frame_rx.clone();
                    let mut msgs = proto::MsgStream::new(reader);
                    let mut last_sent = Instant::now() - Duration::from_secs(1);
                    let mut back = false;
                    let mut held_keys: HashSet<u32> = HashSet::new();
                    loop {
                        tokio::select! {
                            changed = frames.changed() => {
                                if changed.is_err() {
                                    log::warn!("handoff capture channel closed");
                                    break;
                                }
                                let frame = frames.borrow_and_update().clone();
                                if let Some(frame) = frame {
                                    if last_sent.elapsed() >= interval {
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
                                    Ok(Msg::Input(Input::Key { code, state })) => {
                                        force_foreground(hwnd);
                                        if state != 0 {
                                            held_keys.insert(code);
                                        } else {
                                            held_keys.remove(&code);
                                        }
                                        send_key(code, state);
                                    }
                                    Ok(Msg::Input(input)) => {
                                        force_foreground(hwnd);
                                        let _ = map_input(input, rect);
                                    }
                                    Ok(Msg::Back) => {
                                        log::info!("handoff source got Send back");
                                        back = true;
                                        break;
                                    }
                                    Ok(_) => {}
                                    Err(e) => { log::warn!("handoff source read: {e}"); break; }
                                }
                            }
                        }
                    }
                    // Do not leave any key held on this PC if the link drops.
                    for code in held_keys.drain() {
                        send_key(code, 0);
                    }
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

    let _ = capture.stop();
    if let Some(handoff) = handoff.as_mut() {
        handoff.restore();
    }
    lan_mouse_ipc::publish_event(lan_mouse_ipc::StreamEvent::Handoff {
        state: if result.is_ok() { "ended" } else { "failed" }.into(),
        peer,
        title,
    });
    result
}

// ---------------- Windows viewer window ----------------

struct FrameData {
    w: u32,
    h: u32,
    bgra: Vec<u8>,
}

struct ViewerState {
    frame: Option<FrameData>,
    input: Option<tok_sync_mpsc::UnboundedSender<ViewerInput>>,
    closing: bool,
    error: bool,
    header: String,
    status: Option<String>,
}

static VIEWER: OnceLock<Mutex<ViewerState>> = OnceLock::new();

fn viewer_state() -> &'static Mutex<ViewerState> {
    VIEWER.get_or_init(|| {
        Mutex::new(ViewerState {
            frame: None,
            input: None,
            closing: false,
            error: false,
            header: "Lan Mouse Handoff".into(),
            status: Some("Connecting to the other PC...".into()),
        })
    })
}

fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

fn fit_rect(cw: i32, ch: i32, fw: u32, fh: u32) -> (i32, i32, i32, i32) {
    let avail_w = cw.max(1);
    let avail_h = (ch - BAR_H).max(1);
    if fw == 0 || fh == 0 {
        return (0, BAR_H, avail_w, avail_h);
    }
    let scale = (avail_w as f32 / fw as f32).min(avail_h as f32 / fh as f32);
    let dw = (fw as f32 * scale).round().max(1.0) as i32;
    let dh = (fh as f32 * scale).round().max(1.0) as i32;
    ((avail_w - dw) / 2, BAR_H + (avail_h - dh) / 2, dw, dh)
}

fn button_rect(cw: i32) -> RECT {
    RECT {
        left: (cw - 156).max(4),
        top: 6,
        right: (cw - 10).max(150),
        bottom: BAR_H - 6,
    }
}

fn map_norm(hwnd: HWND, x: i32, y: i32) -> Option<(f32, f32)> {
    let (cw, ch) = client_size(hwnd);
    let f = {
        let st = viewer_state().lock().ok()?;
        let f = st.frame.as_ref()?;
        (f.w, f.h)
    };
    let (dx, dy, dw, dh) = fit_rect(cw, ch, f.0, f.1);
    let nx = ((x - dx) as f32 / dw.max(1) as f32).clamp(0.0, 1.0);
    let ny = ((y - dy) as f32 / dh.max(1) as f32).clamp(0.0, 1.0);
    Some((nx, ny))
}

fn viewer_held_keys() -> &'static Mutex<HashSet<u32>> {
    static HELD: OnceLock<Mutex<HashSet<u32>>> = OnceLock::new();
    HELD.get_or_init(|| Mutex::new(HashSet::new()))
}

fn release_viewer_keys() {
    let codes: Vec<u32> = match viewer_held_keys().lock() {
        Ok(mut held) => held.drain().collect(),
        Err(_) => return,
    };
    for code in codes {
        send_viewer_input(ViewerInput::Event(Input::Key { code, state: 0 }));
    }
}

fn send_viewer_input(input: ViewerInput) {
    if let Ok(st) = viewer_state().lock() {
        if let Some(tx) = st.input.as_ref() {
            let _ = tx.send(input);
        }
    }
}

fn mouse_move(hwnd: HWND, lparam: LPARAM) {
    let x = (lparam.0 & 0xffff) as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
    if y < BAR_H {
        return;
    }
    if let Some((nx, ny)) = map_norm(hwnd, x, y) {
        send_viewer_input(ViewerInput::Event(Input::PointerMove { x: nx, y: ny }));
    }
}

fn mouse_button_ev(button: u32, state: u8) {
    send_viewer_input(ViewerInput::Event(Input::PointerButton { button, state }));
}

unsafe fn paint_window(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    let (cw, ch) = client_size(hwnd);
    let full = RECT {
        left: 0,
        top: 0,
        right: cw,
        bottom: ch,
    };
    let bg = CreateSolidBrush(COLORREF(0x00202020));
    FillRect(hdc, &full, bg);
    let _ = DeleteObject(HGDIOBJ(bg.0));

    let bar = RECT {
        left: 0,
        top: 0,
        right: cw,
        bottom: BAR_H,
    };
    let bar_brush = CreateSolidBrush(COLORREF(0x00303030));
    FillRect(hdc, &bar, bar_brush);
    let _ = DeleteObject(HGDIOBJ(bar_brush.0));

    let btn = button_rect(cw);
    let (closing, error, header, status) = viewer_state()
        .lock()
        .map(|s| (s.closing, s.error, s.header.clone(), s.status.clone()))
        .unwrap_or_else(|_| (true, true, "Lan Mouse Handoff".into(), None));
    let btn_brush = CreateSolidBrush(COLORREF(if closing && !error {
        0x00404040
    } else {
        0x00a05010
    }));
    FillRect(hdc, &btn, btn_brush);
    let _ = DeleteObject(HGDIOBJ(btn_brush.0));

    SetBkMode(hdc, TRANSPARENT);
    SetTextColor(hdc, COLORREF(0x00ffffff));
    let mut head = wide(&header);
    let head_len = head.len().saturating_sub(1);
    let mut head_rc = RECT {
        left: 14,
        top: 0,
        right: btn.left - 10,
        bottom: BAR_H,
    };
    DrawTextW(
        hdc,
        &mut head[..head_len],
        &mut head_rc,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    let mut text = wide(if error {
        "Close"
    } else if closing {
        "Sending back..."
    } else {
        "Send back"
    });
    let text_len = text.len().saturating_sub(1);
    let mut tr = btn;
    DrawTextW(
        hdc,
        &mut text[..text_len],
        &mut tr,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    if let Some(status) = status {
        let mut st = wide(&status);
        let n = st.len().saturating_sub(1);
        let mut r = RECT {
            left: 0,
            top: BAR_H,
            right: cw,
            bottom: ch,
        };
        DrawTextW(
            hdc,
            &mut st[..n],
            &mut r,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    } else {
        let frame_draw = {
            let st = viewer_state().lock();
            if let Ok(st) = st {
                if let Some(f) = st.frame.as_ref() {
                    let (dx, dy, dw, dh) = fit_rect(cw, ch, f.w, f.h);
                    let mut bmi = BITMAPINFO::default();
                    bmi.bmiHeader = BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: f.w as i32,
                        biHeight: -(f.h as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: 0,
                        biSizeImage: f.w * f.h * 4,
                        ..Default::default()
                    };
                    StretchDIBits(
                        hdc,
                        dx,
                        dy,
                        dw,
                        dh,
                        0,
                        0,
                        f.w as i32,
                        f.h as i32,
                        Some(f.bgra.as_ptr() as *const c_void),
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if !frame_draw {
            let mut wait = wide("Waiting for the window...");
            let n = wait.len().saturating_sub(1);
            let mut r = RECT {
                left: 0,
                top: BAR_H,
                right: cw,
                bottom: ch,
            };
            DrawTextW(
                hdc,
                &mut wait[..n],
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }
    let _ = EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_window(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_APP_FRAME => {
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_APP_CLOSED => {
            let _ = DestroyWindow(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            mouse_move(hwnd, lparam);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let (cw, _) = client_size(hwnd);
            let btn = button_rect(cw);
            if x >= btn.left && x <= btn.right && y >= btn.top && y <= btn.bottom {
                let is_error = viewer_state().lock().map(|s| s.error).unwrap_or(true);
                if is_error {
                    let _ = DestroyWindow(hwnd);
                } else {
                    release_viewer_keys();
                    if let Ok(mut st) = viewer_state().lock() {
                        if !st.closing {
                            st.closing = true;
                            if let Some(tx) = st.input.as_ref() {
                                let _ = tx.send(ViewerInput::Back);
                            }
                        }
                    }
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            } else if y >= BAR_H {
                mouse_move(hwnd, lparam);
                mouse_button_ev(input_event::BTN_LEFT, 1);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            if y >= BAR_H {
                mouse_move(hwnd, lparam);
                mouse_button_ev(input_event::BTN_LEFT, 0);
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            if y >= BAR_H {
                mouse_move(hwnd, lparam);
                mouse_button_ev(input_event::BTN_RIGHT, 1);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            if y >= BAR_H {
                mouse_move(hwnd, lparam);
                mouse_button_ev(input_event::BTN_RIGHT, 0);
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN => {
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            if y >= BAR_H {
                mouse_move(hwnd, lparam);
                mouse_button_ev(input_event::BTN_MIDDLE, 1);
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            if y >= BAR_H {
                mouse_move(hwnd, lparam);
                mouse_button_ev(input_event::BTN_MIDDLE, 0);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
            send_viewer_input(ViewerInput::Event(Input::Scroll {
                dx: 0.0,
                dy: -delta,
            }));
            LRESULT(0)
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
            send_viewer_input(ViewerInput::Event(Input::Scroll { dx: delta, dy: 0.0 }));
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let state = if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                1
            } else {
                0
            };
            let raw = ((lparam.0 >> 16) & 0xff) as u16;
            let extended = (lparam.0 & (1 << 24)) != 0;
            let code = if extended { 0xE000 | raw } else { raw };
            if let Ok(win) = scancode::Windows::try_from(code as u32) {
                if let Ok(linux) = scancode::Linux::try_from(win) {
                    let linux = linux as u32;
                    if let Ok(mut held) = viewer_held_keys().lock() {
                        if state != 0 {
                            held.insert(linux);
                        } else {
                            held.remove(&linux);
                        }
                    }
                    send_viewer_input(ViewerInput::Event(Input::Key { code: linux, state }));
                }
            }
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            release_viewer_keys();
            LRESULT(0)
        }
        WM_CLOSE => {
            release_viewer_keys();
            let closing = {
                let mut st = match viewer_state().lock() {
                    Ok(st) => st,
                    Err(_) => return DefWindowProcW(hwnd, msg, wparam, lparam),
                };
                let was = st.closing;
                st.closing = true;
                if !was {
                    if let Some(tx) = st.input.as_ref() {
                        let _ = tx.send(ViewerInput::Back);
                    }
                }
                true
            };
            if closing {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn register_viewer_class() -> Result<(), String> {
    let hmodule = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let cursor = unsafe { LoadCursorW(None, windows::Win32::UI::WindowsAndMessaging::IDC_ARROW) }
        .map_err(|e| e.to_string())?;
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: windows::Win32::UI::WindowsAndMessaging::CS_HREDRAW
            | windows::Win32::UI::WindowsAndMessaging::CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hInstance: hmodule.into(),
        hCursor: cursor,
        lpszClassName: w!("LanMouseHandoffViewer"),
        ..Default::default()
    };
    let atom = unsafe { RegisterClassExW(&wc) };
    if atom == 0 {
        // already registered is fine
    }
    Ok(())
}

fn create_viewer_window() -> Result<HWND, String> {
    register_viewer_class()?;
    let hmodule = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let w = (sw * 3 / 4).clamp(720, 1200);
    let h = (sh * 3 / 4).clamp(480, 860);
    let x = (sw - w) / 2;
    let y = (sh - h) / 2;
    let title = wide("Lan Mouse Handoff: connecting...");
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("LanMouseHandoffViewer"),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hmodule.into()),
            None,
        )
    }
    .map_err(|e| format!("create viewer window: {e}"))?;
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
    }
    Ok(hwnd)
}

fn resize_viewer_for(hwnd: HWND, sw: u32, sh: u32) {
    let scw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let sch = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let scale = ((scw as f32 * 0.85) / sw.max(1) as f32)
        .min((sch as f32 * 0.85) / sh.max(1) as f32)
        .min(1.0);
    let cw = (sw as f32 * scale).round().max(320.0) as i32;
    let ch = (sh as f32 * scale).round().max(240.0) as i32 + BAR_H;
    let w = cw + 16;
    let h = ch + 39;
    let x = (scw - w) / 2;
    let y = (sch - h) / 2;
    unsafe {
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOACTIVATE);
    }
}

fn viewer_post_frame(hwnd_val: usize) {
    unsafe {
        let _ = PostMessageW(
            Some(HWND(hwnd_val as *mut c_void)),
            WM_APP_FRAME,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

fn viewer_network(
    auth: Auth,
    target: String,
    hwnd_val: usize,
    mut input_rx: tok_sync_mpsc::UnboundedReceiver<ViewerInput>,
) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            log::warn!("handoff viewer: {e}");
            return;
        }
    };
    let mut deadline: Option<Instant> = None;
    loop {
        enum Step {
            Msg(Result<Msg, String>),
            Input(Option<ViewerInput>),
        }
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
            let mut msgs = proto::MsgStream::new(reader);
            loop {
                let step = tokio::select! {
                    msg = msgs.next() => Step::Msg(msg),
                    input = input_rx.recv() => Step::Input(input),
                };
                match step {
                    Step::Msg(msg) => match msg {
                        Ok(Msg::Hello(h)) => {
                            resize_viewer_for(HWND(hwnd_val as *mut c_void), h.width, h.height);
                            let title =
                                wide(&format!("Lan Mouse Handoff: {} (from {})", h.title, h.name));
                            unsafe {
                                let _ = SetWindowTextW(
                                    HWND(hwnd_val as *mut c_void),
                                    PCWSTR(title.as_ptr()),
                                );
                            }
                            if let Ok(mut st) = viewer_state().lock() {
                                st.header = format!("{} (from {})", h.title, h.name);
                                st.status = None;
                            }
                            viewer_post_frame(hwnd_val);
                        }
                        Ok(Msg::Frame(f)) => {
                            match image::load_from_memory_with_format(
                                &f.jpeg,
                                image::ImageFormat::Jpeg,
                            ) {
                                Ok(img) => {
                                    let rgba = img.to_rgba8();
                                    let (w, h) = (rgba.width(), rgba.height());
                                    let mut raw = rgba.into_raw();
                                    // RGBA -> BGRA for GDI
                                    for px in raw.chunks_exact_mut(4) {
                                        px.swap(0, 2);
                                    }
                                    if let Ok(mut st) = viewer_state().lock() {
                                        st.frame = Some(FrameData { w, h, bgra: raw });
                                    }
                                    viewer_post_frame(hwnd_val);
                                }
                                Err(e) => log::warn!("handoff jpeg decode: {e}"),
                            }
                        }
                        Ok(Msg::Back) => break,
                        Ok(_) => {}
                        Err(e) => return Err(e),
                    },
                    Step::Input(Some(first)) => {
                        if proto::write_viewer_input(&mut writer, first, &mut input_rx).await? {
                            break;
                        }
                    }
                    Step::Input(None) => {
                        let _ = proto::write_msg(&mut writer, &Msg::Back).await;
                        break;
                    }
                }
            }
            Ok(())
        });
        match attempt {
            Ok(_) => {
                if let Ok(mut st) = viewer_state().lock() {
                    st.input = None;
                }
                let _ = unsafe {
                    PostMessageW(
                        Some(HWND(hwnd_val as *mut c_void)),
                        WM_APP_CLOSED,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
                return;
            }
            Err(e) => {
                if established {
                    deadline = Some(Instant::now() + Duration::from_secs(35));
                    log::info!("handoff viewer link lost ({e}); retrying");
                    if let Ok(mut st) = viewer_state().lock() {
                        st.status = Some("Connection lost. Reconnecting...".into());
                    }
                    viewer_post_frame(hwnd_val);
                } else {
                    let dl =
                        *deadline.get_or_insert_with(|| Instant::now() + Duration::from_secs(35));
                    if Instant::now() >= dl {
                        log::warn!("handoff viewer closed: {e}");
                        if let Ok(mut held) = viewer_held_keys().lock() {
                            held.clear();
                        }
                        if let Ok(mut st) = viewer_state().lock() {
                            st.status = Some(format!("Connection closed: {e}"));
                            st.closing = true;
                            st.error = true;
                            st.input = None;
                        }
                        viewer_post_frame(hwnd_val);
                        return;
                    }
                    log::info!("handoff viewer connect failed ({e}); retrying");
                }
                let wait_until = Instant::now() + Duration::from_secs(1);
                while Instant::now() < wait_until {
                    match input_rx.try_recv() {
                        Ok(ViewerInput::Back) => {
                            let _ = unsafe {
                                PostMessageW(
                                    Some(HWND(hwnd_val as *mut c_void)),
                                    WM_APP_CLOSED,
                                    WPARAM(0),
                                    LPARAM(0),
                                )
                            };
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

pub fn run_viewer(auth: &Auth, target: &str) -> Result<(), String> {
    let hwnd = create_viewer_window()?;
    let (input_tx, input_rx) = tok_sync_mpsc::unbounded_channel::<ViewerInput>();
    {
        let mut st = viewer_state()
            .lock()
            .map_err(|_| "state lock".to_string())?;
        st.input = Some(input_tx);
    }
    let net = {
        let auth = auth.clone();
        let target = target.to_string();
        let hwnd_val = hwnd.0 as usize;
        thread::Builder::new()
            .name("handoff-viewer".into())
            .spawn(move || viewer_network(auth, target, hwnd_val, input_rx))
            .map_err(|e| e.to_string())?
    };
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let _ = net.join();
    Ok(())
}

// ---------------- Windows daemon keeper and idle watcher ----------------

fn append_stdio(name: &str) -> (Stdio, Stdio) {
    let dir = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("lan-mouse");
    let _ = fs::create_dir_all(&dir);
    match fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name))
    {
        Ok(file) => {
            let err = file
                .try_clone()
                .map(Stdio::from)
                .unwrap_or_else(|_| Stdio::null());
            (Stdio::from(file), err)
        }
        Err(_) => (Stdio::null(), Stdio::null()),
    }
}

fn mouse_listening() -> bool {
    StdTcpStream::connect_timeout(
        &SocketAddr::from(([127, 0, 0, 1], 4242)),
        Duration::from_millis(250),
    )
    .is_ok()
}

const INSTALL_DIR: &str = r"C:\Apps\Lan Mouse";
const MOUSE_MARKER: &str = "lan-mouse-mouse.build";
const HANDOFF_MARKER: &str = "lan-mouse-handoff.build";

fn file_stamp(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(format!("{}:{mtime}", meta.len()))
}

fn marker_path(config_path: &Path, name: &str) -> PathBuf {
    config_path
        .parent()
        .map(|p| p.join(name))
        .unwrap_or_else(|| PathBuf::from(name))
}

fn write_marker(config_path: &Path, name: &str, exe: &Path) {
    if let Some(stamp) = file_stamp(exe) {
        let _ = fs::write(marker_path(config_path, name), stamp);
    }
}

fn marker_matches(config_path: &Path, name: &str, exe: &Path) -> bool {
    let Some(stamp) = file_stamp(exe) else {
        return false;
    };
    fs::read_to_string(marker_path(config_path, name))
        .map(|s| s.trim() == stamp)
        .unwrap_or(false)
}

/// Called by the mouse daemon after startup so `handoff ensure` can tell
/// whether the running daemon is still the exe that is on disk.
pub fn write_daemon_marker(config_path: &Path) {
    if let Ok(exe) = crate::current_exe() {
        write_marker(config_path, MOUSE_MARKER, &exe);
    }
}

fn write_handoff_marker(config_path: &Path) {
    if let Ok(exe) = crate::current_exe() {
        write_marker(config_path, HANDOFF_MARKER, &exe);
    }
}

fn find_exe_in_dir(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    names
        .iter()
        .map(|name| dir.join(name))
        .find(|candidate| candidate.is_file())
}

fn app_dir() -> PathBuf {
    let installed = PathBuf::from(INSTALL_DIR);
    if find_exe_in_dir(&installed, &["lan-mouse.exe", "lan-mouse-handoff.exe"]).is_some() {
        return installed;
    }
    crate::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or(installed)
}

fn mouse_daemon_exe() -> Option<PathBuf> {
    find_exe_in_dir(
        &app_dir(),
        &["lan-mouse.exe", "lan-mouse-windows-x86_64.exe"],
    )
}

fn handoff_daemon_exe() -> Option<PathBuf> {
    find_exe_in_dir(
        &app_dir(),
        &[
            "lan-mouse-handoff.exe",
            "lan-mouse.exe",
            "lan-mouse-windows-x86_64.exe",
        ],
    )
}

fn wait_until(mut ready: impl FnMut() -> bool, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if ready() {
            return true;
        }
        thread::sleep(Duration::from_millis(100));
    }
    ready()
}

/// Stop other Lan Mouse processes by image name. The current process is
/// skipped so `lan-mouse.exe handoff ensure` can restart its own daemon.
fn kill_processes_named(names: &[&str]) {
    let me = std::process::id();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let image = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if entry.th32ProcessID != me && names.iter().any(|n| n.eq_ignore_ascii_case(&image))
                {
                    if let Ok(proc) = OpenProcess(PROCESS_TERMINATE, false, entry.th32ProcessID) {
                        let _ = TerminateProcess(proc, 1);
                        let _ = CloseHandle(proc);
                    }
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
}

fn start_mouse_daemon(config_path: &Path) {
    let Some(candidate) = mouse_daemon_exe() else {
        log::warn!("mouse daemon not found");
        return;
    };
    let (out, err) = append_stdio("lan-mouse.log");
    match Command::new(&candidate)
        .arg("--config")
        .arg(config_path)
        .arg("daemon")
        .stdout(out)
        .stderr(err)
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(_) => log::info!("started mouse daemon: {}", candidate.display()),
        Err(e) => log::warn!("start mouse daemon: {e}"),
    }
}

fn ensure_mouse_daemon(config_path: &Path) {
    if mouse_listening() {
        let current = mouse_daemon_exe()
            .map(|exe| marker_matches(config_path, MOUSE_MARKER, &exe))
            .unwrap_or(false);
        if current {
            return;
        }
        log::info!("mouse daemon is stale; restarting");
        kill_processes_named(&["lan-mouse.exe", "lan-mouse-windows-x86_64.exe"]);
        wait_until(|| !mouse_listening(), Duration::from_millis(1500));
        if mouse_listening() {
            log::warn!("mouse daemon did not stop; not starting a second one");
            return;
        }
    }
    log::info!("mouse daemon is down; restarting");
    start_mouse_daemon(config_path);
}

fn unregister_autostart() {
    let sub_key = HSTRING::from(r"Software\Microsoft\Windows\CurrentVersion\Run");
    let mut h_key = HKEY::default();
    // SAFETY: valid registry key handles and NUL-terminated UTF-16 names.
    if unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &sub_key,
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut h_key,
            None,
        )
    }
    .is_ok()
    {
        let res = unsafe { RegDeleteValueW(h_key, &HSTRING::from("LanMouse")) };
        if res.is_ok() {
            log::info!("removed Lan Mouse autostart registry entry");
        }
        // SAFETY: we own this handle.
        let _ = unsafe { RegCloseKey(h_key) };
    }
}

fn start_handoff_daemon(config_path: &Path, cfg: &HandoffConfig) -> Result<(), String> {
    if !mouse_listening() {
        return Err("mouse daemon is not running".into());
    }
    let exe = handoff_daemon_exe().ok_or("handoff daemon exe not found")?;
    let handoff_listening = UdpSocket::bind(("0.0.0.0", cfg.offer_port)).is_err();
    if handoff_listening && !marker_matches(config_path, HANDOFF_MARKER, &exe) {
        log::info!("handoff daemon is stale; restarting");
        kill_processes_named(&["lan-mouse-handoff.exe"]);
        wait_until(
            || UdpSocket::bind(("0.0.0.0", cfg.offer_port)).is_ok(),
            Duration::from_millis(1500),
        );
    }
    if UdpSocket::bind(("0.0.0.0", cfg.offer_port)).is_ok() {
        let (out, err) = append_stdio("handoff.log");
        Command::new(&exe)
            .arg("--config")
            .arg(config_path)
            .args(["handoff", "daemon"])
            .stdout(out)
            .stderr(err)
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("start handoff daemon: {e}"))?;
        log::info!("started handoff daemon");
    }
    Ok(())
}

fn read_handoff_cfg(config_path: &Path) -> HandoffConfig {
    if let Some(dir) = config_path.parent() {
        if let Ok(text) = fs::read_to_string(dir.join("handoff.toml")) {
            if let Ok(cfg) = toml::from_str::<HandoffConfig>(&text) {
                return cfg;
            }
        }
    }
    HandoffConfig::default()
}

/// Restart only the mouse daemon so Transfer mode sharing tasks apply.
pub fn restart_mouse_daemon(config_path: &Path) -> Result<(), String> {
    kill_processes_named(&["lan-mouse.exe", "lan-mouse-windows-x86_64.exe"]);
    wait_until(|| !mouse_listening(), Duration::from_secs(2));
    if mouse_listening() {
        return Err("old mouse daemon did not stop".into());
    }
    start_mouse_daemon(config_path);
    if !wait_until(mouse_listening, Duration::from_secs(5)) {
        return Err("mouse daemon did not start".into());
    }
    Ok(())
}

/// Start or stop only the handoff daemon for the extras switch (Transfer mode).
/// The mouse daemon stays up either way.
pub fn sync_handoff_daemon(config_path: &Path, on: bool) -> Result<(), String> {
    if !on {
        kill_processes_named(&["lan-mouse-handoff.exe"]);
        return Ok(());
    }
    let cfg = read_handoff_cfg(config_path);
    start_handoff_daemon(config_path, &cfg)
}

fn ps_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn launcher_vbs(exe: &Path) -> String {
    let exe = exe.display().to_string().replace('"', "\"\"");
    format!(
        "Set sh = CreateObject(\"WScript.Shell\")\r\nsh.Run \"\"\"{exe}\"\" start\", 0, False\r\n"
    )
}

fn write_if_different(path: &Path, text: &str) -> bool {
    if fs::read_to_string(path).map(|s| s == text).unwrap_or(false) {
        return false;
    }
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    fs::write(path, text).is_ok()
}

/// Create Desktop and Start Menu shortcuts for the launcher. They are only
/// click targets; none of them goes into the Startup folder or the Run key.
fn ensure_shortcuts(launcher: &Path, exe: &Path) -> bool {
    let app = app_dir();
    let script = format!(
        "$ErrorActionPreference='Stop'; $w=New-Object -ComObject WScript.Shell; $vbs={vbs}; $exe={exe}; $dirs=@([Environment]::GetFolderPath('Desktop'),[Environment]::GetFolderPath('Programs')); foreach($d in $dirs){{ if($d){{ $p=Join-Path $d 'Start Lan Mouse.lnk'; $s=$w.CreateShortcut($p); $s.TargetPath=Join-Path $env:SystemRoot 'System32\\wscript.exe'; $s.Arguments='\"'+$vbs+'\"'; $s.WorkingDirectory={work}; $s.IconLocation=$exe+',0'; $s.Description='Start Lan Mouse: basic mouse and keyboard sharing.'; $s.Save() }} }}",
        vbs = ps_single_quote(&launcher.display().to_string()),
        exe = ps_single_quote(&exe.display().to_string()),
        work = ps_single_quote(&app.display().to_string()),
    );
    let ok = Command::new("powershell")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        return true;
    }
    // Fallback when PowerShell is not available: put the launcher script
    // itself on the Desktop and Start Menu. It is not an autostart entry.
    let vbs = launcher_vbs(exe);
    if let Ok(profile) = std::env::var("USERPROFILE") {
        write_if_different(
            &PathBuf::from(&profile).join("Desktop\\Start Lan Mouse.vbs"),
            &vbs,
        );
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        write_if_different(
            &PathBuf::from(appdata)
                .join("Microsoft\\Windows\\Start Menu\\Programs\\Start Lan Mouse.vbs"),
            &vbs,
        );
    }
    false
}

/// Make sure a clickable "Start Lan Mouse" exists on Windows. It calls
/// `handoff ensure` hidden, so mouse and keyboard sharing start without a
/// console window. Safe to call on every ensure.
fn ensure_launcher() {
    let Some(exe) = mouse_daemon_exe() else {
        return;
    };
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_else(app_dir);
    let launcher = dir.join("Start Lan Mouse.vbs");
    let vbs = launcher_vbs(&exe);
    let changed = write_if_different(&launcher, &vbs);
    let marker = dir.join("launcher-installed.txt");
    let want = launcher.display().to_string();
    let have = fs::read_to_string(&marker).unwrap_or_default();
    if changed || have.trim() != want {
        if ensure_shortcuts(&launcher, &exe) {
            let _ = fs::write(&marker, &want);
        }
    }
}

/// Basic start: stop window handoff, clear Transfer mode, restart a fresh
/// mouse daemon only. Old config values cannot turn extras on.
pub fn start_basic(config: &crate::config::Config) -> Result<(), String> {
    let config_path = config.config_path().to_path_buf();
    crate::extras::clear();
    unregister_autostart();
    ensure_launcher();
    kill_processes_named(&["lan-mouse-handoff.exe"]);
    kill_processes_named(&["lan-mouse.exe", "lan-mouse-windows-x86_64.exe"]);
    wait_until(|| !mouse_listening(), Duration::from_secs(2));
    start_mouse_daemon(&config_path);
    if !wait_until(mouse_listening, Duration::from_secs(5)) {
        return Err("mouse daemon did not start".into());
    }
    log::info!("basic start: mouse daemon only, window handoff off");
    Ok(())
}

pub fn ensure(config: &crate::config::Config, cfg: &HandoffConfig) -> Result<(), String> {
    let config_path = config.config_path().to_path_buf();
    // Nothing starts at login. Remove any old Run entry and never add one.
    unregister_autostart();
    ensure_launcher();
    ensure_mouse_daemon(&config_path);
    if !crate::extras::handoff_allowed(config) {
        // Handoff is opt-in. Stop an old handoff daemon if one is still up.
        kill_processes_named(&["lan-mouse-handoff.exe"]);
        log::info!("window handoff is off; mouse daemon only");
        return Ok(());
    }
    start_handoff_daemon(&config_path, cfg)
}

/// Install this exe to `C:\Apps\Lan Mouse` (both names), stop the old
/// daemons, and start the new ones. Run it from the downloaded exe while the
/// old installed copy is still running; it can replace locked files only
/// after it stops those processes.
pub fn update(config: &crate::config::Config, from: Option<&Path>) -> Result<(), String> {
    let source = match from {
        Some(path) => path.to_path_buf(),
        None => crate::current_exe().map_err(|e| format!("current exe: {e}"))?,
    };
    if !source.is_file() {
        return Err(format!("new exe not found: {}", source.display()));
    }
    let source = fs::canonicalize(&source).unwrap_or(source);
    let dest_dir = Path::new(INSTALL_DIR);
    let dest_mouse = dest_dir.join("lan-mouse.exe");
    let dest_handoff = dest_dir.join("lan-mouse-handoff.exe");
    let source_is_installed = [&dest_mouse, &dest_handoff]
        .iter()
        .any(|dest| fs::canonicalize(dest).map(|p| p == source).unwrap_or(false));
    if source_is_installed {
        return Err("run the downloaded new exe for handoff update, not the installed copy".into());
    }

    let config_path = config.config_path().to_path_buf();
    let cfg = super::load_config(config);
    fs::create_dir_all(dest_dir).map_err(|e| format!("create {}: {e}", dest_dir.display()))?;

    log::info!("stopping old Lan Mouse daemons");
    kill_processes_named(&[
        "lan-mouse.exe",
        "lan-mouse-handoff.exe",
        "lan-mouse-windows-x86_64.exe",
    ]);
    wait_until(
        || !mouse_listening() && UdpSocket::bind(("0.0.0.0", cfg.offer_port)).is_ok(),
        Duration::from_secs(2),
    );

    for dest in [&dest_mouse, &dest_handoff] {
        fs::copy(&source, dest).map_err(|e| format!("copy to {}: {e}", dest.display()))?;
    }
    let source_bytes = fs::read(&source).map_err(|e| format!("read {}: {e}", source.display()))?;
    for dest in [&dest_mouse, &dest_handoff] {
        if fs::read(dest).map(|b| b != source_bytes).unwrap_or(true) {
            return Err(format!("copy verification failed for {}", dest.display()));
        }
    }
    let _ = fs::remove_file(marker_path(&config_path, MOUSE_MARKER));
    let _ = fs::remove_file(marker_path(&config_path, HANDOFF_MARKER));

    let out = Command::new(&dest_handoff)
        .arg("--config")
        .arg(&config_path)
        .arg("start")
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("start new Lan Mouse: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "start failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let mouse_up = wait_until(
        || {
            mouse_listening()
                && mouse_daemon_exe()
                    .map(|exe| marker_matches(&config_path, MOUSE_MARKER, &exe))
                    .unwrap_or(false)
        },
        Duration::from_secs(5),
    );
    if !mouse_up {
        return Err("new exe copied, but mouse daemon did not start".into());
    }
    println!("installed new Lan Mouse build in {}", dest_dir.display());
    println!("Mouse and keyboard sharing started. Window handoff and Transfer mode are off.");
    log::info!(
        "installed new Lan Mouse build in {} (basic start, handoff off)",
        dest_dir.display()
    );
    Ok(())
}

pub fn watch(
    cfg: &HandoffConfig,
    config_path: &std::path::Path,
    targets: Vec<HandoffTarget>,
    mouse_port: u16,
    idle_hours: u64,
) -> Result<(), String> {
    let summary: Vec<String> = targets
        .iter()
        .map(|t| format!("{} ({}) on {}", t.name, t.peer, t.edge))
        .collect();
    log::info!(
        "handoff watcher ready (window drag send is off on Windows): {}",
        summary.join(", ")
    );
    if targets.is_empty() {
        return Err("no handoff targets configured".into());
    }
    write_handoff_marker(config_path);
    ensure_mouse_daemon(config_path);
    let mut last_keep = Instant::now();
    let mut last_peer_seen = Instant::now();
    let mut last_idle_check = Instant::now();
    let idle_limit = (idle_hours > 0).then(|| Duration::from_secs(idle_hours.saturating_mul(3600)));
    loop {
        thread::sleep(Duration::from_millis(250));
        if last_keep.elapsed() >= Duration::from_secs(5) {
            last_keep = Instant::now();
            ensure_mouse_daemon(config_path);
        }
        if last_idle_check.elapsed() >= super::IDLE_CHECK {
            last_idle_check = Instant::now();
            if super::peer_contact(&targets, cfg.offer_port, mouse_port) {
                last_peer_seen = Instant::now();
            } else if idle_limit.is_some_and(|limit| last_peer_seen.elapsed() >= limit) {
                log::warn!("no peer detected for {idle_hours} hour(s); shutting Lan Mouse off");
                crate::extras::clear();
                kill_processes_named(&["lan-mouse.exe", "lan-mouse-windows-x86_64.exe"]);
                return Ok(());
            }
        }
    }
}
