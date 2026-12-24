//! Handles the global F1 bindings.
//!
//! Tap F1: open the Options panel (game mode, transfer mode, drag settings).
//! Hold F1 while dragging a window: keep it as a handoff gesture; releasing
//! F1 after a drag does not open Options. The handoff watcher uses the held
//! F1 state only to send a window when Transfer mode is on.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::{Args as ClapArgs, ValueEnum};

use crate::extras::{F1_DOWN_FILE, F1_FIRED_FILE, F1_HELD_FILE};

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum HotkeyPhase {
    Down,
    Up,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct HotkeyArgs {
    /// key name (only f1 is supported)
    pub key: String,
    /// down or up
    #[arg(value_enum)]
    pub phase: HotkeyPhase,
}

/// What a released F1 press does: open Options for a simple tap, or nothing
/// when the press was part of an F1 + drag gesture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReleaseAction {
    None,
    Options,
}

pub fn release_action(pressed: bool, gesture: bool, left_down: bool) -> ReleaseAction {
    if pressed && !gesture && !left_down {
        ReleaseAction::Options
    } else {
        ReleaseAction::None
    }
}

fn flag_path(name: &str) -> PathBuf {
    crate::runtime_state_path(name)
}

fn read_flag(name: &str) -> Option<String> {
    fs::read_to_string(flag_path(name))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn write_flag(name: &str, value: &str) {
    let _ = fs::write(flag_path(name), value);
}

fn remove_flag(name: &str) {
    let _ = fs::remove_file(flag_path(name));
}

fn nonce() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{}-{ms}", std::process::id())
}

fn left_button_down() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        // SAFETY: plain key-state query, no pointers.
        unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 }
    }
    #[cfg(not(windows))]
    {
        fs::read_to_string(crate::runtime_state_path("lan-mouse-left"))
            .map(|s| s.trim() == "1")
            .unwrap_or(false)
    }
}

fn mark_gesture(token: &str) {
    write_flag(F1_FIRED_FILE, &format!("gesture:{token}"));
}

pub async fn run(args: HotkeyArgs) -> Result<(), String> {
    if !args.key.eq_ignore_ascii_case("f1") {
        return Err("only F1 has a Lan Mouse hotkey".into());
    }
    match args.phase {
        HotkeyPhase::Down => down().await,
        HotkeyPhase::Up => up().await,
    }
    Ok(())
}

async fn down() {
    let token = nonce();
    // Write the held flag first: `up` treats a press as real once the down
    // file exists and may run before this process finishes.
    write_flag(F1_HELD_FILE, "1");
    write_flag(F1_DOWN_FILE, &token);
    remove_flag(F1_FIRED_FILE);
    if left_button_down() {
        // F1 is held during a window drag. Keep the handoff gesture state so
        // the release does not open Options under the user's hand.
        mark_gesture(&token);
    }

    // Keep the held marker alive while F1 is down and notice a window drag
    // that starts after F1 went down. Clear stale flags if the release binding
    // never arrives (for example after a compositor reload).
    for _ in 0..1200 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if read_flag(F1_DOWN_FILE).as_deref() != Some(token.as_str())
            || read_flag(F1_HELD_FILE).as_deref() != Some("1")
        {
            return;
        }
        if left_button_down() {
            mark_gesture(&token);
        }
    }
    if read_flag(F1_DOWN_FILE).as_deref() == Some(token.as_str()) {
        write_flag(F1_HELD_FILE, "0");
        remove_flag(F1_DOWN_FILE);
        remove_flag(F1_FIRED_FILE);
    }
}

async fn up() {
    write_flag(F1_HELD_FILE, "0");
    // The press and release processes start at the same time. A quick tap can
    // run `up` before `down` has written the down file, so wait briefly for it.
    let mut pressed = read_flag(F1_DOWN_FILE);
    for _ in 0..25 {
        if pressed.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        pressed = read_flag(F1_DOWN_FILE);
    }
    let fired = read_flag(F1_FIRED_FILE);
    remove_flag(F1_DOWN_FILE);
    remove_flag(F1_FIRED_FILE);

    // Release without a matching press (for example after a config reload).
    let Some(_) = pressed else {
        return;
    };
    let gesture = fired.is_some();
    if release_action(true, gesture, left_button_down()) == ReleaseAction::Options {
        crate::options::spawn_open();
    }
}

// ---------------- Windows global F1 listener ----------------
// The Windows daemon gets physical F1 events from the input-capture keyboard
// hook. The callback only sends to a channel; all state changes run on this
// thread.

#[cfg(windows)]
fn windows_listener_loop(rx: std::sync::mpsc::Receiver<bool>) {
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Instant;

    let mut down: Option<(String, Instant)> = None;
    let mut gesture = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(true) => {
                if down.is_none() {
                    let token = nonce();
                    write_flag(F1_DOWN_FILE, &token);
                    write_flag(F1_HELD_FILE, "1");
                    remove_flag(F1_FIRED_FILE);
                    gesture = left_button_down();
                    if gesture {
                        mark_gesture(&token);
                    }
                    down = Some((token, Instant::now()));
                }
            }
            Ok(false) => {
                if let Some((token, _)) = down.take() {
                    write_flag(F1_HELD_FILE, "0");
                    remove_flag(F1_DOWN_FILE);
                    let fired = read_flag(F1_FIRED_FILE);
                    remove_flag(F1_FIRED_FILE);
                    let was_gesture = gesture || fired.is_some();
                    if release_action(true, was_gesture, left_button_down())
                        == ReleaseAction::Options
                    {
                        crate::options::spawn_open();
                    }
                    let _ = token;
                    gesture = false;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                write_flag(F1_HELD_FILE, "0");
                remove_flag(F1_DOWN_FILE);
                remove_flag(F1_FIRED_FILE);
                break;
            }
        }
        if let Some((token, start)) = down.as_ref() {
            if !gesture && left_button_down() {
                gesture = true;
                mark_gesture(token);
            }
            if start.elapsed() >= Duration::from_secs(60) {
                write_flag(F1_HELD_FILE, "0");
                remove_flag(F1_DOWN_FILE);
                remove_flag(F1_FIRED_FILE);
                down = None;
                gesture = false;
            }
        }
    }
}

/// Start the Windows F1 listener in the mouse daemon. The daemon process owns
/// the thread, so the listener stops with the daemon and never starts at login.
#[cfg(windows)]
pub fn start_windows_listener() -> std::io::Result<()> {
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    input_capture::set_f1_listener(Some(Box::new(move |down| {
        let _ = tx.send(down);
    })));
    std::thread::Builder::new()
        .name("lan-mouse-f1".into())
        .spawn(move || windows_listener_loop(rx))?;

    let (switch_tx, switch_rx) = std::sync::mpsc::channel::<String>();
    input_capture::set_switch_listener(Some(Box::new(move |key| {
        let _ = switch_tx.send(key.to_string());
    })));
    std::thread::Builder::new()
        .name("lan-mouse-switch".into())
        .spawn(move || {
            while let Ok(key) = switch_rx.recv() {
                if key == "f4" {
                    crate::switch::send_lock_request();
                } else {
                    crate::switch::send_switch_request(Some(key));
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_opens_options_but_drag_gesture_does_not() {
        assert_eq!(release_action(true, false, false), ReleaseAction::Options);
        assert_eq!(release_action(true, true, false), ReleaseAction::None);
        assert_eq!(release_action(true, false, true), ReleaseAction::None);
        assert_eq!(release_action(false, false, false), ReleaseAction::None);
    }
}
