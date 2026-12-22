//! Handles the global F1 bindings.
//!
//! Tap F1: toggle game mode (lock the mouse and keyboard to this PC).
//! Hold F1 for 650 ms: toggle the session "extras" switch (Transfer mode).
//! Hold F1 for 1800 ms: open the Options panel (game mode, transfer mode,
//! drag process settings). The 650 ms toggle is undone before the panel opens,
//! so a long hold has no other side effect.
//! Hold F1 while dragging a window: do not toggle extras or open Options; the
//! handoff watcher uses the held F1 state only to send a window when extras
//! are already on.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::{Args as ClapArgs, ValueEnum};

use crate::extras::{F1_DOWN_FILE, F1_FIRED_FILE, F1_HELD_FILE};

pub const HOLD_MS: u64 = 650;
pub const LONG_HOLD_MS: u64 = 1800;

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

fn hold_flag(token: &str, on: bool) -> String {
    format!("hold:{token}:{}", if on { "1" } else { "0" })
}

fn hold_flag_on(fired: &str) -> Option<bool> {
    let rest = fired.strip_prefix("hold:")?;
    let (_, value) = rest.rsplit_once(':')?;
    match value {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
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

fn game_tap_message(on: bool) -> &'static str {
    if on {
        "Mouse locked to this PC. Tap F1 again to unlock."
    } else {
        "Mouse can move between PCs again."
    }
}

pub async fn run(args: HotkeyArgs) -> Result<(), String> {
    if !args.key.eq_ignore_ascii_case("f1") {
        return Err("only F1 has a Lan Mouse hotkey".into());
    }
    match args.phase {
        HotkeyPhase::Down => {
            down().await;
        }
        HotkeyPhase::Up => up().await,
    }
    Ok(())
}

async fn down() {
    let token = nonce();
    write_flag(F1_DOWN_FILE, &token);
    write_flag(F1_HELD_FILE, "1");
    remove_flag(F1_FIRED_FILE);

    tokio::time::sleep(Duration::from_millis(HOLD_MS)).await;

    // A newer press or a release replaced this press.
    if read_flag(F1_DOWN_FILE).as_deref() != Some(token.as_str()) {
        return;
    }
    if left_button_down() {
        // F1 is held during a window drag: keep it as a handoff gesture and
        // never toggle extras under the user's hand.
        write_flag(F1_FIRED_FILE, &format!("gesture:{token}"));
    } else if read_flag(F1_FIRED_FILE).is_none() {
        // Medium hold: toggle Transfer mode now. Do not notify yet: the same
        // press opens Options when F1 stays down, and the toggle is undone.
        let on = !crate::extras::is_on();
        write_flag(F1_FIRED_FILE, &hold_flag(&token, on));
        crate::extras::apply(on);
    }

    // Keep waiting while F1 is down to catch a long hold (Options).
    let deadline =
        tokio::time::Instant::now() + Duration::from_millis(LONG_HOLD_MS.saturating_sub(HOLD_MS));
    loop {
        if read_flag(F1_DOWN_FILE).as_deref() != Some(token.as_str())
            || read_flag(F1_HELD_FILE).as_deref() != Some("1")
        {
            return;
        }
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    if let Some(on) = read_flag(F1_FIRED_FILE).as_deref().and_then(hold_flag_on) {
        if left_button_down() {
            // The hold became an F1 + drag gesture after the toggle. Keep
            // Transfer mode as it is and tell the handoff watcher it is a drag.
            crate::extras::notify(
                "Lan Mouse transfer mode",
                crate::extras::extras_message(crate::extras::is_on()),
            );
            write_flag(F1_FIRED_FILE, &format!("gesture:{token}"));
        } else {
            // Long hold: undo the tentative toggle and open Options only.
            write_flag(F1_FIRED_FILE, &format!("long:{token}"));
            crate::extras::apply(!on);
            crate::options::spawn_open();
        }
    }

    // Keep the held marker alive while F1 is down, and clear it if the
    // release binding never arrives (for example after a compositor reload).
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if read_flag(F1_HELD_FILE).as_deref() != Some("1")
            || read_flag(F1_DOWN_FILE).as_deref() != Some(token.as_str())
        {
            return;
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
    let pressed = read_flag(F1_DOWN_FILE);
    let fired = read_flag(F1_FIRED_FILE);
    remove_flag(F1_DOWN_FILE);
    remove_flag(F1_FIRED_FILE);

    if let Some(kind) = fired.as_deref() {
        if kind.starts_with("hold:") {
            // Medium hold: Transfer mode changed at 650 ms. Tell the user now
            // that the press ended before the long-hold threshold.
            crate::extras::notify(
                "Lan Mouse transfer mode",
                crate::extras::extras_message(crate::extras::is_on()),
            );
        }
        // A long hold opened Options; a gesture belongs to F1 + drag.
        return;
    }
    // Release without a matching press (for example after a config reload).
    if pressed.is_none() {
        return;
    }
    match crate::game::toggle_state().await {
        Ok(on) => crate::extras::notify("Lan Mouse", game_tap_message(on)),
        Err(_) => {
            crate::extras::notify("Lan Mouse is off", "Click Start Lan Mouse first to use F1.")
        }
    }
}

// ---------------- Windows global F1 listener ----------------
// The Windows daemon gets physical F1 events from the input-capture keyboard
// hook. The callback only sends to a channel; all timing and actions run on
// this thread.

#[cfg(windows)]
fn fire_windows_hold(token: &str) -> Option<bool> {
    if left_button_down() {
        // F1 is held during a window drag: keep it as a handoff gesture.
        write_flag(F1_FIRED_FILE, &format!("gesture:{token}"));
        return None;
    }
    let on = !crate::extras::is_on();
    write_flag(F1_FIRED_FILE, &hold_flag(token, on));
    let _ = std::thread::Builder::new()
        .name("lan-mouse-extras".into())
        .spawn(move || crate::extras::apply(on));
    Some(on)
}

#[cfg(windows)]
fn fire_windows_long_hold(token: &str, on: bool) {
    if left_button_down() {
        // The hold became an F1 + drag gesture. Keep Transfer mode as it is.
        crate::extras::notify(
            "Lan Mouse transfer mode",
            crate::extras::extras_message(crate::extras::is_on()),
        );
        write_flag(F1_FIRED_FILE, &format!("gesture:{token}"));
        return;
    }
    // Long hold: undo the tentative toggle and open Options only.
    write_flag(F1_FIRED_FILE, &format!("long:{token}"));
    crate::extras::apply(!on);
    crate::options::spawn_open();
}

#[cfg(windows)]
fn spawn_windows_tap() {
    let _ = std::thread::Builder::new()
        .name("lan-mouse-game".into())
        .spawn(|| {
            let result = match tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
            {
                Ok(rt) => rt.block_on(crate::game::toggle_state()),
                Err(e) => Err(e.to_string()),
            };
            match result {
                Ok(on) => crate::extras::notify("Lan Mouse", game_tap_message(on)),
                Err(_) => crate::extras::notify(
                    "Lan Mouse is off",
                    "Click Start Lan Mouse first to use F1.",
                ),
            }
        });
}

#[cfg(windows)]
fn windows_listener_loop(rx: std::sync::mpsc::Receiver<bool>) {
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Instant;

    let hold = Duration::from_millis(HOLD_MS);
    let long = Duration::from_millis(LONG_HOLD_MS);
    let mut down_at: Option<Instant> = None;
    // 0 = nothing, 1 = medium hold fired, 2 = F1 + drag gesture, 3 = long hold done
    let mut fired = 0u8;
    let mut hold_on = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(true) => {
                if down_at.is_none() {
                    down_at = Some(Instant::now());
                    fired = 0;
                    hold_on = false;
                    let token = nonce();
                    write_flag(F1_DOWN_FILE, &token);
                    write_flag(F1_HELD_FILE, "1");
                    remove_flag(F1_FIRED_FILE);
                }
            }
            Ok(false) => {
                if let Some(start) = down_at.take() {
                    let token = read_flag(F1_DOWN_FILE).unwrap_or_default();
                    let elapsed = start.elapsed();
                    if fired == 0 {
                        if elapsed >= hold {
                            if let Some(on) = fire_windows_hold(&token) {
                                if elapsed >= long {
                                    fire_windows_long_hold(&token, on);
                                } else {
                                    crate::extras::notify(
                                        "Lan Mouse transfer mode",
                                        crate::extras::extras_message(on),
                                    );
                                }
                            } else {
                                crate::extras::notify(
                                    "Lan Mouse transfer mode",
                                    crate::extras::extras_message(crate::extras::is_on()),
                                );
                            }
                        } else {
                            spawn_windows_tap();
                        }
                    } else if fired == 1 {
                        if elapsed >= long {
                            fire_windows_long_hold(&token, hold_on);
                        } else {
                            crate::extras::notify(
                                "Lan Mouse transfer mode",
                                crate::extras::extras_message(crate::extras::is_on()),
                            );
                        }
                    }
                    write_flag(F1_HELD_FILE, "0");
                    remove_flag(F1_DOWN_FILE);
                    remove_flag(F1_FIRED_FILE);
                    fired = 0;
                    hold_on = false;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if let Some(start) = down_at {
            if fired == 0 && start.elapsed() >= hold {
                let token = read_flag(F1_DOWN_FILE).unwrap_or_default();
                if let Some(on) = fire_windows_hold(&token) {
                    fired = 1;
                    hold_on = on;
                } else {
                    fired = 2;
                }
            } else if fired == 1 && start.elapsed() >= long {
                let token = read_flag(F1_DOWN_FILE).unwrap_or_default();
                fire_windows_long_hold(&token, hold_on);
                fired = 3;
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_message_follows_lock_state() {
        assert!(game_tap_message(true).contains("locked"));
        assert!(game_tap_message(false).contains("move between PCs"));
    }

    #[test]
    fn long_hold_comes_after_transfer_hold() {
        const {
            assert!(HOLD_MS >= 500);
            assert!(LONG_HOLD_MS > HOLD_MS + 500);
        }
        assert_eq!(hold_flag("abc-1", true), "hold:abc-1:1");
        assert_eq!(hold_flag_on("hold:abc-1:1"), Some(true));
        assert_eq!(hold_flag_on("hold:abc-1:0"), Some(false));
        assert_eq!(hold_flag_on("gesture:abc-1"), None);
        assert_eq!(hold_flag_on("hold:bad"), None);
    }
}
