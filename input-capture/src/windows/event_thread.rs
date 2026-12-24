use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ptr::addr_of_mut;

use std::default::Default;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::mpsc::{Sender, UnboundedSender};
use windows::Win32::Foundation::{FALSE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICEW, ENUM_CURRENT_SETTINGS,
    EnumDisplayDevicesW, EnumDisplaySettingsW,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::core::{PCWSTR, w};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_F1, VK_F2, VK_F3, VK_F4, VK_LBUTTON, VK_LWIN, VK_MENU,
    VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DispatchMessageW, EDD_GET_DEVICE_INTERFACE_NAME, GetCursorPos,
    GetMessageW, HOOKPROC, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, LLMHF_INJECTED, MSG,
    MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, RegisterClassW, SetCursorPos,
    SetWindowsHookExW, TranslateMessage, WH_KEYBOARD_LL, WH_MOUSE_LL, WINDOW_STYLE,
    WM_DISPLAYCHANGE, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_USER, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSW, WNDPROC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, SetTimer, UnhookWindowsHookEx, WM_TIMER,
};

use input_event::{
    BTN_BACK, BTN_FORWARD, BTN_LEFT, BTN_MIDDLE, BTN_RIGHT, Event, KeyboardEvent, PointerEvent,
    scancode::{self, Linux},
};

use super::{CaptureEvent, Position, display_util};

pub(crate) struct EventThread {
    request_buffer: Arc<Mutex<Vec<ClientUpdate>>>,
    thread: Option<thread::JoinHandle<()>>,
    thread_id: u32,
}

impl EventThread {
    pub(crate) fn new(
        event_tx: Sender<(Position, CaptureEvent)>,
        release_tx: UnboundedSender<Position>,
    ) -> Self {
        let request_buffer = Default::default();
        let (thread, thread_id) = start(event_tx, release_tx, Arc::clone(&request_buffer));
        Self {
            request_buffer,
            thread: Some(thread),
            thread_id,
        }
    }

    pub(crate) fn release_capture(&self) {
        self.signal(RequestType::Release);
    }

    pub(crate) fn create(&self, pos: Position) {
        self.client_update(ClientUpdate::Create(pos));
    }

    pub(crate) fn destroy(&self, pos: Position) {
        self.client_update(ClientUpdate::Destroy(pos));
    }

    /// Start control of a client without moving to the screen edge.
    pub(crate) fn start_capture(&self, pos: Position) {
        self.client_update(ClientUpdate::Start(pos));
    }

    fn exit(&self) {
        self.signal(RequestType::Exit);
    }

    fn client_update(&self, request: ClientUpdate) {
        {
            let mut requests = self.request_buffer.lock().unwrap();
            requests.push(request);
        }
        self.signal(RequestType::ClientUpdate);
    }

    fn signal(&self, event_type: RequestType) {
        let id = self.thread_id;
        if let Err(e) =
            unsafe { PostThreadMessageW(id, WM_USER, WPARAM(event_type as usize), LPARAM(0)) }
        {
            // Never panic the daemon if the hook thread has already exited.
            log::warn!("post message to input thread failed: {e}");
        }
    }
}

impl Drop for EventThread {
    fn drop(&mut self) {
        self.exit();
        let _ = self.thread.take().expect("thread").join();
    }
}

enum RequestType {
    ClientUpdate = 0,
    Release = 1,
    Exit = 2,
}

enum ClientUpdate {
    Create(Position),
    Destroy(Position),
    Start(Position),
}

fn try_send_event(
    pos: Position,
    event: CaptureEvent,
) -> Result<(), TrySendError<(Position, CaptureEvent)>> {
    EVENT_TX.with_borrow_mut(|tx| tx.as_mut().unwrap().try_send((pos, event)))
}

/// Local F1 listener installed by the Lan Mouse daemon. It runs on the
/// low-level keyboard hook thread, so it works even while Lan Mouse captures
/// input for the other PC. The callback must only hand off work (for example
/// with a channel), because the hook runs on every key event.
type F1Listener = Box<dyn Fn(bool) + Send + Sync>;
static F1_LISTENER: Mutex<Option<F1Listener>> = Mutex::new(None);

pub(super) fn set_f1_listener(listener: Option<F1Listener>) {
    if let Ok(mut slot) = F1_LISTENER.lock() {
        *slot = listener;
    }
}

