//! Quick switch: move the pointer to another PC without crossing the screen edge.
//!
//! Super+Alt+F1/F2/F3 map to one PC each (`[switch_keys]` in config.toml).
//! By default F1 = pon (the ASUS), F2 = chicken (the 11400 PC) and F3 = stephen
//! (the Legion). Explicit mappings win. Pressing the key that belongs to the PC
//! you are on gives control back to that PC. `lan-mouse switch` with no target
//! cycles through connected peers, and `lan-mouse switch --to <peer>` targets
//! one PC.
//!
//! On Linux the Hyprland binding calls `lan-mouse switch --key f2`, and the
//! capture task also catches the chord while input is captured. On Windows the
//! keyboard hook catches it and ignores injected keys from the other PC.
//!
//! If the target is this PC, control returns here. If this PC controls another
//! PC, it releases control first. The target keeps its remembered cursor
//! position, and the daemon logs and shows a short note with the PC name.

use clap::Args as ClapArgs;
use futures::StreamExt;
use lan_mouse_ipc::{
    AsyncFrontendEventReader, AsyncFrontendRequestWriter, ClientHandle, FrontendEvent,
    FrontendRequest, connect_async,
};
use std::time::Duration;

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct SwitchArgs {
    /// PC name or IP to switch to (`this` or the local hostname comes back here)
    #[arg(long)]
    pub to: Option<String>,
    /// switch key slot from config: f1, f2 or f3
    #[arg(long)]
    pub key: Option<String>,
    /// print machine-readable JSON
    #[arg(long)]
    pub json: bool,
}

/// What a switch target name resolves to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SwitchTarget {
    Local,
    Client(ClientHandle),
    NotFound,
}

/// What a switch key slot points at before its connection state is checked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KeyTarget {
    Local,
    Peer(String),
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

/// True for a Super+Alt+F-key switch chord. Left Meta is the Super key on both
/// Linux and Windows.
pub fn switch_chord_pressed(meta: bool, alt: bool, fkey: bool) -> bool {
    meta && alt && fkey
}

/// Linux scancode for F1, F2 or F3 to a switch key slot.
pub fn key_from_scancode(key: u32) -> Option<&'static str> {
    use input_event::scancode::Linux;
    match key {
        k if k == Linux::KeyF1 as u32 => Some("f1"),
        k if k == Linux::KeyF2 as u32 => Some("f2"),
        k if k == Linux::KeyF3 as u32 => Some("f3"),
        _ => None,
    }
}

/// Linux scancode for L, the mouse lock key (Super+Alt+L). F1..F3 stay
/// quick-switch keys; F3 stays free for the Legion. F4 is not used, so it
/// cannot be confused with Alt+F4.
pub fn is_lock_scancode(key: u32) -> bool {
    key == input_event::scancode::Linux::KeyL as u32
}

/// Normalise `f1`/`F2` style key names.
pub fn normalize_key(key: &str) -> Result<String, String> {
    let key = key.trim().to_ascii_lowercase();
    match key.as_str() {
        "f1" | "f2" | "f3" => Ok(key),
        _ => Err(format!("key must be f1, f2 or f3, not `{key}`")),
    }
}

/// Nickname of a PC from its host name and/or IP list. The three desk PCs:
/// pon = ASUS (10.0.0.184), stephen = Legion (10.0.0.168), chicken = 11400 PC.
pub fn nickname_for(hostname: &str, ips: &[String]) -> Option<&'static str> {
    let host = hostname.trim().to_ascii_lowercase();
    let has_ip = |want: &str| ips.iter().any(|ip| ip.trim() == want);
    if host == "pon" || host.contains("asus") || has_ip("10.0.0.184") {
        Some("pon")
    } else if host == "stephen" || host.contains("legion") || has_ip("10.0.0.168") {
        Some("stephen")
    } else if host == "chicken" || host.contains("chicken") {
        Some("chicken")
    } else {
        None
    }
}

/// Name shown in logs, notes and the UI: the nickname when the PC is one of
/// the three desk PCs, else the original host name.
pub fn display_name(hostname: &str, ips: &[String]) -> String {
    match nickname_for(hostname, ips) {
        Some(nick) => nick.to_string(),
        None => hostname.to_string(),
    }
}

