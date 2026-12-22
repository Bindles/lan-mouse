//! Game mode: lock the mouse and keyboard to this PC.
//!
//! `lan-mouse game` toggles game mode. While it is on, the daemon removes the
//! edge capture zones and refuses control from other PCs. Turn it off to
//! restore edge switching. Game mode is temporary and is not saved to the
//! config.

use clap::{Args as ClapArgs, ValueEnum};
use futures::StreamExt;
use lan_mouse_ipc::{
    AsyncFrontendEventReader, AsyncFrontendRequestWriter, FrontendEvent, FrontendRequest,
    connect_async,
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum GameAction {
    On,
    Off,
    Toggle,
    Status,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct GameArgs {
    /// on, off, toggle or status (default: toggle)
    #[arg(value_enum, default_value = "toggle")]
    pub action: GameAction,
    /// print machine-readable JSON for scripts and other apps
    #[arg(long)]
    pub json: bool,
}

pub fn game_message(on: bool) -> &'static str {
    if on {
        "Game mode on. The mouse stays on this PC."
    } else {
        "Game mode off. Edge switching is back on."
    }
}

pub fn game_json(on: bool) -> String {
    serde_json::json!({
        "game_mode": on,
        "message": game_message(on),
    })
    .to_string()
}

/// Wait until the daemon reports the requested state. A new IPC connection
/// first gets a Sync event with the old state, so old values are ignored.
async fn wait_for_state(
    rx: &mut AsyncFrontendEventReader,
    want: bool,
    timeout: Duration,
) -> Result<bool, String> {
    let ok = tokio::time::timeout(timeout, async {
        while let Some(event) = rx.next().await {
            match event {
                Ok(FrontendEvent::GameMode(on)) if on == want => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        false
    })
    .await
    .map_err(|_| "no reply from Lan Mouse service.".to_string())?;
    if ok {
        Ok(want)
    } else {
        Err("no reply from Lan Mouse service.".to_string())
    }
}

/// Ask for the current state and take the last GameMode event after a short
/// quiet window. This skips the Sync event and any queued old value.
async fn read_current(
    rx: &mut AsyncFrontendEventReader,
    tx: &mut AsyncFrontendRequestWriter,
) -> Result<bool, String> {
    tx.request(FrontendRequest::SetGameMode(None))
        .await
        .map_err(|e| format!("could not talk to Lan Mouse service: {e}"))?;
    let deadline = tokio::time::Instant::now() + Duration::from_millis(800);
    let mut last = None;
    let mut quiet_until = None;
    loop {
        let until = quiet_until.unwrap_or(deadline);
        tokio::select! {
            _ = tokio::time::sleep_until(until) => break,
            event = rx.next() => match event {
                Some(Ok(FrontendEvent::GameMode(on))) => {
                    last = Some(on);
                    quiet_until =
                        Some(tokio::time::Instant::now() + Duration::from_millis(50));
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => break,
            },
        }
    }
    last.ok_or_else(|| "no reply from Lan Mouse service.".to_string())
}

/// Toggle game mode and return the new state. Used by the F1 tap action.
pub async fn toggle_state() -> Result<bool, String> {
    let (mut rx, mut tx) = tokio::time::timeout(
        Duration::from_millis(800),
        connect_async(Some(Duration::from_millis(500))),
    )
    .await
    .map_err(|_| "Lan Mouse service did not answer.".to_string())?
    .map_err(|e| format!("could not connect: {e} - is the Lan Mouse service running?"))?;
    let current = read_current(&mut rx, &mut tx).await?;
    let want = !current;
    tx.request(FrontendRequest::SetGameMode(Some(want)))
        .await
        .map_err(|e| format!("could not talk to Lan Mouse service: {e}"))?;
    wait_for_state(&mut rx, want, Duration::from_millis(800)).await
}

/// Read game mode without printing; `None` when the daemon is not running.
pub async fn query_state() -> Option<bool> {
    let (mut rx, mut tx) = tokio::time::timeout(
        Duration::from_millis(700),
        connect_async(Some(Duration::from_millis(400))),
    )
    .await
    .ok()?
    .ok()?;
    read_current(&mut rx, &mut tx).await.ok()
}

pub async fn run(args: GameArgs) -> Result<(), String> {
    let (mut rx, mut tx) = tokio::time::timeout(
        Duration::from_millis(800),
        connect_async(Some(Duration::from_millis(500))),
    )
    .await
    .map_err(|_| "Lan Mouse service did not answer.".to_string())?
    .map_err(|e| format!("could not connect: {e} - is the Lan Mouse service running?"))?;

    let on = match args.action {
        GameAction::On => {
            tx.request(FrontendRequest::SetGameMode(Some(true)))
                .await
                .map_err(|e| format!("could not talk to Lan Mouse service: {e}"))?;
            wait_for_state(&mut rx, true, Duration::from_millis(800)).await?
        }
        GameAction::Off => {
            tx.request(FrontendRequest::SetGameMode(Some(false)))
                .await
                .map_err(|e| format!("could not talk to Lan Mouse service: {e}"))?;
            wait_for_state(&mut rx, false, Duration::from_millis(800)).await?
        }
        GameAction::Toggle => {
            let current = read_current(&mut rx, &mut tx).await?;
            let want = !current;
            tx.request(FrontendRequest::SetGameMode(Some(want)))
                .await
                .map_err(|e| format!("could not talk to Lan Mouse service: {e}"))?;
            wait_for_state(&mut rx, want, Duration::from_millis(800)).await?
        }
        GameAction::Status => read_current(&mut rx, &mut tx).await?,
    };

    if args.json {
        println!("{}", game_json(on));
    } else {
        println!("{}", game_message(on));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_and_json_follow_state() {
        assert!(game_message(true).contains("stays on this PC"));
        assert!(game_message(false).contains("Edge switching"));
        let on: serde_json::Value = serde_json::from_str(&game_json(true)).unwrap();
        assert_eq!(on["game_mode"], true);
        assert_eq!(on["message"], game_message(true));
        let off: serde_json::Value = serde_json::from_str(&game_json(false)).unwrap();
        assert_eq!(off["game_mode"], false);
        assert_eq!(off["message"], game_message(false));
    }
}