/// Local Super+Alt+F2 listener installed by the Windows daemon. Runs on the
/// keyboard hook thread, so it only hands off to a channel.
type SwitchListener = Box<dyn Fn(&'static str) + Send + Sync>;
static SWITCH_LISTENER: Mutex<Option<SwitchListener>> = Mutex::new(None);
static LAST_SWITCH: Mutex<Option<std::time::Instant>> = Mutex::new(None);

pub(super) fn set_switch_listener(listener: Option<SwitchListener>) {
    if let Ok(mut slot) = SWITCH_LISTENER.lock() {
        *slot = listener;
    }
}

thread_local! {
    /// all configured clients
    static CLIENTS: RefCell<HashSet<Position>> = RefCell::new(HashSet::new());
    /// currently active client
    static ACTIVE_CLIENT: Cell<Option<Position>> = const { Cell::new(None) };
    /// input event channel
    static EVENT_TX: RefCell<Option<Sender<(Position, CaptureEvent)>>> = const { RefCell::new(None) };
    /// position of barrier entry, also the last reported cursor position
    static ENTRY_POINT: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    /// Cursor position set by the edge recenter, so the move it causes is
    /// swallowed instead of being sent as pointer motion.
    static RECENTER_TARGET: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    /// previous mouse position
    static PREV_POS: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    /// displays and generation counter
    static DISPLAYS: RefCell<(Vec<RECT>, i32)> = const { RefCell::new((Vec::new(), 0)) };
    /// modifier bits held while a capture is active, for the rescue hotkey
    static RESCUE_MODS: Cell<u32> = const { Cell::new(0) };
    /// Linux keycodes whose key-down was sent to the other PC in this capture.
    /// A key-up for anything else belongs to the local PC: its key-down was
    /// delivered before capture began and must not be swallowed.
    static FORWARDED_DOWN: RefCell<HashSet<u32>> = RefCell::new(HashSet::new());
    /// wakes the daemon so it can release the peer and send Leave/key-ups
    static RELEASE_TX: RefCell<Option<UnboundedSender<Position>>> = const { RefCell::new(None) };
}

/// Ctrl+Shift+Alt+Super on the Windows keyboard releases a stuck capture even
/// when the link to the other PC is down.
fn rescue_mod_bit(key: u32) -> Option<u32> {
    match key {
        29 | 97 => Some(1 << 0),   // Left/Right Ctrl
        42 | 54 => Some(1 << 1),   // Left/Right Shift
        56 | 100 => Some(1 << 2),  // Left/Right Alt
        125 | 126 => Some(1 << 3), // Left/Right Meta (Win)
        _ => None,
    }
}

fn key_held(vk: i32) -> bool {
    // SAFETY: plain query, no pointers
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

fn left_button_held() -> bool {
    key_held(VK_LBUTTON.0 as i32)
}

fn cursor_pos() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    // SAFETY: plain output point
    unsafe { GetCursorPos(&mut pt).ok()? };
    Some((pt.x, pt.y))
}

fn modifiers_held() -> bool {
    key_held(VK_CONTROL.0 as i32)
        || key_held(VK_SHIFT.0 as i32)
        || key_held(VK_MENU.0 as i32)
        || key_held(VK_LWIN.0 as i32)
        || key_held(VK_RWIN.0 as i32)
}

/// Stop swallowing input and clear per-capture key state. With `notify`, the
/// daemon is asked to release the peer and send Leave even if the link or
/// event queue is failing.
fn clear_active_client(notify: bool) {
    let active = ACTIVE_CLIENT.take();
    FORWARDED_DOWN.with_borrow_mut(|keys| keys.clear());
    RESCUE_MODS.set(0);
    if notify {
        if let Some(pos) = active {
            RELEASE_TX.with_borrow(|tx| {
                if let Some(tx) = tx.as_ref() {
                    let _ = tx.send(pos);
                }
            });
        }
    }
}

fn get_msg() -> Option<MSG> {
    unsafe {
        let mut msg = std::mem::zeroed();
        let ret = GetMessageW(addr_of_mut!(msg), None, 0, 0);
        match ret.0 {
            0 => None,
            x if x > 0 => Some(msg),
            _ => panic!("error in GetMessageW"),
        }
    }
}

fn start(
    event_tx: Sender<(Position, CaptureEvent)>,
    release_tx: UnboundedSender<Position>,
    request_buffer: Arc<Mutex<Vec<ClientUpdate>>>,
) -> (thread::JoinHandle<()>, u32) {
    /* condition variable to wait for thead id */
    let thread_id = Arc::new((Condvar::new(), Mutex::new(None)));
    let thread_id_ = Arc::clone(&thread_id);

    let msg_thread =
        thread::spawn(|| start_routine(thread_id_, event_tx, release_tx, request_buffer));

    /* wait for thread to set its id */
    let (cond, thread_id) = &*thread_id;
    let mut thread_id = thread_id.lock().unwrap();
    while (*thread_id).is_none() {
        thread_id = cond.wait(thread_id).expect("channel closed");
    }
    (msg_thread, thread_id.expect("thread id"))
}

fn start_routine(
    ready: Arc<(Condvar, Mutex<Option<u32>>)>,
    event_tx: Sender<(Position, CaptureEvent)>,
    release_tx: UnboundedSender<Position>,
    request_buffer: Arc<Mutex<Vec<ClientUpdate>>>,
) {
    EVENT_TX.replace(Some(event_tx));
    RELEASE_TX.replace(Some(release_tx));

    /* force creation of the message queue before publishing the thread id,
     * otherwise early PostThreadMessageW calls fail with ERROR_INVALID_THREAD_ID */
    unsafe {
        let mut msg = std::mem::zeroed();
        let _ = PeekMessageW(addr_of_mut!(msg), None, WM_USER, WM_USER, PM_NOREMOVE);
    }

    /* communicate thread id */
    {
        let (cnd, mtx) = &*ready;
        let mut ready = mtx.lock().unwrap();
        *ready = Some(unsafe { GetCurrentThreadId() });
        cnd.notify_one();
    }

    let mouse_proc: HOOKPROC = Some(mouse_proc);
    let kybrd_proc: HOOKPROC = Some(kybrd_proc);
    let window_proc: WNDPROC = Some(window_proc);

    // hooks only see input on the desktop this thread is attached to, so
    // attach to the current input desktop first (see `desktop`)
    desktop::follow();

    /* register hooks */
    let mut hooks = unsafe {
        (
            SetWindowsHookExW(WH_MOUSE_LL, mouse_proc, None, 0).unwrap(),
            SetWindowsHookExW(WH_KEYBOARD_LL, kybrd_proc, None, 0).unwrap(),
        )
    };

    let instance = unsafe { GetModuleHandleW(None).unwrap() };
    let instance = instance.into();
    let window_class: WNDCLASSW = WNDCLASSW {
        lpfnWndProc: window_proc,
        hInstance: instance,
        lpszClassName: w!("lan-mouse-message-window-class"),
        ..Default::default()
    };

    static WINDOW_CLASS_REGISTERED: AtomicBool = AtomicBool::new(false);
    if WINDOW_CLASS_REGISTERED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        /* register window class if not yet done so */
        unsafe {
            let ret = RegisterClassW(&window_class);
            if ret == 0 {
                panic!("RegisterClassW");
            }
        }
    }

    /* window is used ro receive WM_DISPLAYCHANGE messages */
    let create_window = || unsafe {
        CreateWindowExW(
            Default::default(),
            w!("lan-mouse-message-window-class"),
            w!("lan-mouse-msg-window"),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
        .expect("CreateWindowExW")
    };
    let mut window = create_window();

    // check once a second whether input moved to another desktop
    // (UAC prompt, sign-in screen)
    unsafe {
        SetTimer(None, 0, 1000, None);
    }

    /* run message loop */
    while let Some(msg) = get_msg() {
        if msg.hwnd.0.is_null() && msg.message == WM_TIMER {
            if desktop::changed() {
                // a thread with hooks or windows can't switch desktops
                unsafe {
                    let _ = UnhookWindowsHookEx(hooks.0);
                    let _ = UnhookWindowsHookEx(hooks.1);
                    let _ = DestroyWindow(window);
                }
                desktop::follow();
                hooks = unsafe {
                    (
                        SetWindowsHookExW(WH_MOUSE_LL, mouse_proc, None, 0).unwrap(),
                        SetWindowsHookExW(WH_KEYBOARD_LL, kybrd_proc, None, 0).unwrap(),
                    )
                };
                window = create_window();
            }
            continue;
        }
        // mouse / keybrd proc do not actually return a message
        if msg.hwnd.0.is_null() && msg.message == WM_USER {
            /* messages sent via PostThreadMessage */
            match msg.wParam.0 {
                x if x == RequestType::Exit as usize => break,
                x if x == RequestType::Release as usize => {
                    clear_active_client(false);
                }
                x if x == RequestType::ClientUpdate as usize => {
                    let requests = {
                        let mut res = vec![];
                        let mut requests = request_buffer.lock().unwrap();
                        for request in requests.drain(..) {
                            res.push(request);
                        }
                        res
                    };

                    for request in requests {
                        update_clients(request)
                    }
                }
                _ => {}
            }
        } else {
            /* other messages for window_procs */
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

/// The desktop that receives input changes for the UAC prompt and the
/// sign-in / lock screen ("Winlogon"). Following it needs a SYSTEM process,
/// i.e. Lan Mouse started by its Windows service.
mod desktop {
    use std::cell::RefCell;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::StationsAndDesktops::{
        CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, GetUserObjectInformationW,
        HDESK, OpenInputDesktop, SetThreadDesktop, UOI_NAME,
    };

    thread_local! {
        static CURRENT: RefCell<Option<(HDESK, String)>> = const { RefCell::new(None) };
    }

    fn open_input() -> Option<(HDESK, String)> {
        // GENERIC_ALL
        let access = DESKTOP_ACCESS_FLAGS(0x1000_0000);
        let desk = unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, access) }.ok()?;
        let mut buf = [0u16; 128];
        let mut needed = 0u32;
        let ok = unsafe {
            GetUserObjectInformationW(
                HANDLE(desk.0),
                UOI_NAME,
                Some(buf.as_mut_ptr().cast()),
                (buf.len() * 2) as u32,
                Some(&mut needed),
            )
        };
        if ok.is_err() {
            unsafe {
                let _ = CloseDesktop(desk);
            }
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some((desk, String::from_utf16_lossy(&buf[..end])))
    }

    /// Whether the input desktop differs from ours.
    pub(super) fn changed() -> bool {
        let Some((desk, name)) = open_input() else {
            return false;
        };
        unsafe {
            let _ = CloseDesktop(desk);
        }
        CURRENT.with_borrow(|c| c.as_ref().is_some_and(|(_, n)| *n != name))
    }

    /// Attach this thread (which must have no hooks or windows) to the
    /// input desktop.
    pub(super) fn follow() {
        let Some((desk, name)) = open_input() else {
            return;
        };
        match unsafe { SetThreadDesktop(desk) } {
            Ok(()) => {
                log::info!("capturing input on the \"{name}\" desktop");
                if let Some((old, _)) = CURRENT.replace(Some((desk, name))) {
                    unsafe {
                        let _ = CloseDesktop(old);
                    }
                }
            }
            Err(e) => {
                log::debug!("can't switch to the \"{name}\" desktop: {e}");
                unsafe {
                    let _ = CloseDesktop(desk);
                }
            }
        }
    }
}

fn check_client_activation(wparam: WPARAM, lparam: LPARAM) -> bool {
    if wparam.0 != WM_MOUSEMOVE as usize {
        return ACTIVE_CLIENT.get().is_some();
    }
    let mouse_low_level: MSLLHOOKSTRUCT = unsafe { *(lparam.0 as *const MSLLHOOKSTRUCT) };
    let curr_pos = (mouse_low_level.pt.x, mouse_low_level.pt.y);
    let prev_pos = PREV_POS.get().unwrap_or(curr_pos);
    PREV_POS.replace(Some(curr_pos));

    /* next event is the first actual event */
    let ret = ACTIVE_CLIENT.get().is_some();

    /* client already active, no need to check */
    if ACTIVE_CLIENT.get().is_some() {
        return ret;
    }

    // A drag (left button held) or a keyboard shortcut (modifier held) must
    // stay on this PC. Crossing now would swallow the matching key-up locally
    // (leaving Ctrl held) and break window drags. Release, move again.
    if left_button_held() || modifiers_held() {
        // Keep the saved entry point inside the screen. Then releasing Ctrl
        // and pushing toward the edge crosses right away.
        if let Some(pos) = cursor_pos() {
            PREV_POS.replace(Some(pos));
        }
        return false;
    }

    /* check if a client was activated */
    let entered = DISPLAYS.with_borrow_mut(|(displays, generation)| {
        update_display_regions(displays, generation);
        display_util::entered_barrier(prev_pos, curr_pos, displays)
    });

    let Some(pos) = entered else {
        return ret;
    };

    /* check if a client is registered for the barrier */
    if !CLIENTS.with_borrow(|clients| clients.contains(&pos)) {
        return ret;
    }

    /* update active client and entry point */
    ACTIVE_CLIENT.replace(Some(pos));
    let entry_point = DISPLAYS.with_borrow(|(displays, _)| {
        display_util::clamp_to_display_bounds(displays, prev_pos, curr_pos)
    });
    ENTRY_POINT.replace(entry_point);

    /* notify main thread */
    log::debug!("ENTERED @ {prev_pos:?} -> {curr_pos:?}");
    let active = ACTIVE_CLIENT.get().expect("active client");
    // Never block inside a low-level hook: Windows runs it synchronously
    // for every input event, including the ones Lan Mouse itself injects
    // with SendInput on the main thread. Blocking here while the main
    // thread is busy deadlocks both until the hook times out (seconds per
    // event). If the queue is full, cancel this entry; the next crossing
    // tries again.
    if let Err(e) = try_send_event(active, CaptureEvent::Begin) {
        log::warn!("capture busy, not entering {active}: {e}");
        clear_active_client(false);
        return false;
    }

    ret
}

/// Keep the hardware cursor away from the very edge of the desktop while it
/// is captured. Windows cannot move the hidden cursor past the screen edge,
/// so without this the pointer on the other PC stops when the cursor reaches
/// the edge. Recenter it on its current monitor when it gets close.
fn recenter_near_edge() {
    const EDGE_MARGIN: i32 = 8;
    let Some((x, y)) = cursor_pos() else {
        return;
    };
    let (target, bounds) = DISPLAYS.with_borrow_mut(|(displays, generation)| {
        update_display_regions(displays, generation);
        if displays.is_empty() {
            return (None, None);
        }
        let min_x = displays.iter().map(|d| d.left).min().unwrap_or(0);
        let min_y = displays.iter().map(|d| d.top).min().unwrap_or(0);
        let max_x = displays.iter().map(|d| d.right).max().unwrap_or(0);
        let max_y = displays.iter().map(|d| d.bottom).max().unwrap_or(0);
        let near = x <= min_x + EDGE_MARGIN
            || x >= max_x - 1 - EDGE_MARGIN
            || y <= min_y + EDGE_MARGIN
            || y >= max_y - 1 - EDGE_MARGIN;
        if !near {
            return (None, None);
        }
        let display = displays
            .iter()
            .find(|d| x >= d.left && x < d.right && y >= d.top && y < d.bottom)
            .or_else(|| displays.first());
        let target = display.map(|d| ((d.left + d.right) / 2, (d.top + d.bottom) / 2));
        (target, Some((min_x, min_y, max_x, max_y)))
    });
    let _ = bounds;
    let Some((cx, cy)) = target else {
        return;
    };
    RECENTER_TARGET.set(Some((cx, cy)));
    // SAFETY: plain cursor move; failure only leaves the cursor where it was.
    if unsafe { SetCursorPos(cx, cy) }.is_err() {
        RECENTER_TARGET.set(None);
        return;
    }
    ENTRY_POINT.replace((cx, cy));
    if let Some((px, py)) = cursor_pos() {
        PREV_POS.replace(Some((px, py)));
    }
}

unsafe extern "system" fn mouse_proc(ncode: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Ignore input this PC injected for the other PC. Without this, injected
    // pointer motion can hit a screen edge and grab control back or bounce.
    if ncode >= 0 {
        let mouse = unsafe { *(lparam.0 as *const MSLLHOOKSTRUCT) };
        if mouse.flags & LLMHF_INJECTED as u32 != 0 {
            return CallNextHookEx(None, ncode, wparam, lparam);
        }
        // Swallow the move caused by recenter_near_edge.
        if wparam.0 == WM_MOUSEMOVE as usize {
            if let Some(target) = RECENTER_TARGET.get() {
                if (mouse.pt.x, mouse.pt.y) == target {
                    RECENTER_TARGET.set(None);
                    PREV_POS.replace(Some(target));
                    return LRESULT(1);
                }
            }
        }
    }

    let active = check_client_activation(wparam, lparam);

    /* no client was active */
    if !active {
        return CallNextHookEx(None, ncode, wparam, lparam);
    }

    /* get active client if any */
    let Some(pos) = ACTIVE_CLIENT.get() else {
        return LRESULT(1);
    };

    if wparam.0 == WM_MOUSEMOVE as usize {
        recenter_near_edge();
    }

    /* convert to lan-mouse event */
    let Some(pointer_event) = to_mouse_event(wparam, lparam) else {
        return LRESULT(1);
    };

    /* notify mainthread (drop events if sending too fast) */
    if let Err(e) = try_send_event(pos, CaptureEvent::Input(Event::Pointer(pointer_event))) {
        // If the capture task cannot take events (closed or full queue),
        // release Windows input instead of swallowing it forever, and ask the
        // daemon to release the peer too.
        log::warn!("input queue unavailable ({e}); releasing Windows capture");
        clear_active_client(true);
        return CallNextHookEx(None, ncode, wparam, lparam);
    }

    /* don't pass event to applications */
    LRESULT(1)
}

unsafe extern "system" fn kybrd_proc(ncode: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Super+Alt+F1/F2/F3 switch to the mapped PC (default F1 pon, F2 chicken,
    // F3 stephen) and Super+Alt+F4 locks or unlocks the mouse on this PC.
    // Works before capture and while this PC controls the other PC. Injected
    // keys from the other PC are ignored, so a game on this PC does not
    // trigger it while the other PC controls this one.
    if ncode >= 0 {
        let kb: KBDLLHOOKSTRUCT = unsafe { *(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let slot = match kb.vkCode {
            v if v == VK_F1.0 as u32 => Some("f1"),
            v if v == VK_F2.0 as u32 => Some("f2"),
            v if v == VK_F3.0 as u32 => Some("f3"),
            v if v == VK_F4.0 as u32 => Some("f4"),
            _ => None,
        };
        if let Some(slot) = slot {
            if !kb.flags.contains(LLKHF_INJECTED) {
                let down = wparam.0 == WM_KEYDOWN as usize || wparam.0 == WM_SYSKEYDOWN as usize;
                if down
                    && (key_held(VK_LWIN.0 as i32) || key_held(VK_RWIN.0 as i32))
                    && key_held(VK_MENU.0 as i32)
                {
                    let fire = LAST_SWITCH
                        .lock()
                        .ok()
                        .map(|mut last| {
                            let fire = last.is_none_or(|t| {
                                t.elapsed() >= std::time::Duration::from_millis(350)
                            });
                            if fire {
                                *last = Some(std::time::Instant::now());
                            }
                            fire
                        })
                        .unwrap_or(false);
                    if fire {
                        if let Ok(slot_guard) = SWITCH_LISTENER.lock() {
                            if let Some(listener) = slot_guard.as_ref() {
                                listener(slot);
                            }
                        }
                    }
                    return LRESULT(1);
                }
            }
        }
        // F1 is the Lan Mouse hotkey. Handle it before input capture so it also
        // works while this PC is sending input to the other PC, and so the game or
        // app does not also receive F1. Injected keys from the other PC are ignored.
        if kb.vkCode == VK_F1.0 as u32 && !kb.flags.contains(LLKHF_INJECTED) {
            let down = wparam.0 == WM_KEYDOWN as usize || wparam.0 == WM_SYSKEYDOWN as usize;
            let up = wparam.0 == WM_KEYUP as usize || wparam.0 == WM_SYSKEYUP as usize;
            if down || up {
                if let Ok(slot) = F1_LISTENER.lock() {
                    if let Some(listener) = slot.as_ref() {
                        listener(down);
                        return LRESULT(1);
                    }
                }
            }
        }
    }

    /* get active client if any */
    let Some(client) = ACTIVE_CLIENT.get() else {
        return CallNextHookEx(None, ncode, wparam, lparam);
    };

    /* convert to key event */
    let Some(key_event) = to_key_event(wparam, lparam) else {
        return LRESULT(1);
    };

    // Rescue hotkey: Ctrl+Shift+Alt+Super frees Windows input even when the
    // link to the other PC is down. Also tell the daemon so the other PC gets
    // key-up events and Leave.
    if let KeyboardEvent::Key { key, state, .. } = key_event {
        if let Some(bit) = rescue_mod_bit(key) {
            let held = RESCUE_MODS.get();
            let next = if state != 0 { held | bit } else { held & !bit };
            RESCUE_MODS.set(next);
            if state != 0 && next == 0b1111 {
                log::warn!("rescue hotkey: releasing Windows input capture");
                clear_active_client(true);
                return CallNextHookEx(None, ncode, wparam, lparam);
            }
        }
    }

    // Only swallow a key-up whose key-down we sent to the other PC. If the key
    // was already down before capture began (for example Ctrl held for a drag),
    // pass its key-up to Windows so the local app does not keep the key held.
    if let KeyboardEvent::Key { key, state, .. } = key_event {
        if state != 0 {
            FORWARDED_DOWN.with_borrow_mut(|keys| {
                keys.insert(key);
            });
        } else if !FORWARDED_DOWN.with_borrow_mut(|keys| keys.remove(&key)) {
            return CallNextHookEx(None, ncode, wparam, lparam);
        }
    }

    if let Err(e) = try_send_event(client, CaptureEvent::Input(Event::Keyboard(key_event))) {
        log::warn!("input queue unavailable ({e}); releasing Windows capture");
        clear_active_client(true);
        return CallNextHookEx(None, ncode, wparam, lparam);
    }

    /* don't pass event to applications */
    LRESULT(1)
}

unsafe extern "system" fn window_proc(
    _hwnd: HWND,
    uint: u32,
    _wparam: WPARAM,
    _lparam: LPARAM,
) -> LRESULT {
    if uint == WM_DISPLAYCHANGE {
        log::debug!("display resolution changed");
        DISPLAY_RESOLUTION_GENERATION.fetch_add(1, Ordering::Release);
    }
    LRESULT(1)
}

static DISPLAY_RESOLUTION_GENERATION: AtomicI32 = AtomicI32::new(1);

fn update_display_regions(displays: &mut Vec<RECT>, generation: &mut i32) {
    let global_generation = DISPLAY_RESOLUTION_GENERATION.load(Ordering::Acquire);
    if *generation != global_generation {
        enumerate_displays(displays);
        log::debug!("displays: {displays:?}");
        *generation = global_generation;
    }
}

fn enumerate_displays(display_rects: &mut Vec<RECT>) {
    display_rects.clear();
    unsafe {
        let mut devices = vec![];
        for i in 0.. {
            let mut device: DISPLAY_DEVICEW = std::mem::zeroed();
            device.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
            let ret = EnumDisplayDevicesW(None, i, &mut device, EDD_GET_DEVICE_INTERFACE_NAME);
            if ret == FALSE {
                break;
            }
            if device
                .StateFlags
                .contains(DISPLAY_DEVICE_ATTACHED_TO_DESKTOP)
            {
                devices.push(device.DeviceName);
            }
        }
        for device in devices {
            let mut dev_mode: DEVMODEW = std::mem::zeroed();
            dev_mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            let ret = EnumDisplaySettingsW(
                PCWSTR::from_raw(&device as *const _),
                ENUM_CURRENT_SETTINGS,
                &mut dev_mode,
            );
            if ret == FALSE {
                log::warn!("no display mode");
            }

            let pos = dev_mode.Anonymous1.Anonymous2.dmPosition;
            let (x, y) = (pos.x, pos.y);
            let (width, height) = (dev_mode.dmPelsWidth, dev_mode.dmPelsHeight);

            display_rects.push(RECT {
                left: x,
                right: x + width as i32,
                top: y,
                bottom: y + height as i32,
            });
        }
    }
}

fn update_clients(request: ClientUpdate) {
    match request {
        ClientUpdate::Create(pos) => {
            CLIENTS.with_borrow_mut(|clients| clients.insert(pos));
        }
        ClientUpdate::Destroy(pos) => {
            if ACTIVE_CLIENT.get() == Some(pos) {
                clear_active_client(false);
            }
            CLIENTS.with_borrow_mut(|clients| clients.remove(&pos));
        }
        ClientUpdate::Start(pos) => {
            if !CLIENTS.with_borrow(|clients| clients.contains(&pos)) {
                return;
            }
            if ACTIVE_CLIENT.get() != Some(pos) {
                clear_active_client(false);
                let entry_point = cursor_pos().unwrap_or((0, 0));
                PREV_POS.replace(Some(entry_point));
                ENTRY_POINT.replace(entry_point);
                ACTIVE_CLIENT.replace(Some(pos));
            }
            if let Err(e) = try_send_event(pos, CaptureEvent::Begin) {
                log::warn!("quick switch: capture busy ({e})");
                clear_active_client(false);
            }
        }
    }
}

fn to_key_event(wparam: WPARAM, lparam: LPARAM) -> Option<KeyboardEvent> {
    let kybrdllhookstruct: KBDLLHOOKSTRUCT = unsafe { *(lparam.0 as *const KBDLLHOOKSTRUCT) };
    let mut scan_code = kybrdllhookstruct.scanCode;
    log::trace!("scan_code: {scan_code}");
    if kybrdllhookstruct.flags.contains(LLKHF_EXTENDED) {
        scan_code |= 0xE000;
    }
    let Ok(win_scan_code) = scancode::Windows::try_from(scan_code) else {
        log::warn!("failed to translate to windows scancode: {scan_code}");
        return None;
    };
    log::trace!("windows_scan: {win_scan_code:?}");
    let Ok(linux_scan_code): Result<Linux, ()> = win_scan_code.try_into() else {
        log::warn!("failed to translate into linux scancode: {win_scan_code:?}");
        return None;
    };
    log::trace!("windows_scan: {linux_scan_code:?}");
    let scan_code = linux_scan_code as u32;
    match wparam {
        WPARAM(p) if p == WM_KEYDOWN as usize => Some(KeyboardEvent::Key {
            time: 0,
            key: scan_code,
            state: 1,
        }),
        WPARAM(p) if p == WM_KEYUP as usize => Some(KeyboardEvent::Key {
            time: 0,
            key: scan_code,
            state: 0,
        }),
        WPARAM(p) if p == WM_SYSKEYDOWN as usize => Some(KeyboardEvent::Key {
            time: 0,
            key: scan_code,
            state: 1,
        }),
        WPARAM(p) if p == WM_SYSKEYUP as usize => Some(KeyboardEvent::Key {
            time: 0,
            key: scan_code,
            state: 0,
        }),
        _ => None,
    }
}

fn to_mouse_event(wparam: WPARAM, lparam: LPARAM) -> Option<PointerEvent> {
    let mouse_low_level: MSLLHOOKSTRUCT = unsafe { *(lparam.0 as *const MSLLHOOKSTRUCT) };
    match wparam {
        WPARAM(p) if p == WM_LBUTTONDOWN as usize => Some(PointerEvent::Button {
            time: 0,
            button: BTN_LEFT,
            state: 1,
        }),
        WPARAM(p) if p == WM_MBUTTONDOWN as usize => Some(PointerEvent::Button {
            time: 0,
            button: BTN_MIDDLE,
            state: 1,
        }),
        WPARAM(p) if p == WM_RBUTTONDOWN as usize => Some(PointerEvent::Button {
            time: 0,
            button: BTN_RIGHT,
            state: 1,
        }),
        WPARAM(p) if p == WM_LBUTTONUP as usize => Some(PointerEvent::Button {
            time: 0,
            button: BTN_LEFT,
            state: 0,
        }),
        WPARAM(p) if p == WM_MBUTTONUP as usize => Some(PointerEvent::Button {
            time: 0,
            button: BTN_MIDDLE,
            state: 0,
        }),
        WPARAM(p) if p == WM_RBUTTONUP as usize => Some(PointerEvent::Button {
            time: 0,
            button: BTN_RIGHT,
            state: 0,
        }),
        WPARAM(p) if p == WM_MOUSEMOVE as usize => {
            let (x, y) = (mouse_low_level.pt.x, mouse_low_level.pt.y);
            // Send only the movement since the last event. ENTRY_POINT is
            // reset to the entry point when capture starts, so it doubles as
            // the last reported cursor position here.
            let (ex, ey) = ENTRY_POINT.get();
            ENTRY_POINT.replace((x, y));
            let (dx, dy) = ((x - ex) as f64, (y - ey) as f64);
            Some(PointerEvent::Motion { time: 0, dx, dy })
        }
        WPARAM(p) if p == WM_MOUSEWHEEL as usize => Some(PointerEvent::AxisDiscrete120 {
            axis: 0,
            value: -(mouse_low_level.mouseData as i32 >> 16),
        }),
        WPARAM(p) if p == WM_XBUTTONDOWN as usize || p == WM_XBUTTONUP as usize => {
            let hb = mouse_low_level.mouseData >> 16;
            let button = match hb {
                1 => BTN_BACK,
                2 => BTN_FORWARD,
                _ => {
                    log::warn!("unknown mouse button");
                    return None;
                }
            };
            Some(PointerEvent::Button {
                time: 0,
                button,
                state: if p == WM_XBUTTONDOWN as usize { 1 } else { 0 },
            })
        }
        WPARAM(p) if p == WM_MOUSEHWHEEL as usize => Some(PointerEvent::AxisDiscrete120 {
            axis: 1, // Horizontal
            value: mouse_low_level.mouseData as i32 >> 16,
        }),
        w => {
            log::warn!("unknown mouse event: {w:?}");
            None
        }
    }
}