/// Default PC for a switch key: F1 = pon, F2 = chicken, F3 = stephen.
pub fn default_key_peer(key: &str) -> Option<&'static str> {
    match key {
        "f1" => Some("pon"),
        "f2" => Some("chicken"),
        "f3" => Some("stephen"),
        _ => None,
    }
}

/// Resolve a PC name, nickname, IP or local name. Matching is case-insensitive.
pub fn resolve_peer(
    name: &str,
    local_name: &str,
    clients: &[(ClientHandle, String, Vec<String>)],
) -> SwitchTarget {
    let want = name.trim().to_ascii_lowercase();
    if want.is_empty() {
        return SwitchTarget::NotFound;
    }
    let local = local_name.trim().to_ascii_lowercase();
    let local_short = local.split('.').next().unwrap_or(local.as_str());
    if matches!(want.as_str(), "this" | "local" | "here") || want == local || want == local_short {
        return SwitchTarget::Local;
    }
    let matches = |host: &str, ips: &[String]| {
        let host = host.trim().to_ascii_lowercase();
        let host_short = host.split('.').next().unwrap_or(host.as_str());
        host == want
            || host_short == want
            || ips.iter().any(|ip| ip.trim().eq_ignore_ascii_case(&want))
            || nickname_for(&host, ips) == Some(want.as_str())
    };
    clients
        .iter()
        .find(|(_, host, ips)| matches(host, ips))
        .map(|(handle, _, _)| SwitchTarget::Client(*handle))
        .unwrap_or(SwitchTarget::NotFound)
}

