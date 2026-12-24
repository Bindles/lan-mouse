//! `lan-mouse options`: the panel opened by a single F1 tap.
//!
//! The panel switches **Game mode** (lock the mouse and keyboard to this PC
//! until turned off) and **Transfer mode** (the session extras switch: file
//! drag, drag process/window handoff, desk messages and the phone page).
//! Clipboard sync is always on and is not part of Transfer mode. The panel also
//! edits the drag process settings (JPEG quality, frames per second) and links
//! to Advanced settings, the key sheet and Command Center.
//!
//! Turning Transfer mode and window handoff ON always asks for explicit
//! confirmation. No single click or key press enables it. Linux opens a GTK
//! window. Windows opens a native dialog (Yes = Game mode, No = Transfer mode,
//! Cancel = close) and asks a second Yes/No question before turning handoff on.

use std::fs;
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
use std::{
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use clap::Args as ClapArgs;

use crate::handoff::HandoffConfig;

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct OptionsArgs {}

/// Snapshot of the live state from `lan-mouse status --json`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OptionsState {
    pub mouse_active: bool,
    pub game_mode: bool,
    pub transfer_mode: bool,
    /// drag process/window handoff is allowed now (Transfer mode or config)
    pub drag_allowed: bool,
    pub handoff_active: bool,
    pub peer: String,
    pub edge: String,
    pub allow: Vec<String>,
}

pub fn parse_status(json: &str) -> Option<OptionsState> {
    let v: serde_json::Value = serde_json::from_str(json.trim()).ok()?;
    let mouse_active = v["services"]["mouse_active"].as_bool().unwrap_or(false);
    let game_mode = v["game_mode"].as_bool().unwrap_or(false);
    let transfer_mode = v["extras"].as_bool().unwrap_or(false);
    let handoff_active = v["handoff"]["active"].as_bool().unwrap_or(false);
    let edge = v["handoff"]["edge"]
        .as_str()
        .filter(|s| !s.is_empty() && *s != "-")
        .unwrap_or("left")
        .to_string();
    let peer = v["handoff"]["peer"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            v["peer"]["name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .or_else(|| {
            v["peer"]["ip"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| "other PC".to_string());
    let allow = v["handoff"]["allow"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Some(OptionsState {
        mouse_active,
        game_mode,
        transfer_mode,
        drag_allowed: transfer_mode,
        handoff_active,
        peer,
        edge,
        allow,
    })
}

pub fn drag_status_text(state: &OptionsState) -> String {
    if state.drag_allowed {
        format!(
            "Window handoff: ON. File and process drag are ON. Hold F1 and drag an allowed window to the {} edge, or drag files there.",
            state.edge
        )
    } else {
        "Window handoff: OFF. File and process drag are OFF. Turn on Transfer mode and confirm to use them."
            .to_string()
    }
}

pub fn drag_detail_text(state: &OptionsState) -> String {
    format!(
        "Other PC: {}  -  Edge: {}  -  Handoff service: {}",
        state.peer,
        state.edge,
        if state.handoff_active {
            "running"
        } else {
            "stopped"
        }
    )
}

pub fn allow_summary(allow: &[String]) -> String {
    if allow.is_empty() {
        return "Allowed apps: (none)".to_string();
    }
    let shown: Vec<&str> = allow.iter().take(12).map(String::as_str).collect();
    if allow.len() > shown.len() {
        format!(
            "Allowed apps ({}): {} and {} more",
            allow.len(),
            shown.join(", "),
            allow.len() - shown.len()
        )
    } else {
        format!("Allowed apps ({}): {}", allow.len(), shown.join(", "))
    }
}

pub fn handoff_path() -> Option<PathBuf> {
    crate::config::default_config_path()
        .ok()
        .and_then(|path| path.parent().map(|dir| dir.join("handoff.toml")))
}

pub fn load_drag_settings(path: &Path) -> HandoffConfig {
    if let Ok(text) = fs::read_to_string(path) {
        if let Ok(cfg) = toml::from_str::<HandoffConfig>(&text) {
            return cfg;
        }
    }
    HandoffConfig::default()
}

/// Clamp and save JPEG quality and FPS. Other handoff settings stay as they are.
pub fn save_drag_settings(path: &Path, quality: u8, fps: u32) -> Result<HandoffConfig, String> {
    let mut cfg = load_drag_settings(path);
    cfg.jpeg_quality = quality.clamp(20, 98);
    cfg.max_fps = fps.clamp(1, 60);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
    }
    let body = toml::to_string_pretty(&cfg).map_err(|e| format!("encode handoff.toml: {e}"))?;
    fs::write(path, body).map_err(|e| format!("write handoff.toml: {e}"))?;
    Ok(cfg)
}

pub fn run(_args: OptionsArgs) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        show_window()
    }
    #[cfg(windows)]
    {
        show_windows_dialog()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        Err("the Options panel is not available on this OS yet".into())
    }
}

