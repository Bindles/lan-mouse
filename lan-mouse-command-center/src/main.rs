//! Lan Mouse Command Center: one lightweight window for the whole desk.
//!
//! It shows this PC, paired PCs, phones and other devices on the LAN in one
//! list, can scan, ping, repair, install, update and send a note to the
//! linked PCs together, and has a local command runner. Phone rows have a
//! Find button for the phone's built-in ring/GPS service; the Phone page
//! dialog shows the link and QR code for sending prompts from a phone to the
//! default agent. It calls the existing `lan-mouse` commands and reads the
//! local report from `lan-mouse-center`; the daemon holds the phone page.

mod model;

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!(
        "The Lan Mouse Command Center window runs on Linux. Use `lan-mouse center` on this PC."
    );
}

#[cfg(target_os = "linux")]
fn main() {
    linux_ui::run();
}

#[cfg(target_os = "linux")]
mod linux_ui {
    use std::{
        cell::{Cell, RefCell},
        path::PathBuf,
        process::{Command, Stdio},
        rc::Rc,
        sync::{Arc, Mutex, mpsc},
        time::{Duration, Instant},
    };

    use gtk::prelude::*;
    use gtk::{gdk, glib};
    use lan_mouse_center::{CenterReport, format_bytes, format_duration};

    use crate::model::*;

