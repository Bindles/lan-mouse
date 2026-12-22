//! Tiny PC bus for other tools: `lan-mouse send` and `lan-mouse listen --json`.
//!
//! Messages travel over the existing TLS data link on TCP 4242. No new port
//! or daemon is added. Every listener gets one JSON object per line.

use std::io::Write;
use std::time::Duration;

use futures::StreamExt;
use lan_mouse_ipc::{
    FrontendEvent, FrontendRequest, MAX_MESSAGE_BYTES, StreamEvent, connect_async,
};
use tokio::io::AsyncReadExt;

use crate::config::{ListenArgs, SendArgs};

#[derive(Debug)]
pub struct BusError {
    pub code: u8,
    pub message: String,
}

impl BusError {
    fn new(code: u8, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

fn filter_event(event: &StreamEvent, topic: Option<&str>) -> bool {
    match topic {
        None => true,
        Some(want) => matches!(
            event,
            StreamEvent::Message { topic, .. } if topic == want
        ),
    }
}

fn validate_topic(topic: &str) -> Result<String, BusError> {
    let topic = topic.trim();
    if topic.is_empty() {
        return Err(BusError::new(3, "topic is empty"));
    }
    if topic.len() > 64 {
        return Err(BusError::new(3, "topic is longer than 64 bytes"));
    }
    Ok(topic.to_string())
}

pub async fn send(args: SendArgs) -> Result<(), BusError> {
    let topic = validate_topic(&args.topic)?;
    let text = match args.text.as_deref() {
        None | Some("-") => {
            let mut input = String::new();
            tokio::io::stdin()
                .read_to_string(&mut input)
                .await
                .map_err(|e| BusError::new(3, format!("cannot read stdin: {e}")))?;
            input.trim_end_matches(['\n', '\r']).to_string()
        }
        Some(text) => text.to_string(),
    };
    if text.is_empty() {
        return Err(BusError::new(3, "message is empty"));
    }
    if text.len() > MAX_MESSAGE_BYTES {
        return Err(BusError::new(
            4,
            format!(
                "message is {} bytes; the limit is {MAX_MESSAGE_BYTES} bytes",
                text.len()
            ),
        ));
    }
    let to = args
        .to
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let (mut rx, mut tx) = connect_async(Some(Duration::from_millis(500)))
        .await
        .map_err(|_| BusError::new(2, "no linked PC (Lan Mouse daemon is not reachable)"))?;
    tx.request(FrontendRequest::SendMessage { to, topic, text })
        .await
        .map_err(|e| BusError::new(2, format!("cannot send: {e}")))?;
    let result = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(event) = rx.next().await {
            match event {
                Ok(FrontendEvent::SendResult { code, message }) => {
                    return Ok((code, message));
                }
                Ok(_) => {}
                Err(e) => return Err(format!("cannot read reply: {e}")),
            }
        }
        Err("Lan Mouse daemon closed the connection".to_string())
    })
    .await
    .unwrap_or_else(|_| Err("no reply from Lan Mouse daemon".to_string()));
    match result {
        Ok((0, message)) => {
            println!("{message}");
            Ok(())
        }
        Ok((code, message)) => Err(BusError::new(code.max(1), message)),
        Err(message) => Err(BusError::new(2, message)),
    }
}

pub async fn listen(args: ListenArgs) -> Result<(), BusError> {
    if !args.json {
        return Err(BusError::new(3, "use: lan-mouse listen --json"));
    }
    let topic = args
        .topic
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let (mut rx, _tx) = connect_async(Some(Duration::from_millis(500)))
        .await
        .map_err(|_| BusError::new(2, "no linked PC (Lan Mouse daemon is not reachable)"))?;
    let deadline = args
        .timeout
        .map(|secs| tokio::time::Instant::now() + Duration::from_secs(secs));
    #[cfg(unix)]
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    let (stdin_tx, mut stdin_rx) = tokio::sync::watch::channel(false);
    tokio::task::spawn_local(async move {
        let mut stdin = tokio::io::stdin();
        let mut buf = [0u8; 64];
        loop {
            match stdin.read(&mut buf).await {
                Ok(0) | Err(_) => {
                    let _ = stdin_tx.send(true);
                    break;
                }
                Ok(_) => {}
            }
        }
    });

    loop {
        tokio::select! {
            event = rx.next() => match event {
                Some(Ok(FrontendEvent::Stream(event))) => {
                    if filter_event(&event, topic) {
                        let line = serde_json::to_string(&event)
                            .map_err(|e| BusError::new(3, format!("cannot encode event: {e}")))?;
                        println!("{line}");
                        let _ = std::io::stdout().flush();
                        if args.once {
                            return Ok(());
                        }
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(BusError::new(2, format!("cannot read event: {e}"))),
                None => return Err(BusError::new(2, "Lan Mouse daemon closed the connection")),
            },
            _ = async {
                let _ = stdin_rx.wait_for(|closed| *closed).await;
            } => return Ok(()),
            _ = tokio::signal::ctrl_c() => return Ok(()),
            _ = async {
                #[cfg(unix)]
                {
                    match &mut term {
                        Some(sig) => {
                            sig.recv().await;
                        }
                        None => std::future::pending::<()>().await,
                    }
                }
                #[cfg(not(unix))]
                std::future::pending::<()>().await;
            } => return Ok(()),
            _ = async {
                match deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending::<()>().await,
                }
            } => return Err(BusError::new(2, "timeout: no matching line")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(topic: &str) -> StreamEvent {
        StreamEvent::Message {
            from: "pc".into(),
            from_ip: "10.0.0.2".into(),
            topic: topic.into(),
            text: "hi".into(),
            time: "2026-12-17T00:00:00Z".into(),
        }
    }

    #[test]
    fn topic_filter_keeps_only_matching_messages() {
        assert!(filter_event(&message("prompt"), None));
        assert!(filter_event(&message("prompt"), Some("prompt")));
        assert!(!filter_event(&message("note"), Some("prompt")));
        assert!(!filter_event(
            &StreamEvent::Link {
                state: "up".into(),
                peer: "pc".into()
            },
            Some("prompt")
        ));
    }

    #[test]
    fn topic_and_size_checks() {
        assert_eq!(validate_topic(" prompt ").unwrap(), "prompt");
        assert_eq!(validate_topic("  ").unwrap_err().code, 3);
        assert_eq!(validate_topic(&"x".repeat(65)).unwrap_err().code, 3);
    }
}