/// Open the Options panel in a new process or window (used by the F1 tap).
pub fn spawn_open() {
    #[cfg(target_os = "linux")]
    {
        use std::process::{Command, Stdio};
        let exe = crate::current_exe().unwrap_or_else(|_| PathBuf::from("lan-mouse"));
        if let Err(e) = Command::new(exe)
            .arg("options")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            log::warn!("could not open the Options panel: {e}");
        }
    }
    #[cfg(windows)]
    {
        let _ = std::thread::Builder::new()
            .name("lan-mouse-options".into())
            .spawn(|| {
                if let Err(e) = show_windows_dialog() {
                    log::warn!("could not open the Options panel: {e}");
                }
            });
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        log::info!("the Options panel is not available on this OS yet");
    }
}

#[cfg(windows)]
static WINDOWS_DIALOG_OPEN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DialogChoice {
    Yes,
    No,
    Cancel,
}

#[cfg(windows)]
fn run_self_command_windows(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(exe) = crate::current_exe() else {
        return false;
    };
    std::process::Command::new(exe)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(windows)]
fn read_status_windows() -> Option<OptionsState> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = crate::current_exe().ok()?;
    let out = std::process::Command::new(exe)
        .args(["status", "--json"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let mut state = parse_status(&String::from_utf8_lossy(&out.stdout))?;
    state.drag_allowed = state.transfer_mode;
    Some(state)
}

#[cfg(windows)]
fn message_box(text: &str) -> Result<DialogChoice, String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        IDCANCEL, IDNO, IDYES, MB_ICONINFORMATION, MB_YESNOCANCEL, MessageBoxW,
    };
    use windows::core::HSTRING;
    // SAFETY: plain message box with NUL-terminated HSTRING values and no pointers.
    let result = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from("Lan Mouse Options"),
            MB_YESNOCANCEL | MB_ICONINFORMATION,
        )
    };
    if result == IDYES {
        Ok(DialogChoice::Yes)
    } else if result == IDNO {
        Ok(DialogChoice::No)
    } else if result == IDCANCEL {
        Ok(DialogChoice::Cancel)
    } else {
        Err("the Options dialog could not open".into())
    }
}

#[cfg(windows)]
fn windows_options_text(state: &OptionsState) -> String {
    if !state.mouse_active {
        return "Lan Mouse is off.\r\n\r\nYes: start Lan Mouse\r\nNo or Cancel: close".to_string();
    }
    let game_action = if state.game_mode {
        "turn OFF"
    } else {
        "turn ON"
    };
    let transfer_action = if state.transfer_mode {
        "turn OFF"
    } else {
        "turn ON (asks to confirm)"
    };
    format!(
        "Clipboard: on (always on)\r\nMouse sharing: on\r\nGame mode: {}\r\nWindow handoff: {}\r\nTransfer mode: {}\r\n\r\nYes: {game_action} Game mode\r\nNo: {transfer_action} Window handoff and Transfer mode\r\nCancel: close",
        if state.game_mode { "ON" } else { "OFF" },
        if state.transfer_mode { "ON" } else { "OFF" },
        if state.transfer_mode { "ON" } else { "OFF" },
    )
}

#[cfg(windows)]
fn confirm_window_handoff() -> Result<bool, String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MessageBoxW,
    };
    use windows::core::HSTRING;
    // SAFETY: plain message box with NUL-terminated HSTRING values and no pointers.
    let result = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(
                "Turn on window handoff and Transfer mode?\r\n\r\nThis lets Lan Mouse share open windows and draw capture borders, share files, send messages and open the phone page for this session. Clipboard sync is already on.\r\n\r\nChoose Yes only if you want this now.",
            ),
            &HSTRING::from("Lan Mouse - Turn on window handoff"),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    };
    Ok(result == IDYES)
}

