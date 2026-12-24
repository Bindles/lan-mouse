//! Quick switch: move the pointer to the next PC without crossing the screen edge.
//!
//! On Linux the Hyprland binding calls `lan-mouse switch`, and the capture task
//! also catches the hotkey while input is captured. On Windows the keyboard
//! hook catches it. The shortcut is Super+Alt+F2: Super+arrows and Super+1..0
//! stay free for Hyprland, and games rarely use Super+Alt+F2.
//!
//! If this PC controls a remote PC, the shortcut releases control and returns
//! here. Otherwise it picks the next active, connected peer. The remote cursor
//! stays where it was left last time on that PC, and the daemon logs and shows
//! a short note with the PC name.

use clap::Args as ClapArgs;
use futures::StreamExt;
use lan_mouse_ipc::{
    AsyncFrontendEventReader, AsyncFrontendRequestWriter, ClientHandle, FrontendEvent,
    FrontendRequest, connect_async,
};
use std::time::Duration;

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct SwitchArgs {
    /// print machine-readable JSON
    #[arg(long)]
    pub json: bool,
}

/// Pick the next handle after `last`, wrapping around. Keeps peers in a
/// stable order so repeated presses cycle through them.
pub fn next_connected(
    handles: &[ClientHandle],
    last: Option<ClientHandle>,
) -> Option<ClientHandle> {
    let mut sorted = handles.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.is_empty() {
        return None;
    }
    match last {
        Some(last) => sorted
            .iter()
            .copied()
            .find(|h| *h > last)
            .or_else(|| sorted.first().copied()),
        None => sorted.first().copied(),
    }
}

/// True for the Super+Alt+F2 switch chord. Left Meta is the Super key on both
/// Linux and Windows.
pub fn switch_chord_pressed(meta: bool, alt: bool, f2: bool) -> bool {
    meta && alt && f2
}

/// Warp target on the monitor that owns the requested screen edge.
/// `monitors` holds logical (x, y, width, height) tuples.
pub fn edge_warp_point(
    pos: lan_mouse_ipc::Position,
    monitors: &[(i32, i32, i32, i32)],
) -> Option<(i32, i32)> {
    let first = *monitors.first()?;
    let chosen = match pos {
        lan_mouse_ipc::Position::Left => monitors
            .iter()
            .copied()
            .min_by_key(|m| m.0)
            .unwrap_or(first),
        lan_mouse_ipc::Position::Right => monitors
            .iter()
            .copied()
            .max_by_key(|m| m.0 + m.2)
            .unwrap_or(first),
        lan_mouse_ipc::Position::Top => monitors
            .iter()
            .copied()
            .min_by_key(|m| m.1)
            .unwrap_or(first),
        lan_mouse_ipc::Position::Bottom => monitors
            .iter()
            .copied()
            .max_by_key(|m| m.1 + m.3)
            .unwrap_or(first),
    };
    let (x, y, w, h) = chosen;
    Some(match pos {
        lan_mouse_ipc::Position::Left => (x, y + h / 2),
        lan_mouse_ipc::Position::Right => (x + w - 1, y + h / 2),
        lan_mouse_ipc::Position::Top => (x + w / 2, y),
        lan_mouse_ipc::Position::Bottom => (x + w / 2, y + h - 1),
    })
}