/// Resolve a key slot. An explicit mapping wins; with no mapping, F1 = pon,
/// F2 = chicken and F3 = stephen. If the key names the PC you are on,
/// `resolve_peer` turns it into `Local` and gives control back to this PC.
pub fn key_target(
    key: &str,
    configured: Option<&str>,
    _connected_peers: &[(ClientHandle, String)],
) -> Option<KeyTarget> {
    if let Some(peer) = configured.map(str::trim).filter(|peer| !peer.is_empty()) {
        return Some(KeyTarget::Peer(peer.to_string()));
    }
    default_key_peer(key).map(|peer| KeyTarget::Peer(peer.to_string()))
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
pub(crate) fn send_switch_request(key: Option<String>) {
    let Ok((_rx, mut tx)) = lan_mouse_ipc::try_connect() else {
        return;
    };
    let _ = tx.request(FrontendRequest::SwitchClient { key, to: None });
}

/// Best-effort IPC mouse lock toggle used by the Windows Super+Alt+L hook.
#[cfg(windows)]
pub(crate) fn send_lock_request() {
    let Ok((_rx, mut tx)) = lan_mouse_ipc::try_connect() else {
        return;
    };
    let _ = tx.request(FrontendRequest::ToggleGameMode);
}

async fn request_switch(
    rx: &mut AsyncFrontendEventReader,
    tx: &mut AsyncFrontendRequestWriter,
    args: &SwitchArgs,
) -> Result<(bool, Option<String>, String), String> {
    if args.to.is_some() && args.key.is_some() {
        return Err("use either --to or --key, not both.".to_string());
    }
    let key = args.key.as_deref().map(normalize_key).transpose()?;
    tx.request(FrontendRequest::SwitchClient {
        key,
        to: args.to.clone(),
    })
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
    if args.to.is_some() && args.key.is_some() {
        return Err("use either --to or --key, not both.".to_string());
    }
    if let Some(key) = args.key.as_deref() {
        normalize_key(key)?;
    }
    let (mut rx, mut tx) = tokio::time::timeout(
        Duration::from_millis(800),
        connect_async(Some(Duration::from_millis(500))),
    )
    .await
    .map_err(|_| "Lan Mouse service did not answer.".to_string())?
    .map_err(|e| format!("could not connect: {e} - is the Lan Mouse service running?"))?;
    let (ok, to, message) = request_switch(&mut rx, &mut tx, &args).await?;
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
    fn switch_chord_needs_super_alt_and_an_f_key() {
        assert!(switch_chord_pressed(true, true, true));
        assert!(!switch_chord_pressed(false, true, true));
        assert!(!switch_chord_pressed(true, false, true));
        assert!(!switch_chord_pressed(true, true, false));
        assert_eq!(
            key_from_scancode(input_event::scancode::Linux::KeyF1 as u32),
            Some("f1")
        );
        assert_eq!(
            key_from_scancode(input_event::scancode::Linux::KeyF2 as u32),
            Some("f2")
        );
        assert_eq!(
            key_from_scancode(input_event::scancode::Linux::KeyF3 as u32),
            Some("f3")
        );
        assert_eq!(
            key_from_scancode(input_event::scancode::Linux::KeyF4 as u32),
            None
        );
        assert!(is_lock_scancode(input_event::scancode::Linux::KeyL as u32));
        assert!(!is_lock_scancode(
            input_event::scancode::Linux::KeyF4 as u32
        ));
        assert!(!is_lock_scancode(
            input_event::scancode::Linux::KeyF3 as u32
        ));
        assert_eq!(normalize_key("F2").unwrap(), "f2");
        assert!(normalize_key("f4").is_err());
    }

    #[test]
    fn key_slots_pick_explicit_or_default_peer() {
        let connected = [
            (0, "ASUS-TUF-Z790".to_string()),
            (1, "buffy-legion".to_string()),
        ];
        assert_eq!(
            key_target("f1", None, &connected),
            Some(KeyTarget::Peer("pon".into()))
        );
        assert_eq!(
            key_target("f2", None, &connected),
            Some(KeyTarget::Peer("chicken".into()))
        );
        assert_eq!(
            key_target("f3", None, &connected),
            Some(KeyTarget::Peer("stephen".into()))
        );
        assert_eq!(key_target("f4", None, &connected), None);
        assert_eq!(
            key_target("f1", Some("bindles-alienware-aurorar13"), &connected),
            Some(KeyTarget::Peer("bindles-alienware-aurorar13".into()))
        );
        assert_eq!(
            key_target("f2", Some("ASUS-TUF-Z790"), &[]),
            Some(KeyTarget::Peer("ASUS-TUF-Z790".into()))
        );
    }

    #[test]
    fn nicknames_match_the_three_desk_pcs() {
        let clients = vec![
            (0, "ASUS-TUF-Z790".into(), vec!["10.0.0.184".into()]),
            (1, "chicken".into(), vec!["10.0.0.190".into()]),
            (2, "buffy-legion".into(), vec!["10.0.0.168".into()]),
        ];
        let local = "bindles-alienware-aurorar13";
        assert_eq!(
            resolve_peer("pon", local, &clients),
            SwitchTarget::Client(0)
        );
        assert_eq!(
            resolve_peer("chicken", local, &clients),
            SwitchTarget::Client(1)
        );
        assert_eq!(
            resolve_peer("stephen", local, &clients),
            SwitchTarget::Client(2)
        );
        assert_eq!(
            resolve_peer("chicken", "chicken", &clients),
            SwitchTarget::Local
        );
        assert_eq!(
            resolve_peer("stephen", "stephen", &clients),
            SwitchTarget::Local
        );
        assert_eq!(display_name("ASUS-TUF-Z790", &[]), "pon");
        assert_eq!(display_name("buffy-legion", &[]), "stephen");
        assert_eq!(display_name("chicken", &[]), "chicken");
        assert_eq!(display_name("other", &[]), "other");
    }

    #[test]
    fn peer_names_resolve_local_by_name_or_ip() {
        let clients = vec![
            (
                0,
                "ASUS-TUF-Z790".to_string(),
                vec!["10.0.0.184".to_string()],
            ),
            (
                1,
                "buffy-legion".to_string(),
                vec!["10.0.0.200".to_string()],
            ),
        ];
        let local = "bindles-alienware-aurorar13";
        assert_eq!(
            resolve_peer("bindles-alienware-aurorar13", local, &clients),
            SwitchTarget::Local
        );
        assert_eq!(resolve_peer("this", local, &clients), SwitchTarget::Local);
        assert_eq!(
            resolve_peer("asus-tuf-z790", local, &clients),
            SwitchTarget::Client(0)
        );
        assert_eq!(
            resolve_peer("10.0.0.200", local, &clients),
            SwitchTarget::Client(1)
        );
        assert_eq!(
            resolve_peer("missing-pc", local, &clients),
            SwitchTarget::NotFound
        );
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