#[cfg(windows)]
fn show_windows_dialog() -> Result<(), String> {
    use std::sync::atomic::Ordering;
    if WINDOWS_DIALOG_OPEN.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let result = (|| {
        loop {
            let Some(state) = read_status_windows() else {
                message_box("Lan Mouse is not answering.\r\n\r\nClick Start Lan Mouse first.")?;
                return Ok(());
            };
            match message_box(&windows_options_text(&state))? {
                DialogChoice::Yes if !state.mouse_active => {
                    run_self_command_windows(&["start"]);
                }
                DialogChoice::Yes => {
                    let action = if state.game_mode { "off" } else { "on" };
                    run_self_command_windows(&["game", action]);
                }
                DialogChoice::No if !state.mouse_active => return Ok(()),
                DialogChoice::No if state.transfer_mode => {
                    run_self_command_windows(&[
                        "extras",
                        "off",
                        "--source",
                        "Windows Options dialog",
                    ]);
                }
                DialogChoice::No => {
                    if confirm_window_handoff()? {
                        run_self_command_windows(&[
                            "extras",
                            "on",
                            "--confirm",
                            "--source",
                            "Windows Options dialog",
                        ]);
                    }
                }
                DialogChoice::Cancel => return Ok(()),
            }
        }
    })();
    WINDOWS_DIALOG_OPEN.store(false, Ordering::SeqCst);
    result
}