/// Move the local pointer onto the peer's edge barrier so normal capture
/// starts at once. Only Hyprland can do this programmatically today.
#[cfg(target_os = "linux")]
pub(crate) fn warp_to_edge(pos: lan_mouse_ipc::Position) -> Result<(), String> {
    use std::process::Command;
    let out = Command::new("hyprctl")
        .args(["-j", "monitors"])
        .output()
        .map_err(|e| format!("hyprctl monitors: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "hyprctl monitors failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let raw: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("monitors json: {e}"))?;
    let monitors: Vec<(i32, i32, i32, i32)> = raw
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|m| {
                    Some((
                        m.get("x")?.as_i64()? as i32,
                        m.get("y")?.as_i64()? as i32,
                        m.get("width")?.as_i64()? as i32,
                        m.get("height")?.as_i64()? as i32,
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let (x, y) = edge_warp_point(pos, &monitors)
        .ok_or_else(|| "no monitor reported by Hyprland".to_string())?;
    let code = format!("hl.dispatch(hl.dsp.cursor.move({{ x = {x}, y = {y} }}))");
    let out = Command::new("hyprctl")
        .args(["eval", &code])
        .output()
        .map_err(|e| format!("hyprctl eval: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() || stdout.trim() != "ok" {
        return Err(format!(
            "hyprctl cursor move failed: {} {}",
            stdout.trim(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// Best-effort IPC switch used by the Windows keyboard hook listener.
#[cfg(windows)]
pub(crate) fn send_switch_request() {
    let Ok((_rx, mut tx)) = lan_mouse_ipc::try_connect() else {
        return;
    };
    let _ = tx.request(FrontendRequest::SwitchClient);
}

async fn request_switch(
    rx: &mut AsyncFrontendEventReader,
    tx: &mut AsyncFrontendRequestWriter,
) -> Result<(bool, Option<String>, String), String> {
    tx.request(FrontendRequest::SwitchClient)
        .await
        .map_err(|e| format!("could not talk to Lan Mouse service: {e}"))?;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(1500);
    loop {
        let event = tokio::time::timeout_at(deadline, rx.next())
            .await
            .map_err(|_| "no reply from Lan Mouse service.".to_string())?
            .ok_or_else(|| "Lan Mouse service closed the connection.".to_string())?
            .map_err(|e| format!("could not read reply: {e}"))?;
        if let FrontendEvent::SwitchResult { ok, to, message } = event {
            return Ok((ok, to, message));
        }
    }
}

pub async fn run(args: SwitchArgs) -> Result<(), String> {
    let (mut rx, mut tx) = tokio::time::timeout(
        Duration::from_millis(800),
        connect_async(Some(Duration::from_millis(500))),
    )
    .await
    .map_err(|_| "Lan Mouse service did not answer.".to_string())?
    .map_err(|e| format!("could not connect: {e} - is the Lan Mouse service running?"))?;
    let (ok, to, message) = request_switch(&mut rx, &mut tx).await?;
    if args.json {
        println!(
            "{}",
            serde_json::json!({"ok": ok, "to": to, "message": message})
        );
        if ok { Ok(()) } else { Err(message) }
    } else if ok {
        println!("{message}");
        Ok(())
    } else {
        Err(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_cycles_through_connected_peers_in_order() {
        let handles = [2, 0, 1];
        assert_eq!(next_connected(&handles, None), Some(0));
        assert_eq!(next_connected(&handles, Some(0)), Some(1));
        assert_eq!(next_connected(&handles, Some(1)), Some(2));
        assert_eq!(next_connected(&handles, Some(2)), Some(0));
        assert_eq!(next_connected(&handles, Some(99)), Some(0));
        assert_eq!(next_connected(&[], None), None);
    }

    #[test]
    fn switch_chord_needs_super_alt_and_f2() {
        assert!(switch_chord_pressed(true, true, true));
        assert!(!switch_chord_pressed(false, true, true));
        assert!(!switch_chord_pressed(true, false, true));
        assert!(!switch_chord_pressed(true, true, false));
    }

    #[test]
    fn warp_target_uses_outer_monitor_for_each_edge() {
        use lan_mouse_ipc::Position;
        let monitors = [(-1920, 0, 1920, 1080), (0, 0, 2560, 1440)];
        assert_eq!(
            edge_warp_point(Position::Left, &monitors),
            Some((-1920, 540))
        );
        assert_eq!(
            edge_warp_point(Position::Right, &monitors),
            Some((2559, 720))
        );
        // Both monitors share the top edge; either one starts capture.
        assert_eq!(edge_warp_point(Position::Top, &monitors), Some((-960, 0)));
        assert_eq!(
            edge_warp_point(Position::Bottom, &monitors),
            Some((1280, 1439))
        );
        assert_eq!(edge_warp_point(Position::Left, &[]), None);
    }
}
