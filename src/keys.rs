//! `lan-mouse keys`: a compact key sheet in the style of Omarchy's key menu.
//!
//! `lan-mouse keys --print` prints the sheet to the terminal and
//! `lan-mouse keys --json` prints it as JSON. Without flags it opens a dark
//! GTK window and closes on Escape.

use clap::Args as ClapArgs;

use crate::extras;

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct KeysArgs {
    /// print the key sheet to the terminal instead of opening a window
    #[arg(long)]
    pub print: bool,
    /// print machine-readable JSON
    #[arg(long)]
    pub json: bool,
}

pub fn key_rows(extras_on: bool, locked: Option<bool>) -> Vec<(&'static str, &'static str)> {
    let lock_mode = match locked {
        Some(true) => "Mouse is locked to this PC now.",
        Some(false) => "Mouse can move between PCs now.",
        None => "Click Start Lan Mouse first to use the mouse hotkeys.",
    };
    let extras_mode = if extras_on {
        "Transfer mode is ON now. Hold F1 to turn it off."
    } else {
        "Turn Transfer mode ON: file drag, desk messages, phone page, drag process/window handoff. Hold again to turn it off."
    };
    vec![
        ("F1 (tap)", lock_mode),
        ("F1 (hold)", extras_mode),
        (
            "F1 (long hold)",
            "Open Options: game mode, transfer mode and drag process settings.",
        ),
        (
            "F1 + drag window",
            "Send that window to the other PC (only while Transfer mode is on).",
        ),
        (
            "Hold F1 at edge + drag files",
            "Drop files on the other PC (only while Transfer mode is on).",
        ),
        ("SUPER + F1", "Open this key sheet."),
        ("SUPER + K", "Open all Omarchy keys."),
        (
            "Clipboard",
            "Copies are shared with linked PCs by default. Everything else needs Transfer mode on.",
        ),
    ]
}

pub fn keys_json(extras_on: bool, locked: Option<bool>) -> String {
    let keys: Vec<serde_json::Value> = key_rows(extras_on, locked)
        .into_iter()
        .map(|(key, action)| serde_json::json!({"keys": key, "action": action}))
        .collect();
    serde_json::json!({
        "extras": extras_on,
        "game_mode": locked,
        "keys": keys,
    })
    .to_string()
}

pub fn keys_text(extras_on: bool, locked: Option<bool>) -> String {
    let mut out = String::new();
    out.push_str("LAN MOUSE KEYS\n");
    out.push_str(&format!(
        "Transfer mode: {}   Mouse lock: {}\n\n",
        if extras_on { "ON" } else { "OFF" },
        match locked {
            Some(true) => "ON",
            Some(false) => "OFF",
            None => "Lan Mouse is off",
        }
    ));
    for (key, action) in key_rows(extras_on, locked) {
        out.push_str(&format!("  {key:<28} {action}\n"));
    }
    out
}

pub async fn run(args: KeysArgs) -> Result<(), String> {
    let extras_on = extras::is_on();
    let locked = crate::game::query_state().await;
    if args.json {
        println!("{}", keys_json(extras_on, locked));
        return Ok(());
    }
    if args.print {
        print!("{}", keys_text(extras_on, locked));
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        if show_window(extras_on, locked).is_ok() {
            return Ok(());
        }
    }
    print!("{}", keys_text(extras_on, locked));
    Ok(())
}

#[cfg(target_os = "linux")]
fn show_window(extras_on: bool, locked: Option<bool>) -> Result<(), String> {
    use gtk::prelude::*;
    use std::cell::Cell;
    use std::rc::Rc;

    gtk::init().map_err(|e| format!("gtk init: {e}"))?;
    let css = gtk::CssProvider::new();
    css.load_from_data(
        r#"
        window.keys-window { background: #0d1117; color: #e6e8eb; }
        .keys-root { padding: 22px 24px 18px 24px; }
        .keys-kicker { font-size: 11px; font-weight: 700; letter-spacing: 0.12em; color: #60a5fa; }
        .keys-title { font-size: 26px; font-weight: 800; color: #f4f6f8; }
        .keys-status { font-size: 12px; color: #a9b2c3; }
        .keys-status-on { color: #3ddc84; font-weight: 700; }
        .keys-status-off { color: #f0a24b; font-weight: 700; }
        .keys-row { background: #171b22; border: 1px solid #232a36; border-radius: 12px; padding: 10px 12px; }
        .keycap { background: #1f2937; border: 1px solid #3b4759; border-radius: 8px; color: #e6e8eb; font-weight: 700; font-size: 13px; padding: 4px 10px; }
        .key-action { color: #cdd3de; font-size: 13px; }
        .keys-foot { color: #8b93a1; font-size: 12px; }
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
        .application_id("de.feschber.LanMouse.Keys")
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
            .title("Lan Mouse keys")
            .default_width(640)
            .default_height(540)
            .build();
        window.add_css_class("keys-window");
        let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
        root.add_css_class("keys-root");
        let kicker = gtk::Label::new(Some("LAN MOUSE"));
        kicker.add_css_class("keys-kicker");
        kicker.set_xalign(0.0);
        let title = gtk::Label::new(Some("Keys"));
        title.add_css_class("keys-title");
        title.set_xalign(0.0);
        let status = gtk::Label::new(Some(&format!(
            "Transfer mode: {}   |   Mouse lock: {}",
            if extras_on { "ON" } else { "OFF" },
            match locked {
                Some(true) => "ON - mouse stays on this PC",
                Some(false) => "OFF - mouse can move between PCs",
                None => "Lan Mouse is off",
            }
        )));
        status.add_css_class("keys-status");
        status.add_css_class(if extras_on {
            "keys-status-on"
        } else {
            "keys-status-off"
        });
        status.set_xalign(0.0);
        root.append(&kicker);
        root.append(&title);
        root.append(&status);
        for (key, action) in key_rows(extras_on, locked) {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
            row.add_css_class("keys-row");
            let key_label = gtk::Label::new(Some(key));
            key_label.add_css_class("keycap");
            key_label.set_valign(gtk::Align::Start);
            key_label.set_size_request(210, -1);
            let action_label = gtk::Label::new(Some(action));
            action_label.add_css_class("key-action");
            action_label.set_xalign(0.0);
            action_label.set_wrap(true);
            action_label.set_hexpand(true);
            row.append(&key_label);
            row.append(&action_label);
            root.append(&row);
        }
        let foot = gtk::Label::new(Some(
            "Tap F1: lock mouse to this PC  |  Hold F1: Transfer mode on/off  |  Hold F1 longer: Options  |  SUPER + F1: this sheet  |  Esc: close",
        ));
        foot.add_css_class("keys-foot");
        foot.set_xalign(0.0);
        foot.set_wrap(true);
        root.append(&foot);
        window.set_child(Some(&root));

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
    fn sheet_lists_f1_and_cheat_sheet_keys() {
        let rows = key_rows(false, Some(false));
        assert!(rows.iter().any(|(k, _)| *k == "F1 (tap)"));
        assert!(rows.iter().any(|(k, _)| *k == "F1 (hold)"));
        assert!(rows.iter().any(|(k, _)| *k == "F1 (long hold)"));
        assert!(rows.iter().any(|(k, _)| *k == "SUPER + F1"));
        assert!(keys_text(true, Some(true)).contains("Transfer mode: ON"));
        let json: serde_json::Value = serde_json::from_str(&keys_json(false, None)).unwrap();
        assert_eq!(json["extras"], false);
        assert!(json["keys"].as_array().unwrap().len() >= 4);
    }
}