#[cfg(target_os = "linux")]
fn self_command(args: &[String]) -> bool {
    let Ok(exe) = crate::current_exe() else {
        return false;
    };
    Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn run_self_background(args: Vec<String>) {
    let _ = std::thread::Builder::new()
        .name("lan-mouse-options-action".into())
        .spawn(move || {
            let _ = self_command(&args);
        });
}

#[cfg(target_os = "linux")]
fn read_status() -> Option<OptionsState> {
    let exe = crate::current_exe().ok()?;
    let out = Command::new(exe).args(["status", "--json"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let mut state = parse_status(&String::from_utf8_lossy(&out.stdout))?;
    state.drag_allowed = state.transfer_mode;
    Some(state)
}

#[cfg(target_os = "linux")]
fn find_binary(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let candidate = PathBuf::from(home).join(".local/bin").join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

#[cfg(target_os = "linux")]
fn sync_switch(sw: &gtk::Switch, syncing: &AtomicBool, value: bool) {
    if sw.is_active() != value {
        syncing.store(true, Ordering::SeqCst);
        sw.set_active(value);
        syncing.store(false, Ordering::SeqCst);
    }
}

/// Ask yes/no before turning on window handoff and Transfer mode. The default
/// button is Cancel, so Enter or a stray click does not enable it.
#[cfg(target_os = "linux")]
fn confirm_window_handoff(parent: &gtk::ApplicationWindow) {
    use gtk::prelude::*;
    let dialog = gtk::MessageDialog::new(
        Some(parent),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        gtk::MessageType::Warning,
        gtk::ButtonsType::None,
        "Turn on window handoff and Transfer mode?",
    );
    dialog.set_secondary_text(Some(
        "This lets Lan Mouse share open windows and draw capture borders, share files, send messages and open the phone page for this session. Clipboard sync is already on. Choose Turn on window handoff only if you want this now.",
    ));
    dialog.add_button("Cancel", gtk::ResponseType::Cancel);
    dialog.add_button("Turn on window handoff", gtk::ResponseType::Accept);
    dialog.set_default_response(gtk::ResponseType::Cancel);
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            run_self_background(vec![
                "extras".into(),
                "on".into(),
                "--confirm".into(),
                "--source".into(),
                "F1 Options panel".into(),
            ]);
        }
        dialog.close();
    });
    dialog.present();
}

#[cfg(target_os = "linux")]
fn save_drag_ui(quality: u8, fps: u32, notice: &gtk::Label) {
    let Some(path) = handoff_path() else {
        notice.set_text("Could not find the config folder.");
        return;
    };
    match save_drag_settings(&path, quality, fps) {
        Ok(cfg) => {
            notice.set_text(&format!(
                "Drag settings saved: quality {}, {} fps. The handoff service restarts to use them.",
                cfg.jpeg_quality, cfg.max_fps
            ));
            let _ = std::thread::Builder::new()
                .name("lan-mouse-handoff-restart".into())
                .spawn(|| {
                    let _ = Command::new("systemctl")
                        .args(["--user", "try-restart", "lan-mouse-handoff.service"])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                });
        }
        Err(e) => notice.set_text(&format!("Could not save drag settings: {e}")),
    }
}

#[cfg(target_os = "linux")]
fn wire_drag_spin(
    spin: &gtk::SpinButton,
    quality: bool,
    other: &gtk::SpinButton,
    notice: &gtk::Label,
) {
    let other = other.clone();
    let notice = notice.clone();
    spin.connect_value_changed(move |spin| {
        let (q, f) = if quality {
            (
                spin.value().round().clamp(20.0, 98.0) as u8,
                other.value().round().clamp(1.0, 60.0) as u32,
            )
        } else {
            (
                other.value().round().clamp(20.0, 98.0) as u8,
                spin.value().round().clamp(1.0, 60.0) as u32,
            )
        };
        save_drag_ui(q, f, &notice);
    });
}

#[cfg(target_os = "linux")]
fn show_window() -> Result<(), String> {
    use gtk::prelude::*;
    use std::cell::Cell;
    use std::rc::Rc;

    gtk::init().map_err(|e| format!("gtk init: {e}"))?;
    let css = gtk::CssProvider::new();
    css.load_from_data(
        r#"
        window.options-window { background: #0d1117; color: #e6e8eb; }
        .opt-root { padding: 22px 24px 18px 24px; }
        .opt-kicker { font-size: 11px; font-weight: 700; letter-spacing: 0.12em; color: #60a5fa; }
        .opt-title { font-size: 26px; font-weight: 800; color: #f4f6f8; }
        .opt-status { font-size: 12px; color: #a9b2c3; }
        .opt-section { font-size: 12px; font-weight: 700; letter-spacing: 0.08em; color: #8b93a1; }
        .opt-card { background: #171b22; border: 1px solid #232a36; border-radius: 14px; padding: 14px; }
        .opt-card-on { border-color: #2c6a4a; background-color: #12251b; }
        .opt-danger-card { border-color: #b91c1c; background-color: #2a1517; }
        .opt-card-title { font-size: 16px; font-weight: 700; color: #f4f6f8; }
        .opt-desc { font-size: 13px; color: #cdd3de; }
        .opt-hint { font-size: 12px; color: #8b93a1; }
        .opt-note { font-size: 12px; color: #60a5fa; }
        .opt-danger { color: #ff6b6b; font-weight: 700; }
        .opt-btn { background: #202531; border: 1px solid #2c3340; border-radius: 9px; color: #e6e8eb; padding: 7px 12px; font-size: 13px; }
        .opt-btn:hover { background: #2b3344; }
        .opt-btn-primary { background: #2563eb; border: 1px solid #3b82f6; border-radius: 9px; color: #ffffff; font-weight: 700; padding: 8px 14px; font-size: 13px; }
        .opt-btn-primary:hover { background: #1d4ed8; }
        "#,
    );
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let app = gtk::Application::builder()
        .application_id("de.feschber.LanMouse.Options")
        .build();
    let built = Rc::new(Cell::new(false));
    app.connect_activate(move |app| {
        if built.get() {
            if let Some(window) = app.active_window() {
                window.present();
            }
            return;
        }
        built.set(true);

        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Lan Mouse Options")
            .default_width(620)
            .default_height(780)
            .build();
        window.add_css_class("options-window");

        let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
        root.add_css_class("opt-root");
        let kicker = gtk::Label::new(Some("LAN MOUSE"));
        kicker.add_css_class("opt-kicker");
        kicker.set_xalign(0.0);
        let title = gtk::Label::new(Some("Options"));
        title.add_css_class("opt-title");
        title.set_xalign(0.0);
        let status_label = gtk::Label::new(Some("Reading state..."));
        status_label.add_css_class("opt-status");
        status_label.set_xalign(0.0);
        status_label.set_wrap(true);
        root.append(&kicker);
        root.append(&title);
        root.append(&status_label);

        let start_btn = gtk::Button::with_label("Start Lan Mouse");
        start_btn.add_css_class("opt-btn-primary");
        start_btn.set_halign(gtk::Align::Start);
        start_btn.set_visible(false);
        root.append(&start_btn);

        // Game mode card
        let game_card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        game_card.add_css_class("opt-card");
        let game_head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let game_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
        game_text.set_hexpand(true);
        let game_title = gtk::Label::new(Some("Lock mouse (Game mode)"));
        game_title.add_css_class("opt-card-title");
        game_title.set_xalign(0.0);
        let game_desc = gtk::Label::new(Some(
            "Lock the mouse and keyboard to this PC. Press Super+Alt+F4 or use this switch. Stays on until you turn it off.",
        ));
        game_desc.add_css_class("opt-desc");
        game_desc.set_xalign(0.0);
        game_desc.set_wrap(true);
        game_text.append(&game_title);
        game_text.append(&game_desc);
        let game_switch = gtk::Switch::new();
        game_switch.set_valign(gtk::Align::Center);
        game_switch.set_tooltip_text(Some(
            "Turn the mouse lock on or off. Same as Super+Alt+F4. Tap F1 opens Options.",
        ));
        game_head.append(&game_text);
        game_head.append(&game_switch);
        let game_state = gtk::Label::new(Some("Off"));
        game_state.add_css_class("opt-hint");
        game_state.set_xalign(0.0);
        game_state.set_wrap(true);
        game_card.append(&game_head);
        game_card.append(&game_state);
        root.append(&game_card);

        // Transfer mode card
        let transfer_card = gtk::Box::new(gtk::Orientation::Vertical, 6);
        transfer_card.add_css_class("opt-card");
        let transfer_head = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let transfer_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
        transfer_text.set_hexpand(true);
        let transfer_title = gtk::Label::new(Some("Transfer mode: files, handoff and phone"));
        transfer_title.add_css_class("opt-card-title");
        transfer_title.set_xalign(0.0);
        let transfer_desc = gtk::Label::new(Some(
            "Clipboard sync is always on. Turn on to allow file drag, window handoff, desk messages and the phone page for this session. Off by default.",
        ));
        transfer_desc.add_css_class("opt-desc");
        transfer_desc.set_xalign(0.0);
        transfer_desc.set_wrap(true);
        transfer_text.append(&transfer_title);
        transfer_text.append(&transfer_desc);
        let transfer_switch = gtk::Switch::new();
        transfer_switch.set_valign(gtk::Align::Center);
        transfer_switch.set_tooltip_text(Some("Turn Transfer mode on or off. Off by default."));
        transfer_head.append(&transfer_text);
        transfer_head.append(&transfer_switch);
        let transfer_state = gtk::Label::new(Some("Off"));
        transfer_state.add_css_class("opt-hint");
        transfer_state.set_xalign(0.0);
        transfer_state.set_wrap(true);
        let handoff_label = gtk::Label::new(Some("Window handoff: OFF"));
        handoff_label.add_css_class("opt-hint");
        handoff_label.set_xalign(0.0);
        handoff_label.set_wrap(true);
        transfer_card.append(&transfer_head);
        transfer_card.append(&handoff_label);
        transfer_card.append(&transfer_state);
        root.append(&transfer_card);

        // Drag process and advanced settings
        let section = gtk::Label::new(Some("DRAG PROCESS AND ADVANCED SETTINGS"));
        section.add_css_class("opt-section");
        section.set_xalign(0.0);
        root.append(&section);

        let drag_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
        drag_card.add_css_class("opt-card");
        let drag_title = gtk::Label::new(Some("Drag process or window to the other PC"));
        drag_title.add_css_class("opt-card-title");
        drag_title.set_xalign(0.0);
        let drag_status = gtk::Label::new(Some("Reading state..."));
        drag_status.add_css_class("opt-desc");
        drag_status.set_xalign(0.0);
        drag_status.set_wrap(true);
        let drag_detail = gtk::Label::new(Some(""));
        drag_detail.add_css_class("opt-hint");
        drag_detail.set_xalign(0.0);
        drag_detail.set_wrap(true);
        drag_card.append(&drag_title);
        drag_card.append(&drag_status);
        drag_card.append(&drag_detail);

        let initial_cfg = handoff_path()
            .map(|path| load_drag_settings(&path))
            .unwrap_or_default();
        let quality_spin = gtk::SpinButton::with_range(20.0, 98.0, 1.0);
        quality_spin.set_numeric(true);
        quality_spin.set_digits(0);
        quality_spin.set_increments(1.0, 5.0);
        quality_spin.set_value(initial_cfg.jpeg_quality.clamp(20, 98) as f64);
        let fps_spin = gtk::SpinButton::with_range(1.0, 60.0, 1.0);
        fps_spin.set_numeric(true);
        fps_spin.set_digits(0);
        fps_spin.set_increments(1.0, 5.0);
        fps_spin.set_value(initial_cfg.max_fps.clamp(1, 60) as f64);

        let quality_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let quality_label = gtk::Label::new(Some("JPEG quality (20-98)"));
        quality_label.add_css_class("opt-desc");
        quality_label.set_xalign(0.0);
        quality_label.set_hexpand(true);
        quality_row.append(&quality_label);
        quality_row.append(&quality_spin);
        let fps_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let fps_label = gtk::Label::new(Some("Frames per second (1-60)"));
        fps_label.add_css_class("opt-desc");
        fps_label.set_xalign(0.0);
        fps_label.set_hexpand(true);
        fps_row.append(&fps_label);
        fps_row.append(&fps_spin);
        drag_card.append(&quality_row);
        drag_card.append(&fps_row);

        let allow_label = gtk::Label::new(Some("Allowed apps: ..."));
        allow_label.add_css_class("opt-hint");
        allow_label.set_xalign(0.0);
        allow_label.set_wrap(true);
        drag_card.append(&allow_label);

        let links_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let advanced_btn = gtk::Button::with_label("Advanced settings");
        advanced_btn.add_css_class("opt-btn");
        advanced_btn.set_tooltip_text(Some(
            "Open the full Lan Mouse settings in Advanced view: screens, authorized devices and drag process.",
        ));
        let keys_btn = gtk::Button::with_label("Key sheet");
        keys_btn.add_css_class("opt-btn");
        let command_btn = gtk::Button::with_label("Command Center");
        command_btn.add_css_class("opt-btn");
        links_row.append(&advanced_btn);
        links_row.append(&keys_btn);
        links_row.append(&command_btn);
        drag_card.append(&links_row);
        root.append(&drag_card);

        let notice = gtk::Label::new(Some(""));
        notice.add_css_class("opt-note");
        notice.set_xalign(0.0);
        notice.set_wrap(true);
        root.append(&notice);

        let footer_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let foot = gtk::Label::new(Some(
            "Tap F1: Options  |  F1 + drag window: send it (Transfer mode on)  |  SUPER + F1: key sheet  |  Esc: close",
        ));
        foot.add_css_class("opt-hint");
        foot.set_xalign(0.0);
        foot.set_wrap(true);
        foot.set_hexpand(true);
        let close_btn = gtk::Button::with_label("Close");
        close_btn.add_css_class("opt-btn");
        footer_row.append(&foot);
        footer_row.append(&close_btn);
        root.append(&footer_row);

        let scroll = gtk::ScrolledWindow::new();
        scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroll.set_child(Some(&root));
        window.set_child(Some(&scroll));

        let syncing = Arc::new(AtomicBool::new(false));
        {
            let syncing = syncing.clone();
            game_switch.connect_state_set(move |_, want| {
                if !syncing.load(Ordering::SeqCst) {
                    run_self_background(vec![
                        "game".into(),
                        if want { "on" } else { "off" }.into(),
                    ]);
                }
                gtk::glib::Propagation::Proceed
            });
        }
        {
            let syncing = syncing.clone();
            let window_for_transfer = window.clone();
            transfer_switch.connect_state_set(move |_, want| {
                if syncing.load(Ordering::SeqCst) {
                    return gtk::glib::Propagation::Proceed;
                }
                if want {
                    // Never enable from the switch itself: ask first, then
                    // let the status poll show the confirmed state.
                    confirm_window_handoff(&window_for_transfer);
                    return gtk::glib::Propagation::Stop;
                }
                run_self_background(vec![
                    "extras".into(),
                    "off".into(),
                    "--source".into(),
                    "F1 Options panel".into(),
                ]);
                gtk::glib::Propagation::Proceed
            });
        }
        wire_drag_spin(&quality_spin, true, &fps_spin, &notice);
        wire_drag_spin(&fps_spin, false, &quality_spin, &notice);

        let action_notice: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        {
            let status_label = status_label.clone();
            let action_notice = action_notice.clone();
            start_btn.connect_clicked(move |button| {
                button.set_sensitive(false);
                status_label.set_text("Starting Lan Mouse...");
                let action_notice = action_notice.clone();
                let _ = std::thread::Builder::new()
                    .name("lan-mouse-options-start".into())
                    .spawn(move || {
                        let ok = self_command(&["start".into()]);
                        if let Ok(mut guard) = action_notice.lock() {
                            *guard = Some(if ok {
                                "Lan Mouse start checked. Reconnecting...".to_string()
                            } else {
                                "Could not start Lan Mouse. Try again in a moment.".to_string()
                            });
                        }
                    });
            });
        }
        {
            let notice = notice.clone();
            advanced_btn.connect_clicked(move |_| {
                let Some(exe) = find_binary("lan-mouse-ui") else {
                    notice.set_text("Could not find lan-mouse-ui. Install the Settings app first.");
                    return;
                };
                match Command::new(exe).arg("--advanced").spawn() {
                    Ok(_) => notice.set_text("Advanced settings opened."),
                    Err(e) => notice.set_text(&format!("Could not open Advanced settings: {e}")),
                }
            });
        }
        {
            let notice = notice.clone();
            keys_btn.connect_clicked(move |_| {
                if !self_command(&["keys".into()]) {
                    notice.set_text("Could not open the key sheet.");
                }
            });
        }
        {
            let notice = notice.clone();
            command_btn.connect_clicked(move |_| {
                let Some(exe) = find_binary("lan-mouse-command-center") else {
                    notice.set_text("Could not find lan-mouse-command-center.");
                    return;
                };
                match Command::new(exe).spawn() {
                    Ok(_) => notice.set_text("Command Center opened."),
                    Err(e) => notice.set_text(&format!("Could not open Command Center: {e}")),
                }
            });
        }
        {
            let window = window.clone();
            close_btn.connect_clicked(move |_| window.close());
        }

        let stop = Arc::new(AtomicBool::new(false));
        {
            let stop = stop.clone();
            window.connect_close_request(move |_| {
                stop.store(true, Ordering::SeqCst);
                gtk::glib::Propagation::Proceed
            });
        }
        {
            let win_for_key = window.clone();
            let key = gtk::EventControllerKey::new();
            key.set_propagation_phase(gtk::PropagationPhase::Capture);
            key.connect_key_pressed(move |_, keyval, _, _| {
                if keyval == gtk::gdk::Key::Escape {
                    win_for_key.close();
                    gtk::glib::Propagation::Stop
                } else {
                    gtk::glib::Propagation::Proceed
                }
            });
            window.add_controller(key);
        }

        let latest: Arc<Mutex<Option<OptionsState>>> = Arc::new(Mutex::new(None));
        {
            let latest = latest.clone();
            let stop = stop.clone();
            let _ = std::thread::Builder::new()
                .name("lan-mouse-options-poll".into())
                .spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        let state = read_status();
                        if let Ok(mut guard) = latest.lock() {
                            *guard = state;
                        }
                        // Status is also read by the GTK timer; 1 s keeps the
                        // panel responsive without spawning a process every 500 ms.
                        for _ in 0..10 {
                            if stop.load(Ordering::Relaxed) {
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                });
        }

        {
            let latest = latest.clone();
            let syncing = syncing.clone();
            let stop = stop.clone();
            let action_notice = action_notice.clone();
            let notice = notice.clone();
            let status_label = status_label.clone();
            let game_switch = game_switch.clone();
            let game_state = game_state.clone();
            let game_card = game_card.clone();
            let transfer_switch = transfer_switch.clone();
            let transfer_state = transfer_state.clone();
            let handoff_label = handoff_label.clone();
            let transfer_card = transfer_card.clone();
            let drag_status = drag_status.clone();
            let drag_detail = drag_detail.clone();
            let allow_label = allow_label.clone();
            let start_btn = start_btn.clone();
            gtk::glib::timeout_add_local(Duration::from_millis(200), move || {
                if stop.load(Ordering::Relaxed) {
                    return gtk::glib::ControlFlow::Break;
                }
                if let Ok(mut guard) = action_notice.lock() {
                    if let Some(message) = guard.take() {
                        notice.set_text(&message);
                    }
                }
                let snapshot = latest.lock().ok().and_then(|guard| guard.clone());
                let Some(state) = snapshot else {
                    status_label.set_text("Waiting for Lan Mouse...");
                    return gtk::glib::ControlFlow::Continue;
                };
                status_label.set_text(&format!(
                    "Clipboard: on   |   Mouse sharing: {}   |   Game mode: {}   |   Window handoff: {}   |   Transfer mode: {}",
                    if state.mouse_active { "on" } else { "off" },
                    if state.game_mode { "ON" } else { "OFF" },
                    if state.transfer_mode { "ON" } else { "OFF" },
                    if state.transfer_mode { "ON" } else { "OFF" }
                ));
                if state.transfer_mode {
                    status_label.add_css_class("opt-danger");
                } else {
                    status_label.remove_css_class("opt-danger");
                }
                sync_switch(&game_switch, &syncing, state.game_mode);
                sync_switch(&transfer_switch, &syncing, state.transfer_mode);
                game_switch.set_sensitive(state.mouse_active);
                if state.game_mode {
                    game_card.add_css_class("opt-card-on");
                } else {
                    game_card.remove_css_class("opt-card-on");
                }
                if state.transfer_mode {
                    transfer_card.add_css_class("opt-card-on");
                    transfer_card.add_css_class("opt-danger-card");
                    handoff_label.set_text("Window handoff: ON");
                    handoff_label.remove_css_class("opt-hint");
                    handoff_label.add_css_class("opt-danger");
                } else {
                    transfer_card.remove_css_class("opt-card-on");
                    transfer_card.remove_css_class("opt-danger-card");
                    handoff_label.set_text("Window handoff: OFF");
                    handoff_label.remove_css_class("opt-danger");
                    handoff_label.add_css_class("opt-hint");
                }
                game_state.set_text(if !state.mouse_active {
                    "Lan Mouse is off. Start it first to use Game mode."
                } else if state.game_mode {
                    "On. The mouse and keyboard stay on this PC until you turn this off."
                } else {
                    "Off. Turn on to lock the mouse and keyboard to this PC."
                });
                transfer_state.set_text(if state.transfer_mode {
                    "Window handoff: ON. File drag, messages and the phone page are ON for this session. Clipboard sync is always on. Run lan-mouse start to turn extras off."
                } else {
                    "Window handoff: OFF. File drag, messages, the phone page and handoff stay off. Clipboard sync is always on. Turning extras on asks for confirmation."
                });
                drag_status.set_text(&drag_status_text(&state));
                drag_detail.set_text(&drag_detail_text(&state));
                allow_label.set_text(&allow_summary(&state.allow));
                start_btn.set_visible(!state.mouse_active);
                start_btn.set_sensitive(true);
                gtk::glib::ControlFlow::Continue
            });
        }

        window.present();
    });
    // Do not pass Lan Mouse global flags (for example --config) to GTK.
    let _ = app.run_with_args::<&str>(&[]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_status_reads_modes_and_drag_info() {
        let json = r#"{
            "schema": 2,
            "services": {"mouse_active": true, "handoff_active": true},
            "peer": {"name": "ASUS-TUF-Z790", "ip": "10.0.0.184", "edge": "left"},
            "game_mode": true,
            "extras": true,
            "handoff": {
                "active": true,
                "peer": "10.0.0.184",
                "edge": "left",
                "allow": ["foot", "alacritty"]
            }
        }"#;
        let state = parse_status(json).unwrap();
        assert!(state.mouse_active);
        assert!(state.game_mode);
        assert!(state.transfer_mode);
        assert!(state.drag_allowed);
        assert!(state.handoff_active);
        assert_eq!(state.edge, "left");
        assert_eq!(state.peer, "10.0.0.184");
        assert_eq!(
            state.allow,
            vec!["foot".to_string(), "alacritty".to_string()]
        );
        assert!(drag_status_text(&state).contains("Hold F1"));
        assert!(drag_detail_text(&state).contains("left"));
        assert!(allow_summary(&state.allow).contains("foot"));
        assert!(parse_status("not json").is_none());
    }

    #[test]
    fn drag_text_follows_transfer_mode() {
        let mut state = OptionsState {
            transfer_mode: false,
            drag_allowed: false,
            edge: "right".into(),
            ..Default::default()
        };
        assert!(drag_status_text(&state).contains("Turn on Transfer mode"));
        assert!(drag_status_text(&state).contains("OFF"));
        state.transfer_mode = true;
        state.drag_allowed = true;
        assert!(drag_status_text(&state).contains("right edge"));
    }

    #[test]
    fn drag_settings_keep_other_fields_and_clamp() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "lan-mouse-options-test-{}-{nanos}",
            std::process::id()
        ));
        let path = dir.join("handoff.toml");
        fs::create_dir_all(&dir).unwrap();
        let original = "allow = [\"foot\", \"kitty\"]\npeer_ip = \"10.0.0.184\"\noffer_port = 4243\nedge = \"left\"\njpeg_quality = 70\nmax_fps = 15\n";
        fs::write(&path, original).unwrap();
        let saved = save_drag_settings(&path, 200, 0).unwrap();
        assert_eq!(saved.jpeg_quality, 98);
        assert_eq!(saved.max_fps, 1);
        let text = fs::read_to_string(&path).unwrap();
        let reloaded: HandoffConfig = toml::from_str(&text).unwrap();
        assert_eq!(reloaded.jpeg_quality, 98);
        assert_eq!(reloaded.max_fps, 1);
        assert_eq!(reloaded.edge.as_deref(), Some("left"));
        assert_eq!(reloaded.peer_ip.as_deref(), Some("10.0.0.184"));
        assert_eq!(
            reloaded.allow,
            vec!["foot".to_string(), "kitty".to_string()]
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