    const CSS: &str = "
window { background-color: #0e1116; color: #e6e8eb; }
label { color: #e6e8eb; }
.title-xl { font-size: 26px; font-weight: bold; }
.card-title { font-size: 17px; font-weight: bold; }
.subtitle { font-size: 12px; color: #8b93a1; }
.muted { font-size: 12px; color: #8b93a1; }
.activity { font-size: 13px; color: #a9b2c3; }
.card { background-color: #171b22; border: 1px solid #232a36; border-radius: 12px; padding: 16px; }
.row { background-color: #12161d; border: 1px solid #1f2530; border-radius: 8px; padding: 10px 12px; }
.row-title { font-size: 14px; font-weight: bold; }
.tag { font-size: 10px; font-weight: bold; color: #60a5fa; background-color: #142033; border-radius: 999px; padding: 2px 8px; }
.badge { font-size: 11px; font-weight: bold; border-radius: 999px; padding: 2px 9px; }
.b-good { background-color: #12301f; color: #3ddc84; }
.b-info { background-color: #142033; color: #60a5fa; }
.b-muted { background-color: #202531; color: #8b93a1; }
.b-warn { background-color: #3a2f12; color: #fbbf24; }
.b-bad { background-color: #3a1d1d; color: #f87171; }
.pill { font-size: 12px; font-weight: bold; border-radius: 999px; padding: 5px 12px; }
.pill-on { background-color: #12301f; color: #3ddc84; }
.pill-warn { background-color: #3a2f12; color: #fbbf24; }
.pill-off { background-color: #3a1d1d; color: #f87171; }
button { background-image: none; background-color: #202531; border: 1px solid #2c3340; border-radius: 6px; padding: 6px 12px; color: #e6e8eb; box-shadow: none; text-shadow: none; min-height: 0; }
button:hover { background-color: #2b3344; }
button:disabled { opacity: 0.45; }
button.primary { background-color: #2563eb; border-color: #3b82f6; color: #ffffff; font-weight: bold; }
button.primary:hover { background-color: #1d4ed8; }
button.game-on { background-color: #14532d; border-color: #22c55e; color: #dcfce7; font-weight: bold; }
button.game-on:hover { background-color: #166534; }
button.extras-on { background-color: #3a2f12; border-color: #f59e0b; color: #fde68a; font-weight: bold; }
button.extras-on:hover { background-color: #4a3a12; }
entry { background-image: none; background-color: #1b2029; color: #e6e8eb; border: 1px solid #2e3645; border-radius: 6px; padding: 6px 10px; min-height: 0; box-shadow: none; }
entry:focus { border-color: #3b82f6; }
.output-frame { background-color: #12161d; border: 1px solid #1f2530; border-radius: 8px; padding: 8px; }
textview, textview text { background-color: #12161d; color: #e6e8eb; }
.out-title { font-size: 12px; color: #8b93a1; }
.out-title.out-ok { color: #3ddc84; }
.out-title.out-bad { color: #f87171; }
progressbar { min-height: 6px; }
progressbar > trough { background-color: #12161d; border: none; border-radius: 999px; min-height: 6px; }
progressbar > trough > progress { background-color: #60a5fa; border-radius: 999px; min-height: 6px; }
progressbar.bar-warn > trough > progress { background-color: #fbbf24; }
progressbar.bar-bad > trough > progress { background-color: #f87171; }
progressbar.bar-good > trough > progress { background-color: #3ddc84; }
.url-box { background-color: #12161d; border: 1px solid #1f2530; border-radius: 8px; padding: 10px; font-family: monospace; font-size: 13px; }
.qr { background-color: #ffffff; border-radius: 12px; padding: 8px; }
.warn-text { color: #fbbf24; }
.ok-text { color: #3ddc84; }
.msg-row { background-color: #12161d; border: 1px solid #1f2530; border-radius: 8px; padding: 8px 10px; }
";

    struct DeskMsg {
        report: CenterReport,
        status: Option<StatusJson>,
        discover: Option<DiscoverJson>,
        messages: Option<Vec<DeskMessage>>,
        scanned: bool,
    }

    enum Msg {
        Desk(Box<DeskMsg>),
        ActionDone {
            title: String,
            message: String,
            ok: bool,
            output: String,
            refresh_scan: bool,
            clear_note: bool,
        },
        CmdDone {
            title: String,
            ok: bool,
            output: String,
        },
    }

    struct State {
        _window: gtk::ApplicationWindow,
        lan_exe: PathBuf,
        tx: mpsc::Sender<Msg>,
        devices_box: gtk::Box,
        devices_meta: gtk::Label,
        messages_box: gtk::Box,
        messages_meta: gtk::Label,
        local_box: gtk::Box,
        net_box: gtk::Box,
        pill: gtk::Label,
        game_btn: gtk::Button,
        extras_btn: gtk::Button,
        fix_btn: gtk::Button,
        activity: gtk::Label,
        note_entry: gtk::Entry,
        output_title: gtk::Label,
        output_view: gtk::TextView,
        run_btn: gtk::Button,
        stop_btn: gtk::Button,
        action_buttons: Vec<gtk::Button>,
        report: Option<CenterReport>,
        status: Option<StatusJson>,
        discover: Option<DiscoverJson>,
        messages: Vec<DeskMessage>,
        busy: bool,
        command_busy: bool,
        refreshing: bool,
        scanning: bool,
        discover_due: bool,
        last_scan: Option<Instant>,
        next_refresh: Instant,
        active_pid: Arc<Mutex<Option<u32>>>,
    }

    pub fn run() {
        let app = gtk::Application::builder()
            .application_id("de.feschber.LanMouse.CommandCenter")
            .build();
        let built = Rc::new(Cell::new(false));
        app.connect_activate(move |app| {
            if built.get() {
                // Second launch: focus the window that is already open.
                if let Some(window) = app.active_window() {
                    window.present();
                }
                return;
            }
            built.set(true);
            build_ui(app);
        });
        let _ = app.run();
    }

    fn install_css() {
        let Some(display) = gdk::Display::default() else {
            return;
        };
        let css = gtk::CssProvider::new();
        css.load_from_data(CSS);
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    fn resolve_exe(name: &str) -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                for cand in [dir.join(name), dir.join(format!("{name}.exe"))] {
                    if cand.is_file() {
                        return cand;
                    }
                }
            }
        }
        let local = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join(".local")
            .join("bin")
            .join(name);
        if local.is_file() {
            return local;
        }
        PathBuf::from(name)
    }

    fn local_hostname() -> String {
        std::fs::read_to_string("/proc/sys/kernel/hostname")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| std::env::var("HOSTNAME").ok())
            .unwrap_or_else(|| "this PC".to_string())
    }

    fn clip_line(text: &str, max: usize) -> String {
        let mut out: String = text.chars().take(max).collect();
        if text.chars().count() > max {
            out.push_str("...");
        }
        out
    }

    fn limit_output(text: &str) -> String {
        let mut out = String::new();
        let mut cut = false;
        for (count, line) in text.lines().enumerate() {
            if count >= 20 {
                cut = true;
                break;
            }
            if count > 0 {
                out.push('\n');
            }
            out.push_str(&clip_line(line, 160));
        }
        if cut {
            out.push_str("\n...");
        }
        if out.chars().count() > 2400 {
            out = clip_line(&out, 2400);
        }
        out.trim().to_string()
    }

    fn card_title(text: &str) -> gtk::Label {
        let label = gtk::Label::new(Some(text));
        label.add_css_class("card-title");
        label.set_xalign(0.0);
        label
    }

    fn muted_label(text: &str) -> gtk::Label {
        let label = gtk::Label::new(Some(text));
        label.add_css_class("muted");
        label.set_xalign(0.0);
        label.set_wrap(true);
        label
    }

    fn info_row(label: &str, value: &str) -> gtk::Box {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let l = gtk::Label::new(Some(label));
        l.add_css_class("muted");
        l.set_xalign(0.0);
        l.set_valign(gtk::Align::Start);
        l.set_size_request(96, -1);
        let v = gtk::Label::new(Some(value));
        v.set_xalign(0.0);
        v.set_wrap(true);
        v.set_hexpand(true);
        row.append(&l);
        row.append(&v);
        row
    }

    fn usage_bar(percent: u8, class: &str) -> gtk::ProgressBar {
        let bar = gtk::ProgressBar::new();
        bar.set_fraction((percent.min(100) as f64) / 100.0);
        bar.set_hexpand(true);
        bar.add_css_class("usage");
        bar.add_css_class(class);
        bar
    }

    fn tone_class(tone: Tone) -> &'static str {
        match tone {
            Tone::Good => "b-good",
            Tone::Info => "b-info",
            Tone::Muted => "b-muted",
            Tone::Warn => "b-warn",
            Tone::Bad => "b-bad",
        }
    }

    fn set_activity(state: &Rc<RefCell<State>>, text: &str) {
        state.borrow().activity.set_text(text);
    }

    fn set_output(state: &Rc<RefCell<State>>, title: &str, text: &str, ok: bool) {
        let s = state.borrow();
        s.output_title.remove_css_class("out-ok");
        s.output_title.remove_css_class("out-bad");
        s.output_title
            .add_css_class(if ok { "out-ok" } else { "out-bad" });
        s.output_title.set_text(&format!("$ {title}"));
        s.output_view.buffer().set_text(text);
    }

    fn copy_clipboard(state: &Rc<RefCell<State>>, text: &str, what: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_text(text);
            set_activity(state, &format!("{what} copied."));
        } else {
            set_activity(state, "No display clipboard is available.");
        }
    }

    fn open_url(url: &str) -> bool {
        Command::new("xdg-open")
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }

    fn open_finder(state: &Rc<RefCell<State>>, url: &str) {
        let name = finder_name(url);
        if open_url(url) {
            set_activity(
                state,
                &format!(
                    "Opened {name} in your browser. Sign in once to ring the phone or see its location."
                ),
            );
        } else {
            copy_clipboard(state, url, "Finder link");
            set_activity(
                state,
                &format!("Could not open a browser. Copied the {name} link."),
            );
        }
    }

    fn in_path(program: &str) -> bool {
        std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
            .unwrap_or(false)
    }

    fn firewall_enabled() -> bool {
        std::fs::read_to_string("/etc/ufw/ufw.conf")
            .map(|text| text.lines().any(|l| l.trim() == "ENABLED=yes"))
            .unwrap_or(false)
    }

    fn firewall_hint(port: u16) -> Option<String> {
        if !firewall_enabled() || port == 0 {
            return None;
        }
        let rules = std::fs::read_to_string("/etc/ufw/user.rules").unwrap_or_default();
        if firewall_rule_present(&rules, port) {
            None
        } else {
            Some(format!(
                "Firewall: your PC uses UFW without a rule for TCP {port}. Run once: {}",
                firewall_allow_command(port)
            ))
        }
    }

    fn load_phone_info(state: &Rc<RefCell<State>>) -> Option<PhoneInfo> {
        let exe = state.borrow().lan_exe.clone();
        let out = Command::new(&exe).args(["phone", "--json"]).output().ok()?;
        if !out.status.success() {
            return None;
        }
        parse_phone_info(&String::from_utf8_lossy(&out.stdout))
    }

    fn open_phone_page(state: &Rc<RefCell<State>>) {
        let Some(info) = load_phone_info(state) else {
            set_activity(
                state,
                "Phone page is not ready. Select Repair this PC and try again.",
            );
            return;
        };
        show_phone_dialog(state, &info);
        set_activity(
            state,
            "Phone page ready. Scan the QR code or copy the link to your phone.",
        );
    }

    fn show_phone_dialog(state: &Rc<RefCell<State>>, info: &PhoneInfo) {
        let parent = state.borrow()._window.clone();
        let win = gtk::Window::builder()
            .title("Phone page")
            .transient_for(&parent)
            .modal(true)
            .default_width(430)
            .default_height(660)
            .build();
        let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
        page.set_margin_top(18);
        page.set_margin_bottom(18);
        page.set_margin_start(20);
        page.set_margin_end(20);
        let title = gtk::Label::new(Some("Phone page"));
        title.add_css_class("card-title");
        title.set_xalign(0.0);
        page.append(&title);
        page.append(&muted_label(
            "Open this link on your phone on the same Wi-Fi. Scan the QR code or copy the link, then bookmark it once. From the page you can send prompts to the agent, send a quick note to all PCs and see desk messages.",
        ));
        let qr_path = std::env::temp_dir().join("lan-mouse-phone-qr.png");
        let qr_ok = Command::new("qrencode")
            .args(["-t", "PNG", "-o"])
            .arg(&qr_path)
            .arg(&info.url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            && qr_path.is_file();
        if qr_ok {
            let pic = gtk::Picture::for_filename(&qr_path);
            pic.set_size_request(260, 260);
            pic.set_halign(gtk::Align::Center);
            pic.set_content_fit(gtk::ContentFit::Contain);
            pic.add_css_class("qr");
            page.append(&pic);
        } else {
            page.append(&muted_label(
                "QR code needs qrencode. Copy the link below instead.",
            ));
        }
        let url_label = gtk::Label::new(Some(&info.url));
        url_label.set_selectable(true);
        url_label.set_wrap(true);
        url_label.set_xalign(0.0);
        url_label.add_css_class("url-box");
        page.append(&url_label);
        let agent = if info.agent.is_empty() {
            "the default agent".to_string()
        } else {
            info.agent.clone()
        };
        page.append(&muted_label(&format!(
            "Prompts go to: {agent}. The page works while Lan Mouse is running on this PC."
        )));
        if let Some(hint) = firewall_hint(info.port) {
            let warn = gtk::Label::new(Some(&hint));
            warn.add_css_class("muted");
            warn.add_css_class("warn-text");
            warn.set_xalign(0.0);
            warn.set_wrap(true);
            warn.set_selectable(true);
            page.append(&warn);
            let fix_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let allow = gtk::Button::with_label(&format!("Allow port {}", info.port));
            allow.add_css_class("primary");
            allow.set_tooltip_text(Some(
                "Ask for your password once and add the UFW rule for the phone page.",
            ));
            let copy_cmd = gtk::Button::with_label("Copy command");
            {
                let st = state.clone();
                let cmd_text = firewall_allow_command(info.port);
                copy_cmd
                    .connect_clicked(move |_| copy_clipboard(&st, &cmd_text, "Firewall command"));
            }
            if in_path("pkexec") {
                let st = state.clone();
                let port = info.port;
                let warn = warn.clone();
                let copy_cmd = copy_cmd.clone();
                let allow_btn = allow.clone();
                allow.connect_clicked(move |_| {
                    allow_btn.set_sensitive(false);
                    warn.remove_css_class("warn-text");
                    warn.set_text(&format!(
                        "Firewall: waiting for permission to allow TCP {port}..."
                    ));
                    set_activity(&st, "Waiting for the firewall password prompt...");
                    let (res_tx, res_rx) = mpsc::channel::<Result<(), String>>();
                    let args = firewall_allow_args(port);
                    std::thread::spawn(move || {
                        let result = match Command::new("pkexec")
                            .args(&args)
                            .stdin(Stdio::null())
                            .output()
                        {
                            Ok(out) if out.status.success() => Ok(()),
                            Ok(out) => {
                                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                                Err(if err.is_empty() {
                                    format!("pkexec exited with {}", out.status)
                                } else {
                                    clip_line(&err, 120)
                                })
                            }
                            Err(e) => Err(e.to_string()),
                        };
                        let _ = res_tx.send(result);
                    });
                    let st2 = st.clone();
                    let warn = warn.clone();
                    let allow_btn = allow_btn.clone();
                    let copy_cmd = copy_cmd.clone();
                    glib::timeout_add_local(Duration::from_millis(200), move || {
                        match res_rx.try_recv() {
                            Ok(Ok(())) => {
                                let rules = std::fs::read_to_string("/etc/ufw/user.rules")
                                    .unwrap_or_default();
                                if firewall_rule_present(&rules, port) {
                                    warn.remove_css_class("warn-text");
                                    warn.add_css_class("ok-text");
                                    warn.set_text(&format!(
                                        "Port {port} is allowed. Your phone can open the link now."
                                    ));
                                    allow_btn.set_visible(false);
                                    copy_cmd.set_visible(false);
                                    set_activity(
                                        &st2,
                                        &format!("Firewall updated: TCP {port} allowed."),
                                    );
                                } else {
                                    warn.add_css_class("warn-text");
                                    warn.set_text(
                                        "The rule is not in /etc/ufw/user.rules yet. Copy the command and run it in a terminal.",
                                    );
                                    allow_btn.set_sensitive(true);
                                }
                                glib::ControlFlow::Break
                            }
                            Ok(Err(err)) => {
                                warn.add_css_class("warn-text");
                                warn.set_text(&format!(
                                    "Could not change the firewall ({err}). Copy the command and run it in a terminal."
                                ));
                                allow_btn.set_sensitive(true);
                                glib::ControlFlow::Break
                            }
                            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                            Err(mpsc::TryRecvError::Disconnected) => {
                                allow_btn.set_sensitive(true);
                                glib::ControlFlow::Break
                            }
                        }
                    });
                });
            }
            fix_row.append(&allow);
            fix_row.append(&copy_cmd);
            page.append(&fix_row);
        }
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let copy = gtk::Button::with_label("Copy link");
        {
            let st = state.clone();
            let url = info.url.clone();
            copy.connect_clicked(move |_| copy_clipboard(&st, &url, "Phone page link"));
        }
        let open = gtk::Button::with_label("Open on this PC");
        {
            let st = state.clone();
            let url = info.url.clone();
            open.connect_clicked(move |_| {
                if open_url(&url) {
                    set_activity(&st, "Opened the phone page in your browser.");
                } else {
                    set_activity(&st, "Could not open a browser on this PC.");
                }
            });
        }
        let close = gtk::Button::with_label("Close");
        {
            let w = win.clone();
            close.connect_clicked(move |_| w.close());
        }
        buttons.append(&copy);
        buttons.append(&open);
        buttons.append(&close);
        page.append(&buttons);
        win.set_child(Some(&page));
        win.present();
    }

    fn render_header(state: &Rc<RefCell<State>>) {
        let s = state.borrow();
        s.pill.remove_css_class("pill-on");
        s.pill.remove_css_class("pill-warn");
        s.pill.remove_css_class("pill-off");
        match &s.status {
            Some(st) if st.services.mouse_active && (st.services.handoff_active || !st.extras) => {
                s.pill.set_text("Lan Mouse is on");
                s.pill.add_css_class("pill-on");
            }
            Some(st) if st.services.mouse_active || st.services.handoff_active => {
                s.pill.set_text("Lan Mouse needs repair");
                s.pill.add_css_class("pill-warn");
            }
            _ => {
                s.pill.set_text("Lan Mouse is off");
                s.pill.add_css_class("pill-off");
            }
        }
        let running = s.status.as_ref().is_some_and(|st| st.services.mouse_active);
        s.fix_btn.set_label(if running {
            "Fix connection"
        } else {
            "Start Lan Mouse"
        });
        let game_on = s.status.as_ref().is_some_and(|st| st.game_mode);
        s.game_btn.set_label(game_mode_label(game_on));
        if game_on {
            s.game_btn.add_css_class("game-on");
        } else {
            s.game_btn.remove_css_class("game-on");
        }
        let extras_on = s.status.as_ref().is_some_and(|st| st.extras);
        s.extras_btn.set_label(extras_label(extras_on));
        if extras_on {
            s.extras_btn.add_css_class("extras-on");
        } else {
            s.extras_btn.remove_css_class("extras-on");
        }
    }

    fn render_devices(state: &Rc<RefCell<State>>) {
        let (rows, busy, meta) = {
            let s = state.borrow();
            let host = local_hostname();
            let rows = merge_devices(
                s.report.as_ref(),
                s.status.as_ref(),
                s.discover.as_ref(),
                &host,
            );
            let meta = if s.scanning {
                "Scanning network...".to_string()
            } else {
                let count = rows.len();
                match s.last_scan {
                    Some(t) => format!(
                        "{} device{} - updated {}s ago",
                        count,
                        if count == 1 { "" } else { "s" },
                        t.elapsed().as_secs()
                    ),
                    None => format!("{} device{}", count, if count == 1 { "" } else { "s" }),
                }
            };
            (rows, s.busy, meta)
        };
        state.borrow().devices_meta.set_text(&meta);
        let container = state.borrow().devices_box.clone();
        while let Some(child) = container.first_child() {
            container.remove(&child);
        }
        for row in &rows {
            container.append(&build_device_row(state, row, busy));
        }
    }

    fn render_messages(state: &Rc<RefCell<State>>) {
        let messages = state.borrow().messages.clone();
        let container = state.borrow().messages_box.clone();
        let meta = state.borrow().messages_meta.clone();
        while let Some(child) = container.first_child() {
            container.remove(&child);
        }
        if messages.is_empty() {
            meta.set_text("No messages yet");
            container.append(&muted_label(
                "Send one message to all linked PCs and the phone page. Messages from other PCs and the phone page show here live.",
            ));
            return;
        }
        meta.set_text(&format!(
            "{} message{} - live",
            messages.len(),
            if messages.len() == 1 { "" } else { "s" }
        ));
        for msg in messages.iter().rev().take(4) {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("msg-row");
            let time = gtk::Label::new(Some(&msg.time));
            time.add_css_class("muted");
            time.set_valign(gtk::Align::Start);
            let sender = gtk::Label::new(Some(&message_sender(msg)));
            sender.add_css_class("row-title");
            sender.set_valign(gtk::Align::Start);
            let text = gtk::Label::new(Some(&clip_line(&msg.text, 180)));
            text.set_xalign(0.0);
            text.set_wrap(true);
            text.set_hexpand(true);
            row.append(&time);
            row.append(&sender);
            row.append(&text);
            container.append(&row);
        }
    }

    fn build_device_row(state: &Rc<RefCell<State>>, row: &DeviceRow, busy: bool) -> gtk::Box {
        let outer = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        outer.add_css_class("row");

        let left = gtk::Box::new(gtk::Orientation::Vertical, 3);
        left.set_hexpand(true);

        let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let name = gtk::Label::new(Some(&row.name));
        name.add_css_class("row-title");
        top.append(&name);
        if row.kind == DeviceKind::ThisPc {
            let tag = gtk::Label::new(Some("THIS PC"));
            tag.add_css_class("tag");
            top.append(&tag);
        }
        let badge = gtk::Label::new(Some(&row.state));
        badge.add_css_class("badge");
        badge.add_css_class(tone_class(row.tone));
        top.append(&badge);
        left.append(&top);

        let detail = gtk::Label::new(Some(&row.detail));
        detail.add_css_class("muted");
        detail.set_xalign(0.0);
        detail.set_wrap(true);
        left.append(&detail);

        if !row.admin.is_empty() {
            let access = gtk::Label::new(Some(&format!("Access: {}", row.admin)));
            access.add_css_class("muted");
            access.set_xalign(0.0);
            left.append(&access);
        }
        outer.append(&left);

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_valign(gtk::Align::Center);
        buttons.set_halign(gtk::Align::End);

        if let Some(url) = &row.find_url {
            let btn = gtk::Button::with_label("Find");
            btn.add_css_class("primary");
            btn.set_sensitive(!busy);
            btn.set_tooltip_text(Some(&format!(
                "Open {} in your browser. Sign in once to ring the phone or see its location.",
                finder_name(url)
            )));
            let state = state.clone();
            let url = url.clone();
            btn.connect_clicked(move |_| open_finder(&state, &url));
            buttons.append(&btn);
        }
        if !row.ip.is_empty() && row.ip != "-" {
            let btn = gtk::Button::with_label("Copy IP");
            btn.set_sensitive(!busy);
            let state = state.clone();
            let ip = row.ip.clone();
            btn.connect_clicked(move |_| copy_clipboard(&state, &ip, "IP address"));
            buttons.append(&btn);
        }
        if row.kind != DeviceKind::ThisPc && !row.ip.is_empty() && row.ip != "-" {
            let btn = gtk::Button::with_label("Ping");
            btn.set_sensitive(!busy);
            let state = state.clone();
            let ip = row.ip.clone();
            btn.connect_clicked(move |_| start_ping_one(&state, ip.clone()));
            buttons.append(&btn);
        }
        match &row.action {
            DeviceAction::Install { target, edge } => {
                let btn = gtk::Button::with_label("Install");
                btn.add_css_class("primary");
                btn.set_sensitive(!busy);
                let state = state.clone();
                let target = target.clone();
                let edge = edge.clone();
                btn.connect_clicked(move |_| start_install(&state, target.clone(), edge.clone()));
                buttons.append(&btn);
            }
            DeviceAction::Update { target } => {
                let btn = gtk::Button::with_label("Update");
                btn.add_css_class("primary");
                btn.set_sensitive(!busy);
                let state = state.clone();
                let target = target.clone();
                btn.connect_clicked(move |_| start_update(&state, target.clone()));
                buttons.append(&btn);
            }
            DeviceAction::Repair { target } => {
                let btn = gtk::Button::with_label("Repair");
                btn.set_sensitive(!busy);
                let state = state.clone();
                let target = target.clone();
                btn.connect_clicked(move |_| start_repair(&state, target.clone()));
                buttons.append(&btn);
            }
            DeviceAction::None => {}
        }
        if row.kind == DeviceKind::ThisPc {
            let btn = gtk::Button::with_label("Repair");
            btn.set_sensitive(!busy);
            let state = state.clone();
            btn.connect_clicked(move |_| start_ensure(&state));
            buttons.append(&btn);
        }
        outer.append(&buttons);
        outer
    }

    fn render_local(state: &Rc<RefCell<State>>) {
        let report = state.borrow().report.clone();
        let container = state.borrow().local_box.clone();
        while let Some(child) = container.first_child() {
            container.remove(&child);
        }
        let Some(r) = report else {
            container.append(&muted_label("Reading device info..."));
            return;
        };
        let system = if r.kernel.is_empty() {
            r.os.clone()
        } else {
            format!("{} - kernel {}", r.os, r.kernel)
        };
        container.append(&info_row("System", &system));
        if r.uptime_secs > 0 {
            container.append(&info_row("Uptime", &format_duration(r.uptime_secs)));
        }
        let cpu = if r.cpu.model.is_empty() {
            "Unknown processor".to_string()
        } else {
            format!(
                "{} ({} cores, load {:.2})",
                r.cpu.model, r.cpu.cores, r.cpu.load1
            )
        };
        container.append(&info_row("CPU", &cpu));
        if let Some(temp) = r.cpu.temperature_c {
            container.append(&info_row("CPU temp", &format!("{temp:.0} C")));
        }
        if r.memory.total_bytes > 0 {
            let used = r
                .memory
                .total_bytes
                .saturating_sub(r.memory.available_bytes);
            let pct = ((used as f64 / r.memory.total_bytes as f64) * 100.0).round() as u8;
            container.append(&info_row(
                "Memory",
                &format!(
                    "{} / {} ({}%)",
                    format_bytes(used),
                    format_bytes(r.memory.total_bytes),
                    pct
                ),
            ));
            container.append(&usage_bar(
                pct,
                if pct >= 90 {
                    "bar-bad"
                } else if pct >= 75 {
                    "bar-warn"
                } else {
                    "bar-good"
                },
            ));
        }
        container.append(&info_row(
            "GPU",
            &if r.gpus.is_empty() {
                "None found".to_string()
            } else {
                r.gpus.join(" / ")
            },
        ));
        if r.disks.is_empty() {
            container.append(&info_row("Disks", "No mounted disks"));
        } else {
            for disk in r.disks.iter().take(4) {
                container.append(&info_row(
                    "Disk",
                    &format!(
                        "{} ({}): {} / {} ({}%)",
                        disk.mount,
                        disk.filesystem,
                        format_bytes(disk.used_bytes),
                        format_bytes(disk.total_bytes),
                        disk.percent
                    ),
                ));
                container.append(&usage_bar(
                    disk.percent,
                    if disk.percent >= 90 {
                        "bar-bad"
                    } else if disk.percent >= 75 {
                        "bar-warn"
                    } else {
                        "bar-good"
                    },
                ));
            }
        }
        let usb_names: Vec<String> = r.devices.iter().take(4).map(|d| d.name.clone()).collect();
        let usb = if usb_names.is_empty() {
            "No USB devices found".to_string()
        } else {
            format!(
                "{}: {}{}",
                r.devices.len(),
                usb_names.join(", "),
                if r.devices.len() > 4 { ", ..." } else { "" }
            )
        };
        container.append(&info_row("USB", &usb));
        if !r.temperatures.is_empty() {
            let temps = r
                .temperatures
                .iter()
                .take(4)
                .map(|t| format!("{} {:.0} C", t.name, t.temp_c))
                .collect::<Vec<_>>()
                .join(", ");
            container.append(&info_row("Sensors", &temps));
        }
    }

    fn render_network(state: &Rc<RefCell<State>>) {
        let (report, status, busy) = {
            let s = state.borrow();
            (s.report.clone(), s.status.clone(), s.busy)
        };
        let container = state.borrow().net_box.clone();
        while let Some(child) = container.first_child() {
            container.remove(&child);
        }
        let Some(r) = report else {
            container.append(&muted_label("Reading network info..."));
            return;
        };
        let net = &r.network;
        container.append(&info_row(
            "This PC",
            &format!(
                "{} ({})",
                net.primary_ip.as_deref().unwrap_or("No IP"),
                net.primary_iface.as_deref().unwrap_or("network")
            ),
        ));
        container.append(&info_row(
            "Gateway",
            net.gateway.as_deref().unwrap_or("None"),
        ));
        if let Some(ssid) = &net.wifi_ssid {
            let suffix = net
                .wifi_signal
                .map(|s| format!(" (signal {s}%)"))
                .unwrap_or_default();
            container.append(&info_row("Wi-Fi", &format!("{ssid}{suffix}")));
        }
        if !net.dns.is_empty() {
            container.append(&info_row("DNS", &net.dns.join(", ")));
        }
        if let Some(st) = &status {
            let total = st.peers.len().max(if st.peer.is_some() { 1 } else { 0 });
            let online = st.peers.iter().filter(|p| p.connected || p.active).count();
            container.append(&info_row(
                "Lan Mouse",
                &format!(
                    "{online} of {total} paired PC(s) online - link {}",
                    if st.input.connected { "up" } else { "down" }
                ),
            ));
            container.append(&info_row(
                "Game mode",
                if st.game_mode {
                    "on - mouse stays on this PC"
                } else {
                    "off - edge switching is on"
                },
            ));
        }
        let phone_state = if firewall_hint(8787).is_some() {
            "TCP 8787 blocked by UFW - open Phone page to allow"
        } else {
            "TCP 8787 ready for your phone"
        };
        container.append(&info_row("Phone page", phone_state));
        for iface in net.interfaces.iter().take(4) {
            let mut detail = iface
                .ipv4
                .first()
                .cloned()
                .or_else(|| iface.ipv6.first().cloned())
                .unwrap_or_else(|| "no IP".to_string());
            detail.push_str(&format!(" - {}", iface.state));
            if let Some(mac) = &iface.mac {
                detail.push_str(&format!(" - {mac}"));
            }
            container.append(&info_row(
                &format!("{} ({})", iface.name, iface.kind),
                &detail,
            ));
        }
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        if let Some(ip) = net.primary_ip.clone() {
            let btn = gtk::Button::with_label("Copy IP");
            btn.set_sensitive(!busy);
            let st = state.clone();
            btn.connect_clicked(move |_| copy_clipboard(&st, &ip, "IP address"));
            buttons.append(&btn);
        }
        let scan = gtk::Button::with_label("Scan all");
        scan.set_sensitive(!busy);
        let st = state.clone();
        scan.connect_clicked(move |_| start_scan(&st));
        buttons.append(&scan);
        if let Some(gw) = net.gateway.clone() {
            let ping = gtk::Button::with_label("Ping gateway");
            ping.set_sensitive(!busy);
            let st = state.clone();
            ping.connect_clicked(move |_| start_ping_one(&st, gw.clone()));
            buttons.append(&ping);
        }
        container.append(&buttons);
    }

    fn render_all(state: &Rc<RefCell<State>>) {
        render_header(state);
        render_messages(state);
        render_devices(state);
        render_local(state);
        render_network(state);
    }

    fn set_busy(state: &Rc<RefCell<State>>, busy: bool) {
        {
            let mut s = state.borrow_mut();
            s.busy = busy;
            for btn in &s.action_buttons {
                btn.set_sensitive(!busy);
            }
        }
        render_devices(state);
        render_network(state);
    }

    fn on_action_done(
        state: &Rc<RefCell<State>>,
        title: String,
        message: String,
        ok: bool,
        output: String,
        refresh_scan: bool,
        clear_note: bool,
    ) {
        set_busy(state, false);
        set_output(state, &title, &output, ok);
        set_activity(state, &message);
        if clear_note && ok {
            state.borrow().note_entry.set_text("");
        }
        {
            let mut s = state.borrow_mut();
            if refresh_scan {
                s.discover_due = true;
            }
            s.next_refresh = Instant::now();
        }
        tick_refresh(state);
    }

    fn on_cmd_done(state: &Rc<RefCell<State>>, title: String, ok: bool, output: String) {
        {
            let mut s = state.borrow_mut();
            s.command_busy = false;
            s.run_btn.set_sensitive(true);
            s.stop_btn.set_sensitive(false);
        }
        set_output(state, &title, &output, ok);
        set_activity(
            state,
            if ok {
                "Command finished."
            } else {
                "Command failed. Read the output."
            },
        );
    }

    fn on_desk(
        state: &Rc<RefCell<State>>,
        report: CenterReport,
        status: Option<StatusJson>,
        discover: Option<DiscoverJson>,
        messages: Option<Vec<DeskMessage>>,
        scanned: bool,
    ) {
        {
            let mut s = state.borrow_mut();
            s.report = Some(report);
            s.status = status;
            if let Some(d) = discover {
                s.discover = Some(d);
            }
            if let Some(m) = messages {
                s.messages = m;
            }
            s.refreshing = false;
            s.scanning = false;
            s.next_refresh = Instant::now()
                + if s.discover_due {
                    Duration::ZERO
                } else {
                    Duration::from_secs(2)
                };
            if scanned {
                s.last_scan = Some(Instant::now());
            }
        }
        render_all(state);
    }

    fn tick_refresh(state: &Rc<RefCell<State>>) {
        let job = {
            let s = state.borrow();
            if s.refreshing || Instant::now() < s.next_refresh {
                return;
            }
            let do_discover = s.discover_due
                || s.last_scan
                    .map(|t| t.elapsed() > Duration::from_secs(20))
                    .unwrap_or(true);
            (do_discover, s.lan_exe.clone(), s.tx.clone())
        };
        let (do_discover, lan_exe, tx) = job;
        {
            let mut s = state.borrow_mut();
            s.refreshing = true;
            if do_discover {
                s.discover_due = false;
                s.scanning = true;
                s.devices_meta.set_text("Scanning network...");
            }
        }
        std::thread::spawn(move || {
            let report = lan_mouse_center::collect();
            let status = Command::new(&lan_exe)
                .args(["status", "--json"])
                .output()
                .ok()
                .and_then(|o| {
                    if o.status.success() {
                        parse_status(&String::from_utf8_lossy(&o.stdout))
                    } else {
                        None
                    }
                });
            let discover = if do_discover {
                Command::new(&lan_exe)
                    .args(["discover", "--json", "--timeout-ms", "1200"])
                    .output()
                    .ok()
                    .and_then(|o| {
                        if o.status.success() {
                            parse_discover(&String::from_utf8_lossy(&o.stdout))
                        } else {
                            None
                        }
                    })
            } else {
                None
            };
            let messages = Command::new(&lan_exe)
                .args(["messages", "--json", "--limit", "8"])
                .output()
                .ok()
                .and_then(|o| {
                    if o.status.success() {
                        Some(parse_messages(&String::from_utf8_lossy(&o.stdout)))
                    } else {
                        None
                    }
                });
            let _ = tx.send(Msg::Desk(Box::new(DeskMsg {
                report,
                status,
                discover,
                messages,
                scanned: do_discover,
            })));
        });
    }

    fn run_action(state: &Rc<RefCell<State>>, args: Vec<String>, busy_text: &str) {
        run_action_with(state, args, busy_text, true);
    }

    fn run_action_with(
        state: &Rc<RefCell<State>>,
        args: Vec<String>,
        busy_text: &str,
        refresh_scan: bool,
    ) {
        if state.borrow().busy {
            return;
        }
        set_busy(state, true);
        set_activity(state, busy_text);
        let lan_exe = state.borrow().lan_exe.clone();
        let tx = state.borrow().tx.clone();
        std::thread::spawn(move || {
            let title = clip_line(&format!("lan-mouse {}", args.join(" ")), 110);
            let result = Command::new(&lan_exe).args(&args).output();
            let (ok, message, output) = match result {
                Ok(out) => {
                    let ok = out.status.success();
                    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
                    let err = String::from_utf8_lossy(&out.stderr);
                    if !err.trim().is_empty() {
                        if !text.is_empty() {
                            text.push('\n');
                        }
                        text.push_str(err.trim());
                    }
                    let message = extract_message(&text, ok);
                    let shown = action_output(&text, ok);
                    (ok, message, shown)
                }
                Err(e) => {
                    let m = format!("Could not start lan-mouse: {e}");
                    (false, m.clone(), m)
                }
            };
            let _ = tx.send(Msg::ActionDone {
                title,
                message,
                ok,
                output: limit_output(&output),
                refresh_scan,
                clear_note: false,
            });
        });
    }

    fn start_game_mode(state: &Rc<RefCell<State>>) {
        if state.borrow().busy {
            return;
        }
        let current = state.borrow().status.clone();
        let Some(current) = current else {
            set_activity(state, "Lan Mouse is off. Click Start Lan Mouse first.");
            return;
        };
        if !current.services.mouse_active {
            set_activity(state, "Lan Mouse is off. Click Start Lan Mouse first.");
            return;
        }
        let on = !current.game_mode;
        let busy = if on {
            "Turning game mode on: locking the mouse to this PC..."
        } else {
            "Turning game mode off: edge switching is back..."
        };
        run_action_with(state, game_mode_args(on), busy, false);
    }

    fn start_extras_toggle(state: &Rc<RefCell<State>>) {
        if state.borrow().busy {
            return;
        }
        let current = state.borrow().status.clone();
        let Some(current) = current else {
            set_activity(state, "Lan Mouse is off. Click Start Lan Mouse first.");
            return;
        };
        if !current.services.mouse_active {
            set_activity(state, "Lan Mouse is off. Click Start Lan Mouse first.");
            return;
        }
        if !current.extras {
            set_activity(
                state,
                "Window handoff and Transfer mode are OFF. Opening Options. Confirm there to turn them on.",
            );
            open_options(state);
            return;
        }
        run_action_with(
            state,
            extras_args(false),
            "Turning window handoff and extras off: only mouse and keyboard stay on...",
            false,
        );
    }

    fn open_options(state: &Rc<RefCell<State>>) {
        let lan_exe = state.borrow().lan_exe.clone();
        let tx = state.borrow().tx.clone();
        std::thread::spawn(move || {
            let result = Command::new(&lan_exe).arg("options").spawn();
            let (ok, message) = match result {
                Ok(_) => (true, "Options opened.".to_string()),
                Err(e) => (false, format!("Could not open Options: {e}")),
            };
            let _ = tx.send(Msg::ActionDone {
                title: "lan-mouse options".into(),
                message,
                ok,
                output: String::new(),
                refresh_scan: false,
                clear_note: false,
            });
        });
    }

    fn start_ensure(state: &Rc<RefCell<State>>) {
        let running = state
            .borrow()
            .status
            .as_ref()
            .is_some_and(|st| st.services.mouse_active);
        let busy = if running {
            "Checking and repairing Lan Mouse services..."
        } else {
            "Starting Lan Mouse: mouse and keyboard sharing..."
        };
        run_action(state, ensure_args(), busy);
    }

    fn start_install(state: &Rc<RefCell<State>>, target: String, edge: String) {
        let busy = format!("Installing Lan Mouse on {target}...");
        run_action(state, install_args(&target, &edge), &busy);
    }

    fn start_update(state: &Rc<RefCell<State>>, target: String) {
        let busy = format!("Updating {target} to this build...");
        run_action(state, update_args(&target), &busy);
    }

    fn start_repair(state: &Rc<RefCell<State>>, target: String) {
        let edge = default_edge(state.borrow().status.as_ref());
        start_install(state, target, edge);
    }

    fn start_scan(state: &Rc<RefCell<State>>) {
        if state.borrow().busy {
            return;
        }
        {
            let mut s = state.borrow_mut();
            s.discover_due = true;
            s.next_refresh = Instant::now();
            s.scanning = true;
            s.devices_meta.set_text("Scanning network...");
        }
        set_activity(state, "Scanning the network for PCs and phones...");
    }

    fn ping_once(ip: &str) -> (bool, String) {
        #[cfg(unix)]
        let out = Command::new("ping")
            .args(["-c", "2", "-W", "2", ip])
            .output();
        #[cfg(not(unix))]
        let out = Command::new("ping")
            .args(["-n", "2", "-w", "2000", ip])
            .output();
        match out {
            Ok(out) => {
                let ok = out.status.success();
                let text = String::from_utf8_lossy(&out.stdout);
                let detail = text.lines().find_map(|line| {
                    let line = line.trim();
                    let idx = line.find("time=").or_else(|| line.find("time<"))?;
                    Some(
                        line[idx..]
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_string(),
                    )
                });
                match detail {
                    Some(d) if ok => (true, d),
                    _ if ok => (true, "reply".to_string()),
                    _ => (false, "no reply".to_string()),
                }
            }
            Err(e) => (false, format!("ping failed: {e}")),
        }
    }

    fn start_ping_one(state: &Rc<RefCell<State>>, ip: String) {
        if state.borrow().busy {
            return;
        }
        set_busy(state, true);
        set_activity(state, &format!("Pinging {ip}..."));
        let tx = state.borrow().tx.clone();
        std::thread::spawn(move || {
            let (ok, detail) = ping_once(&ip);
            let message = if ok {
                format!("{ip} replied ({detail})")
            } else {
                format!("{ip} did not reply")
            };
            let output = format!("{ip} - {detail}");
            let _ = tx.send(Msg::ActionDone {
                title: format!("Ping {ip}"),
                message,
                ok,
                output,
                refresh_scan: false,
                clear_note: false,
            });
        });
    }

    fn start_ping_all(state: &Rc<RefCell<State>>) {
        if state.borrow().busy {
            return;
        }
        let targets = {
            let s = state.borrow();
            let host = local_hostname();
            let rows = merge_devices(
                s.report.as_ref(),
                s.status.as_ref(),
                s.discover.as_ref(),
                &host,
            );
            let gateway = s.report.as_ref().and_then(|r| r.network.gateway.clone());
            ping_targets(&rows, gateway.as_deref())
        };
        if targets.is_empty() {
            set_activity(state, "No devices to ping.");
            return;
        }
        let total = targets.len();
        set_busy(state, true);
        set_activity(state, &format!("Pinging {total} devices together..."));
        let tx = state.borrow().tx.clone();
        std::thread::spawn(move || {
            let mut handles = Vec::new();
            for (ip, label) in targets {
                handles.push(std::thread::spawn(move || {
                    let result = ping_once(&ip);
                    (ip, label, result)
                }));
            }
            let mut lines = Vec::new();
            let mut ok_count = 0usize;
            for h in handles {
                if let Ok((ip, label, (ok, detail))) = h.join() {
                    if ok {
                        ok_count += 1;
                    }
                    lines.push(format!("{:<15}  {:<28}  {}", ip, label, detail));
                }
            }
            let message = format!("Ping done: {ok_count} of {total} devices replied.");
            let _ = tx.send(Msg::ActionDone {
                title: "Ping all devices".to_string(),
                message,
                ok: ok_count == total,
                output: lines.join("\n"),
                refresh_scan: false,
                clear_note: false,
            });
        });
    }

    fn start_note_all(state: &Rc<RefCell<State>>) {
        if state.borrow().busy {
            return;
        }
        let text = state.borrow().note_entry.text().trim().to_string();
        if text.is_empty() {
            set_activity(state, "Type a message first.");
            return;
        }
        if text.len() > MAX_NOTE_BYTES {
            set_activity(
                state,
                &format!("Message is too long (max {MAX_NOTE_BYTES} bytes)."),
            );
            return;
        }
        let peers = linked_peers(state.borrow().status.as_ref());
        if peers.is_empty() {
            set_activity(state, "No linked PC. Pair a PC first.");
            return;
        }
        set_busy(state, true);
        set_activity(
            state,
            &format!(
                "Sending message to {} linked PC(s) and the phone page...",
                peers.len()
            ),
        );
        let lan_exe = state.borrow().lan_exe.clone();
        let tx = state.borrow().tx.clone();
        std::thread::spawn(move || {
            let total = peers.len();
            let mut ok_count = 0usize;
            let mut lines = Vec::new();
            for target in &peers {
                let args = send_note_args(target, &text);
                match Command::new(&lan_exe).args(&args).output() {
                    Ok(out) => {
                        let ok = out.status.success();
                        let mut text_out = String::from_utf8_lossy(&out.stdout).into_owned();
                        let err = String::from_utf8_lossy(&out.stderr);
                        if !err.trim().is_empty() {
                            if !text_out.is_empty() {
                                text_out.push('\n');
                            }
                            text_out.push_str(err.trim());
                        }
                        let msg = if text_out.trim().is_empty() {
                            if ok {
                                "sent".to_string()
                            } else {
                                format!("exit {}", out.status.code().unwrap_or(-1))
                            }
                        } else {
                            text_out.trim().to_string()
                        };
                        if ok {
                            ok_count += 1;
                        }
                        lines.push(format!("{target}: {msg}"));
                    }
                    Err(e) => lines.push(format!("{target}: could not start lan-mouse: {e}")),
                }
            }
            let message = format!(
                "Message sent to {ok_count} of {total} linked PC(s). It shows on the phone page too."
            );
            let _ = tx.send(Msg::ActionDone {
                title: "Desk message to all linked PCs".to_string(),
                message,
                ok: ok_count == total,
                output: lines.join("\n"),
                refresh_scan: false,
                clear_note: true,
            });
        });
    }

    fn start_update_all(state: &Rc<RefCell<State>>) {
        if state.borrow().busy {
            return;
        }
        let targets = {
            let s = state.borrow();
            let host = local_hostname();
            let rows = merge_devices(
                s.report.as_ref(),
                s.status.as_ref(),
                s.discover.as_ref(),
                &host,
            );
            update_targets(&rows)
        };
        if targets.is_empty() {
            set_activity(
                state,
                "No other installed PC to update. Select Scan all first.",
            );
            return;
        }
        let total = targets.len();
        set_busy(state, true);
        set_activity(state, &format!("Updating {total} PC(s) together..."));
        let lan_exe = state.borrow().lan_exe.clone();
        let tx = state.borrow().tx.clone();
        std::thread::spawn(move || {
            let mut ok_count = 0usize;
            let mut lines = Vec::new();
            for target in &targets {
                let args = update_args(target);
                match Command::new(&lan_exe).args(&args).output() {
                    Ok(out) => {
                        let ok = out.status.success();
                        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
                        let err = String::from_utf8_lossy(&out.stderr);
                        if !err.trim().is_empty() {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            text.push_str(err.trim());
                        }
                        let msg = extract_message(&text, ok);
                        if ok {
                            ok_count += 1;
                        }
                        lines.push(format!(
                            "{} {target}: {msg}",
                            if ok { "OK  " } else { "FAIL" }
                        ));
                    }
                    Err(e) => lines.push(format!("FAIL {target}: {e}")),
                }
            }
            let message = format!("Update done: {ok_count} of {total} PC(s) ok.");
            let _ = tx.send(Msg::ActionDone {
                title: "Update all PCs".to_string(),
                message,
                ok: ok_count == total,
                output: lines.join("\n"),
                refresh_scan: true,
                clear_note: false,
            });
        });
    }

    fn spawn_shell_command(
        cmd: &str,
        pid_slot: Arc<Mutex<Option<u32>>>,
    ) -> std::io::Result<std::process::Output> {
        #[cfg(unix)]
        let mut command = {
            use std::os::unix::process::CommandExt;
            let mut c = Command::new("timeout");
            c.args(["--kill-after=3s", "15s", "sh", "-c", cmd]);
            c.stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            unsafe {
                c.pre_exec(|| {
                    libc::setpgid(0, 0);
                    Ok(())
                });
            }
            c
        };
        #[cfg(not(unix))]
        let mut command = {
            let mut c = Command::new("cmd");
            c.args(["/C", cmd]);
            c.stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            c
        };
        let child = command.spawn()?;
        if let Ok(mut slot) = pid_slot.lock() {
            *slot = Some(child.id());
        }
        let out = child.wait_with_output();
        if let Ok(mut slot) = pid_slot.lock() {
            *slot = None;
        }
        out
    }

    fn run_local_command(state: &Rc<RefCell<State>>, cmd: String) {
        let cmd = cmd.trim().to_string();
        if cmd.is_empty() {
            set_activity(state, "Type a command first.");
            return;
        }
        {
            let mut s = state.borrow_mut();
            if s.command_busy {
                return;
            }
            s.command_busy = true;
            s.run_btn.set_sensitive(false);
            s.stop_btn.set_sensitive(true);
        }
        let title = clip_line(&cmd, 90);
        set_output(state, &title, "Running...", true);
        set_activity(state, &format!("Running: {title}"));
        let tx = state.borrow().tx.clone();
        let pid_slot = state.borrow().active_pid.clone();
        std::thread::spawn(move || match spawn_shell_command(&cmd, pid_slot) {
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
                let code = out.status.code().unwrap_or(-1);
                if text.is_empty() {
                    text = if ok {
                        "Done. No output.".to_string()
                    } else {
                        format!("Command failed with exit code {code}.")
                    };
                } else if !ok {
                    if code == 124 || code == 137 {
                        text.push_str("\n[Stopped]");
                    } else {
                        text.push_str(&format!("\n[exit code {code}]"));
                    }
                }
                let _ = tx.send(Msg::CmdDone {
                    title,
                    ok,
                    output: limit_output(&text),
                });
            }
            Err(e) => {
                let _ = tx.send(Msg::CmdDone {
                    title,
                    ok: false,
                    output: format!("Could not start the command: {e}"),
                });
            }
        });
    }

    fn stop_local_command(state: &Rc<RefCell<State>>) {
        let pid = *state.borrow().active_pid.lock().unwrap();
        if let Some(pid) = pid {
            #[cfg(unix)]
            unsafe {
                libc::kill(-(pid as i32), libc::SIGKILL);
                libc::kill(pid as i32, libc::SIGKILL);
            }
            #[cfg(not(unix))]
            let _ = pid;
            set_activity(state, "Stopping command...");
            state.borrow().stop_btn.set_sensitive(false);
        }
    }

    fn build_ui(app: &gtk::Application) {
        glib::set_prgname(Some("lan-mouse-command-center"));
        install_css();

        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Lan Mouse Command Center")
            .default_width(1160)
            .default_height(880)
            .build();
        window.set_size_request(860, 600);

        let lan_exe = resolve_exe("lan-mouse");
        let settings_exe = resolve_exe("lan-mouse-ui");
        let (tx, rx) = mpsc::channel::<Msg>();

        // Header: title on top, buttons wrap below so they fit in narrow windows.
        let header = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let title_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        title_box.set_hexpand(true);
        let title = gtk::Label::new(Some("Lan Mouse Command Center"));
        title.add_css_class("title-xl");
        title.set_xalign(0.0);
        let subtitle = gtk::Label::new(Some(
            "Network and device command center. Find devices, fix links, message your desk and run commands in one place.",
        ));
        subtitle.add_css_class("subtitle");
        subtitle.set_xalign(0.0);
        subtitle.set_wrap(true);
        title_box.append(&title);
        title_box.append(&subtitle);
        header.append(&title_box);

        let right = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        right.set_valign(gtk::Align::Center);
        right.set_halign(gtk::Align::Start);
        let pill = gtk::Label::new(Some("Lan Mouse is off"));
        pill.add_css_class("pill");
        pill.add_css_class("pill-off");
        let game_btn = gtk::Button::with_label(game_mode_label(false));
        game_btn.set_tooltip_text(Some(
            "Lock the mouse and keyboard to this PC. Click to toggle. Edge switching is off while the mouse is locked.",
        ));
        let extras_btn = gtk::Button::with_label(extras_label(false));
        extras_btn.set_tooltip_text(Some(
            "Window handoff and Transfer mode are off by default. Click while off to open Options and confirm. Click while on to turn everything off.",
        ));
        let keys_btn = gtk::Button::with_label("Keys [Super+F1]");
        keys_btn.set_tooltip_text(Some("Open the Lan Mouse key sheet."));
        let refresh_btn = gtk::Button::with_label("Refresh");
        let fix_btn = gtk::Button::with_label("Start Lan Mouse");
        fix_btn.set_tooltip_text(Some(
            "Start mouse and keyboard sharing on this PC, or repair the services.",
        ));
        fix_btn.add_css_class("primary");
        let settings_btn = gtk::Button::with_label("Open Settings");
        right.append(&pill);
        right.append(&game_btn);
        right.append(&extras_btn);
        right.append(&keys_btn);
        right.append(&refresh_btn);
        right.append(&fix_btn);
        right.append(&settings_btn);
        header.append(&right);

        let activity = gtk::Label::new(Some(
            "Ready. Select Scan all to find every PC and phone on your network.",
        ));
        activity.add_css_class("activity");
        activity.set_xalign(0.0);
        activity.set_wrap(true);

        // Desk messages card
        let messages_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
        messages_card.add_css_class("card");
        let messages_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        messages_head.append(&card_title("Desk messages"));
        let messages_meta = gtk::Label::new(Some("No messages yet"));
        messages_meta.add_css_class("muted");
        messages_meta.set_hexpand(true);
        messages_meta.set_halign(gtk::Align::End);
        messages_head.append(&messages_meta);
        messages_card.append(&messages_head);
        messages_card.append(&muted_label(
            "One simple flow for every device: send a note to all linked PCs and the phone page. Notes from other PCs and the phone page show here live. Enter sends.",
        ));
        let messages_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let msg_scroll = gtk::ScrolledWindow::new();
        msg_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        msg_scroll.set_min_content_height(92);
        msg_scroll.set_child(Some(&messages_box));
        msg_scroll.add_css_class("output-frame");
        messages_card.append(&msg_scroll);
        let note_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let note_entry = gtk::Entry::new();
        note_entry.set_placeholder_text(Some("Message your desk (PCs and phone page)"));
        note_entry.set_hexpand(true);
        note_entry.set_max_length(500);
        let note_btn = gtk::Button::with_label("Send");
        note_btn.add_css_class("primary");
        note_btn.set_tooltip_text(Some("Send one note to every linked PC and the phone page."));
        note_row.append(&note_entry);
        note_row.append(&note_btn);
        messages_card.append(&note_row);

        // All devices card
        let devices_card = gtk::Box::new(gtk::Orientation::Vertical, 10);
        devices_card.add_css_class("card");
        let dev_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        dev_head.append(&card_title("All devices"));
        let devices_meta = gtk::Label::new(Some("Scanning network..."));
        devices_meta.add_css_class("muted");
        devices_meta.set_hexpand(true);
        devices_meta.set_halign(gtk::Align::End);
        dev_head.append(&devices_meta);
        devices_card.append(&dev_head);
        devices_card.append(&muted_label(
            "This PC, paired PCs, Wi-Fi phones and other devices in one list. Phones need no app. Use Find to ring or locate a phone, and Phone page to send prompts and notes from it.",
        ));

        let action_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let scan_btn = gtk::Button::with_label("Scan all");
        let ping_all_btn = gtk::Button::with_label("Ping all");
        let update_all_btn = gtk::Button::with_label("Update all");
        let repair_btn = gtk::Button::with_label("Repair this PC");
        let phone_btn = gtk::Button::with_label("Phone page");
        phone_btn.set_tooltip_text(Some(
            "Show the link and QR code for the phone page. Send prompts to the default agent from your phone.",
        ));
        action_bar.append(&scan_btn);
        action_bar.append(&ping_all_btn);
        action_bar.append(&update_all_btn);
        action_bar.append(&repair_btn);
        action_bar.append(&phone_btn);
        devices_card.append(&action_bar);

        let devices_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        devices_card.append(&devices_box);

        // Middle row: this PC + network
        let mid = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        mid.set_homogeneous(true);

        let local_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
        local_card.add_css_class("card");
        local_card.append(&card_title("This PC - device manager"));
        let local_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        local_card.append(&local_box);
        mid.append(&local_card);

        let net_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
        net_card.add_css_class("card");
        net_card.append(&card_title("Network manager"));
        let net_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
        net_card.append(&net_box);
        mid.append(&net_card);

        // Command runner card
        let cmd_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
        cmd_card.add_css_class("card");
        cmd_card.append(&card_title("Command runner"));
        cmd_card.append(&muted_label(
            "Commands run on this PC only as your user. Output stops after 15 seconds. Select Stop to end a command now.",
        ));

        let quick_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        cmd_card.append(&quick_row);

        let input_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let cmd_entry = gtk::Entry::new();
        cmd_entry.set_placeholder_text(Some("Command (for example: ip -brief addr)"));
        cmd_entry.set_hexpand(true);
        let run_btn = gtk::Button::with_label("Run");
        run_btn.add_css_class("primary");
        let stop_btn = gtk::Button::with_label("Stop");
        stop_btn.set_sensitive(false);
        input_row.append(&cmd_entry);
        input_row.append(&run_btn);
        input_row.append(&stop_btn);
        cmd_card.append(&input_row);

        let out_head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let output_title = gtk::Label::new(Some("No output yet."));
        output_title.add_css_class("out-title");
        output_title.set_xalign(0.0);
        output_title.set_hexpand(true);
        let copy_btn = gtk::Button::with_label("Copy output");
        let clear_btn = gtk::Button::with_label("Clear");
        out_head.append(&output_title);
        out_head.append(&copy_btn);
        out_head.append(&clear_btn);
        cmd_card.append(&out_head);

        let output_view = gtk::TextView::new();
        output_view.set_editable(false);
        output_view.set_cursor_visible(false);
        output_view.set_wrap_mode(gtk::WrapMode::WordChar);
        output_view.set_monospace(true);
        output_view.add_css_class("output");
        let out_scroll = gtk::ScrolledWindow::new();
        out_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        out_scroll.set_min_content_height(150);
        out_scroll.set_child(Some(&output_view));
        out_scroll.add_css_class("output-frame");
        cmd_card.append(&out_scroll);

        let page = gtk::Box::new(gtk::Orientation::Vertical, 14);
        page.set_margin_top(18);
        page.set_margin_bottom(18);
        page.set_margin_start(20);
        page.set_margin_end(20);
        page.append(&header);
        page.append(&activity);
        page.append(&messages_card);
        page.append(&devices_card);
        page.append(&mid);
        page.append(&cmd_card);

        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_hexpand(true);
        scroll.set_vexpand(true);
        scroll.set_child(Some(&page));
        window.set_child(Some(&scroll));

        let state = Rc::new(RefCell::new(State {
            _window: window,
            lan_exe: lan_exe.clone(),
            tx,
            devices_box,
            devices_meta,
            messages_box,
            messages_meta,
            local_box,
            net_box,
            pill,
            game_btn: game_btn.clone(),
            extras_btn: extras_btn.clone(),
            fix_btn: fix_btn.clone(),
            activity,
            note_entry: note_entry.clone(),
            output_title,
            output_view: output_view.clone(),
            run_btn: run_btn.clone(),
            stop_btn: stop_btn.clone(),
            action_buttons: vec![
                game_btn.clone(),
                extras_btn.clone(),
                refresh_btn.clone(),
                fix_btn.clone(),
                scan_btn.clone(),
                ping_all_btn.clone(),
                update_all_btn.clone(),
                repair_btn.clone(),
                note_btn.clone(),
            ],
            report: None,
            status: None,
            discover: None,
            messages: Vec::new(),
            busy: false,
            command_busy: false,
            refreshing: false,
            scanning: false,
            discover_due: false,
            last_scan: None,
            next_refresh: Instant::now(),
            active_pid: Arc::new(Mutex::new(None)),
        }));

        // Quick commands
        for (label, cmd) in quick_commands(&lan_exe.to_string_lossy()) {
            let btn = gtk::Button::with_label(label);
            let st = state.clone();
            btn.connect_clicked(move |_| run_local_command(&st, cmd.clone()));
            quick_row.append(&btn);
        }

        // Header buttons
        {
            let st = state.clone();
            game_btn.connect_clicked(move |_| start_game_mode(&st));
        }
        {
            let st = state.clone();
            extras_btn.connect_clicked(move |_| start_extras_toggle(&st));
        }
        {
            let st = state.clone();
            let exe = lan_exe.clone();
            keys_btn.connect_clicked(move |_| match Command::new(&exe).arg("keys").spawn() {
                Ok(_) => set_activity(&st, "Lan Mouse key sheet opened."),
                Err(e) => set_activity(&st, &format!("Could not open the key sheet: {e}")),
            });
        }
        {
            let st = state.clone();
            refresh_btn.connect_clicked(move |_| {
                {
                    let mut s = st.borrow_mut();
                    s.discover_due = true;
                    s.next_refresh = Instant::now();
                }
                set_activity(&st, "Refreshing devices and network...");
            });
        }
        {
            let st = state.clone();
            fix_btn.connect_clicked(move |_| start_ensure(&st));
        }
        {
            let exe = settings_exe.clone();
            let st = state.clone();
            settings_btn.connect_clicked(move |_| match Command::new(&exe).spawn() {
                Ok(_) => set_activity(&st, "Lan Mouse Settings opened."),
                Err(e) => set_activity(&st, &format!("Could not open Settings: {e}")),
            });
        }
        // All devices actions
        {
            let st = state.clone();
            scan_btn.connect_clicked(move |_| start_scan(&st));
        }
        {
            let st = state.clone();
            ping_all_btn.connect_clicked(move |_| start_ping_all(&st));
        }
        {
            let st = state.clone();
            update_all_btn.connect_clicked(move |_| start_update_all(&st));
        }
        {
            let st = state.clone();
            repair_btn.connect_clicked(move |_| start_ensure(&st));
        }
        {
            let st = state.clone();
            phone_btn.connect_clicked(move |_| open_phone_page(&st));
        }
        {
            let st = state.clone();
            note_btn.connect_clicked(move |_| start_note_all(&st));
        }
        {
            let st = state.clone();
            note_entry.connect_activate(move |_| start_note_all(&st));
        }
        // Tap F1 opens Options from anywhere in the window.
        {
            let st = state.clone();
            let key = gtk::EventControllerKey::new();
            key.set_propagation_phase(gtk::PropagationPhase::Capture);
            key.connect_key_pressed(move |_, keyval, _, _| {
                if keyval == gdk::Key::F1 {
                    open_options(&st);
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
            state.borrow()._window.add_controller(key);
        }
        // Command runner
        {
            let st = state.clone();
            let entry = cmd_entry.clone();
            run_btn.connect_clicked(move |_| {
                let cmd = entry.text().to_string();
                run_local_command(&st, cmd);
            });
        }
        {
            let st = state.clone();
            cmd_entry.connect_activate(move |entry| {
                let cmd = entry.text().to_string();
                run_local_command(&st, cmd);
            });
        }
        {
            let st = state.clone();
            stop_btn.connect_clicked(move |_| stop_local_command(&st));
        }
        {
            let st = state.clone();
            let view = output_view.clone();
            copy_btn.connect_clicked(move |_| {
                let buffer = view.buffer();
                let text = buffer
                    .text(&buffer.start_iter(), &buffer.end_iter(), false)
                    .to_string();
                copy_clipboard(&st, &text, "Command output");
            });
        }
        {
            let st = state.clone();
            let view = output_view.clone();
            clear_btn.connect_clicked(move |_| {
                view.buffer().set_text("");
                let s = st.borrow();
                s.output_title.remove_css_class("out-ok");
                s.output_title.remove_css_class("out-bad");
                s.output_title.set_text("No output yet.");
            });
        }

        // Poll worker messages on the GTK thread.
        {
            let st = state.clone();
            let rx = rx;
            glib::timeout_add_local(Duration::from_millis(120), move || {
                while let Ok(msg) = rx.try_recv() {
                    match msg {
                        Msg::Desk(desk) => on_desk(
                            &st,
                            desk.report,
                            desk.status,
                            desk.discover,
                            desk.messages,
                            desk.scanned,
                        ),
                        Msg::ActionDone {
                            title,
                            message,
                            ok,
                            output,
                            refresh_scan,
                            clear_note,
                        } => on_action_done(
                            &st,
                            title,
                            message,
                            ok,
                            output,
                            refresh_scan,
                            clear_note,
                        ),
                        Msg::CmdDone { title, ok, output } => on_cmd_done(&st, title, ok, output),
                    }
                }
                glib::ControlFlow::Continue
            });
        }
        {
            let st = state.clone();
            glib::timeout_add_seconds_local(1, move || {
                tick_refresh(&st);
                glib::ControlFlow::Continue
            });
        }

        render_all(&state);
        state.borrow()._window.present();
        tick_refresh(&state);
    }
}
