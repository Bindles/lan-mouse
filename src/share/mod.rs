//! Clipboard and file sharing between devices.
//!
//! Whenever the local clipboard changes, its contents are sent to every
//! linked device, which puts them on its own clipboard, so paste works right
//! after moving to another screen. Files copied in the file manager are
//! streamed to the other devices' download folder; once complete, the
//! received files are put on that device's clipboard, ready to paste.

mod clipboard;
mod files;
mod link;
mod proto;

use std::{
    collections::HashMap,
    net::IpAddr,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, RwLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use lan_mouse_ipc::{FrontendEvent, MAX_MESSAGE_BYTES, StreamEvent};
use tokio::{sync::mpsc, task::spawn_local};
use tokio_util::sync::CancellationToken;
use webrtc_dtls::crypto::Certificate;

use crate::client::ClientManager;
use clipboard::ClipData;
use link::{Fingerprint, LinkEvent, LinkSender, Links, short};
use proto::{ClipKind, ClipPart, FileEntry, Frame, Header};

pub(crate) use files::default_download_dir;

/// Largest note (in characters) that can be sent to the other PC.
pub const MAX_NOTE_CHARS: usize = 500;

/// clipboard tools often write several times per copy; wait for quiet
const DEBOUNCE: Duration = Duration::from_millis(150);
/// after we write the clipboard, ignore change notifications this long
const SUPPRESS: Duration = Duration::from_millis(1200);
/// largest clipboard contents (text + images) we send
const MAX_CLIP: u64 = 64 * 1024 * 1024;

pub(crate) struct ShareConfig {
    pub port: u16,
    pub clipboard: bool,
    pub files: bool,
    pub messages: bool,
    pub file_auto_limit: u64,
    pub download_dir: PathBuf,
    pub door: crate::door::DoorSettings,
}

impl ShareConfig {
    pub(crate) fn from_config(config: &crate::config::Config) -> Self {
        let extras_on = crate::extras::is_on();
        Self {
            port: config.port(),
            clipboard: config.clipboard_enabled(),
            files: extras_on,
            messages: extras_on,
            file_auto_limit: config.file_auto_limit(),
            download_dir: config
                .download_dir()
                .unwrap_or_else(files::default_download_dir),
            door: config.door_settings(),
        }
    }

    /// File drag is off unless opted in or turned on with F1.
    fn files_enabled(&self) -> bool {
        crate::extras::allowed(self.files)
    }

    /// Desk messages and notes are off unless opted in or turned on with F1.
    fn messages_enabled(&self) -> bool {
        crate::extras::allowed(self.messages)
    }
}

/// Commands from the mouse daemon or CLI to the share task.
pub(crate) enum ShareCommand {
    Note(String),
    SendMessage {
        to: Option<String>,
        topic: String,
        text: String,
    },
    SendFiles {
        paths: Vec<PathBuf>,
        to: Option<String>,
        open: bool,
    },
    CancelTransfer,
    DoorSend {
        id: String,
        to: String,
        cmd: String,
        arg: String,
    },
}

/// Returns a command sender for notes, messages and files, if sharing runs.
pub(crate) fn spawn(
    config: ShareConfig,
    cert: Certificate,
    authorized: Arc<RwLock<HashMap<String, String>>>,
    client_manager: ClientManager,
    event_tx: mpsc::UnboundedSender<FrontendEvent>,
) -> Option<mpsc::UnboundedSender<ShareCommand>> {
    if !config.clipboard && !config.files && !config.messages {
        return None;
    }
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let authorized_for_share = authorized.clone();
    let client_manager_for_share = client_manager.clone();
    spawn_local(async move {
        let (links, events) = match link::start(config.port, cert, authorized, client_manager).await
        {
            Ok(l) => l,
            Err(e) => {
                log::warn!("clipboard and file sharing unavailable: {e}");
                return;
            }
        };
        let (clip_tx, clip_rx) = mpsc::unbounded_channel();
        clipboard::watch(clip_tx);
        let mut share = Share {
            config,
            links,
            local_name: crate::handoff::local_name(),
            authorized: authorized_for_share,
            client_manager: client_manager_for_share,
            event_tx,
            generation: 0,
            last_seen: None,
            last_applied: None,
            suppress_until: Instant::now(),
            next_batch: 0,
            outgoing: None,
            incoming: HashMap::new(),
        };
        share.run(events, clip_rx, cmd_rx).await;
    });
    Some(cmd_tx)
}

struct Share {
    config: ShareConfig,
    links: Links,
    local_name: String,
    authorized: Arc<RwLock<HashMap<String, String>>>,
    client_manager: ClientManager,
    event_tx: mpsc::UnboundedSender<FrontendEvent>,
    /// counts genuine local clipboard changes
    generation: u64,
    /// digest of the last local contents handled
    last_seen: Option<[u8; 32]>,
    /// digest of the last contents received and written by us
    last_applied: Option<[u8; 32]>,
    suppress_until: Instant,
    next_batch: u64,
    outgoing: Option<CancellationToken>,
    incoming: HashMap<(Fingerprint, u64), files::Incoming>,
}

impl Share {
    async fn run(
        &mut self,
        mut events: mpsc::Receiver<LinkEvent>,
        mut clip_rx: mpsc::UnboundedReceiver<()>,
        mut cmd_rx: mpsc::UnboundedReceiver<ShareCommand>,
    ) {
        loop {
            tokio::select! {
                n = clip_rx.recv() => {
                    if n.is_none() {
                        log::warn!("clipboard watcher stopped");
                        std::future::pending::<()>().await;
                    }
                    tokio::time::sleep(DEBOUNCE).await;
                    while clip_rx.try_recv().is_ok() {}
                    self.local_change().await;
                }
                cmd = cmd_rx.recv() => {
                    if let Some(cmd) = cmd {
                        self.command(cmd).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                }
                ev = events.recv() => match ev {
                    Some(ev) => self.link_event(ev).await,
                    None => return,
                },
            }
        }
    }

    fn emit(&self, event: StreamEvent) {
        let _ = self.event_tx.send(FrontendEvent::Stream(event));
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_transfer(
        &self,
        direction: &str,
        peer: &str,
        name: &str,
        items: u64,
        bytes: u64,
        total: u64,
        state: &str,
    ) {
        self.emit(StreamEvent::Transfer {
            direction: direction.into(),
            peer: peer.into(),
            name: name.into(),
            items,
            bytes: bytes.min(total),
            total,
            percent: transfer_percent(bytes, total),
            state: state.into(),
        });
    }

    fn emit_result(&self, code: u8, message: String) {
        let _ = self
            .event_tx
            .send(FrontendEvent::SendResult { code, message });
    }

    fn emit_door_reply(&self, reply: crate::door::DoorReply) {
        let _ = self.event_tx.send(FrontendEvent::DoorReply {
            id: reply.id,
            from: reply.from,
            to: reply.to,
            ok: reply.ok,
            answer: reply.answer,
            error: reply.error,
            time_ms: reply.time_ms,
        });
    }

    fn door_send(&mut self, id: String, to: String, cmd: String, arg: String) {
        let started = Instant::now();
        let to = to.trim().to_string();
        let cmd = cmd.trim().to_string();
        let arg = arg.trim().to_string();
        if to.is_empty() || to.len() > 64 {
            self.emit_door_reply(door_error(id, &to, "missing or bad PC name", started));
            return;
        }
        if cmd.is_empty() || cmd.len() > 32 {
            self.emit_door_reply(door_error(id, &to, "missing or bad command", started));
            return;
        }
        let (target, peer_hint) = self.config.door.target(&to);
        if self.config.door.is_local(&target) {
            let reply = match crate::door::execute_local(&self.config.door.name, &cmd, &arg) {
                Ok(answer) => crate::door::DoorReply {
                    v: crate::door::DOOR_VERSION,
                    id,
                    from: self.config.door.name.clone(),
                    to: self.config.door.name.clone(),
                    ok: true,
                    answer: Some(answer),
                    error: None,
                    time_ms: elapsed_ms(started),
                },
                Err(error) => crate::door::DoorReply {
                    v: crate::door::DOOR_VERSION,
                    id,
                    from: self.config.door.name.clone(),
                    to: self.config.door.name.clone(),
                    ok: false,
                    answer: None,
                    error: Some(error),
                    time_ms: elapsed_ms(started),
                },
            };
            self.emit_door_reply(reply);
            return;
        }
        let request = crate::door::DoorRequest {
            v: crate::door::DOOR_VERSION,
            id: id.clone(),
            from: self.config.door.name.clone(),
            to: target.clone(),
            cmd: cmd.clone(),
            arg,
        };
        let text = match serde_json::to_string(&request) {
            Ok(text) => text,
            Err(e) => {
                self.emit_door_reply(door_error(
                    id,
                    &target,
                    format!("cannot encode request: {e}"),
                    started,
                ));
                return;
            }
        };
        if text.len() > MAX_MESSAGE_BYTES {
            self.emit_door_reply(door_error(id, &target, "request is too long", started));
            return;
        }
        match self.resolve_link(Some(&peer_hint)) {
            Ok((_fp, link, _name)) => {
                link.send(Frame::new(Header::Message {
                    topic: crate::door::TOPIC_CMD.into(),
                    text,
                }));
                log::info!("door: sent `{cmd}` to {target}");
            }
            Err((_code, message)) => {
                self.emit_door_reply(door_error(id, &target, message, started));
            }
        }
    }

    fn handle_door_frame(&mut self, fp: Fingerprint, topic: &str, text: &str) {
        if text.len() > MAX_MESSAGE_BYTES {
            log::warn!(
                "door message from {} rejected: {} bytes above the limit",
                short(&fp),
                text.len()
            );
            return;
        }
        match topic {
            crate::door::TOPIC_CMD => {
                let request: crate::door::DoorRequest = match serde_json::from_str(text) {
                    Ok(request) => request,
                    Err(e) => {
                        log::warn!("door: bad request from {}: {e}", short(&fp));
                        return;
                    }
                };
                if request.v != crate::door::DOOR_VERSION {
                    log::warn!(
                        "door: unsupported version {} from {}",
                        request.v,
                        short(&fp)
                    );
                    return;
                }
                let from = request.from.trim().to_string();
                if from.is_empty() || from.len() > 64 || request.cmd.len() > 32 {
                    log::warn!("door: bad request fields from {}", short(&fp));
                    return;
                }
                if !self.config.door.is_local(&request.to) {
                    log::debug!(
                        "door: ignoring command for `{}` on {}",
                        request.to,
                        self.config.door.name
                    );
                    return;
                }
                let started = Instant::now();
                let (ok, answer, error) = match crate::door::execute_local(
                    &self.config.door.name,
                    &request.cmd,
                    &request.arg,
                ) {
                    Ok(answer) => (true, Some(answer), None),
                    Err(error) => (false, None, Some(error)),
                };
                let reply = crate::door::DoorReply {
                    v: crate::door::DOOR_VERSION,
                    id: request.id.clone(),
                    from: self.config.door.name.clone(),
                    to: from.clone(),
                    ok,
                    answer,
                    error,
                    time_ms: elapsed_ms(started),
                };
                let Some(link) = self.links.get(&fp) else {
                    log::warn!("door: no link back to {}", short(&fp));
                    return;
                };
                match serde_json::to_string(&reply) {
                    Ok(json) => {
                        link.send(Frame::new(Header::Message {
                            topic: crate::door::TOPIC_REPLY.into(),
                            text: json,
                        }));
                        log::info!(
                            "door: `{}` from {from} -> {}",
                            request.cmd.trim(),
                            if ok { "ok" } else { "error" }
                        );
                    }
                    Err(e) => log::warn!("door: cannot encode reply: {e}"),
                }
            }
            crate::door::TOPIC_REPLY => {
                match serde_json::from_str::<crate::door::DoorReply>(text) {
                    Ok(reply) => self.emit_door_reply(reply),
                    Err(e) => log::warn!("door: bad reply from {}: {e}", short(&fp)),
                }
            }
            _ => {}
        }
    }

    async fn command(&mut self, cmd: ShareCommand) {
        match cmd {
            ShareCommand::Note(text) => {
                let text: String = text.trim().chars().take(MAX_NOTE_CHARS).collect();
                if text.is_empty() {
                    return;
                }
                if let Err((_, message)) = self.send_message(None, "note".into(), text) {
                    log::info!("note not sent: {message}");
                }
            }
            ShareCommand::DoorSend { id, to, cmd, arg } => {
                self.door_send(id, to, cmd, arg);
            }
            ShareCommand::SendMessage { to, topic, text } => {
                let (code, message) = match self.send_message(to.as_deref(), topic, text) {
                    Ok(message) => (0, message),
                    Err(e) => e,
                };
                self.emit_result(code, message);
            }
            ShareCommand::SendFiles { paths, to, open } => {
                let (code, message) = match self.send_files(paths, to.as_deref(), open).await {
                    Ok(message) => (0, message),
                    Err(e) => e,
                };
                self.emit_result(code, message);
            }
            ShareCommand::CancelTransfer => {
                if let Some(cancel) = self.outgoing.take() {
                    cancel.cancel();
                    log::info!("file transfer cancelled by user");
                }
            }
        }
    }

    async fn local_change(&mut self) {
        if Instant::now() < self.suppress_until {
            return;
        }
        let Some(data) = tokio::task::spawn_blocking(clipboard::read)
            .await
            .ok()
            .flatten()
        else {
            return;
        };
        let digest = data.digest();
        if Some(digest) == self.last_applied || Some(digest) == self.last_seen {
            return;
        }
        self.last_seen = Some(digest);
        self.generation += 1;
        if let Some(cancel) = self.outgoing.take() {
            cancel.cancel();
        }
        log::debug!("local clipboard changed: {}", data.describe());
        match data {
            ClipData::Parts(parts) => {
                if !self.config.clipboard {
                    return;
                }
                let size: u64 = parts.iter().map(|(_, d)| d.len() as u64).sum();
                if size > MAX_CLIP {
                    log::info!("clipboard too large to share ({size} bytes)");
                    return;
                }
                for (fp, link) in self.links.senders() {
                    log::debug!("sending clipboard to {}", short(&fp));
                    link.send(clip_frame(&parts));
                }
            }
            ClipData::Files(paths) => {
                if self.config.files_enabled() {
                    let _ = self.send_files(paths, None, false).await;
                }
            }
        }
    }

    fn peer_name(&self, fp: &str) -> String {
        let ip = self.links.peer_ip(fp);
        if let Some(ip) = ip {
            for (_id, config, state) in self.client_manager.get_client_states() {
                if config.fix_ips.contains(&ip) || state.ips.contains(&ip) {
                    if let Some(name) = config.hostname.filter(|n| !n.is_empty()) {
                        return name;
                    }
                }
            }
        }
        let auth = self.authorized.read().expect("lock");
        if let Some(desc) = auth.get(fp) {
            if !desc.is_empty() && !desc.eq_ignore_ascii_case("Lan Mouse peer") {
                return desc.clone();
            }
        }
        ip.map(|i| i.to_string())
            .unwrap_or_else(|| short(fp).to_string())
    }

    fn client_ips(&self, id: u64) -> Vec<IpAddr> {
        self.client_manager
            .get_state(id)
            .map(|(c, s)| c.fix_ips.into_iter().chain(s.ips).collect())
            .unwrap_or_default()
    }

    fn resolve_link(
        &self,
        to: Option<&str>,
    ) -> Result<(Fingerprint, LinkSender, String), (u8, String)> {
        let mut links = self.links.senders();
        links.sort_by(|a, b| a.0.cmp(&b.0));
        if links.is_empty() {
            return Err((2, "no linked PC".into()));
        }
        let Some(raw) = to.map(str::trim).filter(|s| !s.is_empty()) else {
            let (fp, sender) = links.remove(0);
            let name = self.peer_name(&fp);
            return Ok((fp, sender, name));
        };
        let ips = self.links.peer_ips();
        let wanted: Vec<IpAddr> = if let Ok(ip) = raw.parse::<IpAddr>() {
            vec![ip]
        } else if let Ok(id) = raw.parse::<u64>() {
            self.client_ips(id)
        } else {
            self.client_manager
                .get_client_states()
                .into_iter()
                .filter(|(_, c, _)| {
                    c.hostname
                        .as_deref()
                        .is_some_and(|h| h.eq_ignore_ascii_case(raw))
                })
                .flat_map(|(_, c, s)| c.fix_ips.into_iter().chain(s.ips))
                .collect()
        };
        for (fp, sender) in links {
            let name = self.peer_name(&fp);
            let ip_match = ips.get(&fp).is_some_and(|ip| wanted.contains(ip));
            if name.eq_ignore_ascii_case(raw) || fp.eq_ignore_ascii_case(raw) || ip_match {
                return Ok((fp, sender, name));
            }
        }
        let mut known: Vec<String> = self
            .client_manager
            .get_client_states()
            .into_iter()
            .map(|(id, c, _)| {
                let name = c.hostname.unwrap_or_else(|| format!("client {id}"));
                let ips = c
                    .fix_ips
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(",");
                if ips.is_empty() {
                    name
                } else {
                    format!("{name} ({ips})")
                }
            })
            .collect();
        if known.is_empty() {
            known.push("none".into());
        }
        Err((
            3,
            format!(
                "unknown or offline peer: {raw}. Known peers: {}",
                known.join(", ")
            ),
        ))
    }

    fn send_message(
        &self,
        to: Option<&str>,
        topic: String,
        text: String,
    ) -> Result<String, (u8, String)> {
        let topic = topic.trim().to_string();
        if !crate::door::is_door_topic(&topic) && !self.config.messages_enabled() {
            return Err((
                2,
                "messages are off. Tap F1 and turn on Transfer mode in Options for this session."
                    .into(),
            ));
        }
        if topic.is_empty() {
            return Err((3, "topic is empty".into()));
        }
        if text.len() > MAX_MESSAGE_BYTES {
            return Err((
                4,
                format!(
                    "message is {} bytes; the limit is {MAX_MESSAGE_BYTES} bytes",
                    text.len()
                ),
            ));
        }
        let (fp, link, name) = self.resolve_link(to)?;
        log::info!(
            "sending message topic {topic} ({} bytes) to {}",
            text.len(),
            short(&fp)
        );
        let log_text = (topic == "note").then(|| text.clone());
        link.send(Frame::new(Header::Message { topic, text }));
        if let Some(note) = log_text {
            crate::desk::append("out", &self.local_name, &note);
        }
        Ok(format!("sent to {name}"))
    }

    async fn send_files(
        &mut self,
        paths: Vec<PathBuf>,
        to: Option<&str>,
        open: bool,
    ) -> Result<String, (u8, String)> {
        if !self.config.files_enabled() {
            return Err((
                2,
                "file transfer is off. Tap F1 and turn on Transfer mode in Options for this session."
                    .into(),
            ));
        }
        let out = match tokio::task::spawn_blocking(move || files::collect(&paths)).await {
            Ok(Ok(out)) => out,
            Ok(Err(e)) => {
                return Err((3, format!("cannot read files: {e}")));
            }
            Err(_) => return Err((3, "cannot read files".into())),
        };
        if out.entries.is_empty() {
            return Err((3, "no files to send".into()));
        }
        if out.total > self.config.file_auto_limit {
            let msg = format!(
                "files total {} MiB, above the limit of {} MiB; not sending",
                out.total >> 20,
                self.config.file_auto_limit >> 20
            );
            log::info!("{msg}");
            return Err((4, msg));
        }
        let targets = if to.is_some() {
            vec![self.resolve_link(to)?]
        } else {
            let mut links = self.links.senders();
            links.sort_by(|a, b| a.0.cmp(&b.0));
            if links.is_empty() {
                return Err((2, "no linked PC".into()));
            }
            links
                .into_iter()
                .map(|(fp, sender)| {
                    let name = self.peer_name(&fp);
                    (fp, sender, name)
                })
                .collect()
        };
        let items = out.entries.len() as u64;
        let total = out.total;
        let item_name = batch_name(&out.entries);
        self.next_batch += 1;
        let batch = self.next_batch;
        if let Some(prev) = self.outgoing.take() {
            prev.cancel();
        }
        let cancel = CancellationToken::new();
        self.outgoing = Some(cancel.clone());
        let out = Rc::new(out);
        let mut sent_to = Vec::new();
        for (fp, link, name) in targets {
            sent_to.push(name.clone());
            log::info!(
                "sending {} item(s), {} bytes, to {}",
                out.entries.len(),
                out.total,
                short(&fp)
            );
            link.send(Frame::new(Header::FilesBegin {
                batch,
                entries: out.entries.clone(),
                total: out.total,
                open,
            }));
            self.emit_transfer("sent", &name, &item_name, items, 0, total, "started");
            let out = out.clone();
            let cancel = cancel.clone();
            let event_tx = self.event_tx.clone();
            let event_tx_file = self.event_tx.clone();
            let from = self.local_name.clone();
            let peer = name.clone();
            let progress_name = item_name.clone();
            spawn_local(async move {
                let started = Instant::now();
                let mut last_emit = Instant::now();
                let mut last_percent = 0u8;
                let emit = |bytes: u64, state: &str| {
                    let _ = event_tx.send(FrontendEvent::Stream(StreamEvent::Transfer {
                        direction: "sent".into(),
                        peer: peer.clone(),
                        name: progress_name.clone(),
                        items,
                        bytes: bytes.min(total),
                        total,
                        percent: transfer_percent(bytes, total),
                        state: state.into(),
                    }));
                };
                tokio::select! {
                    ok = files::send(&link, batch, &out, |sent| {
                        let percent = transfer_percent(sent, total);
                        if last_emit.elapsed() >= Duration::from_millis(150)
                            && percent != last_percent
                        {
                            last_emit = Instant::now();
                            last_percent = percent;
                            emit(sent, "progress");
                        }
                    }) => {
                        if ok {
                            let secs = started.elapsed().as_secs_f64().max(0.001);
                            log::info!(
                                "sent files to {} ({:.1} MiB/s)",
                                short(&fp),
                                out.total as f64 / secs / 1048576.0
                            );
                            let _ = event_tx_file.send(FrontendEvent::Stream(StreamEvent::File {
                                direction: "sent".into(),
                                from,
                                items,
                                bytes: total,
                            }));
                            emit(total, "done");
                        } else if cancel.is_cancelled() {
                            link.send(Frame::new(Header::FilesCancel { batch }));
                            emit(0, "cancelled");
                        } else {
                            link.send(Frame::new(Header::FilesCancel { batch }));
                            emit(0, "failed");
                        }
                    }
                    _ = cancel.cancelled() => {
                        log::info!("file transfer to {} cancelled", short(&fp));
                        link.send(Frame::new(Header::FilesCancel { batch }));
                        emit(0, "cancelled");
                    }
                }
            });
        }
        Ok(format!("sent {items} item(s) to {}", sent_to.join(", ")))
    }

    async fn link_event(&mut self, ev: LinkEvent) {
        match ev {
            // Contents copied while unlinked are not sent on link up: both
            // sides would send theirs and end up swapping clipboards.
            LinkEvent::Up(fp) => {
                let peer = self.peer_name(&fp);
                log::debug!("linked with {} ({peer})", short(&fp));
                self.emit(StreamEvent::Link {
                    state: "up".into(),
                    peer,
                });
            }
            LinkEvent::Down(fp) => {
                let peer = self.peer_name(&fp);
                self.emit(StreamEvent::Link {
                    state: "down".into(),
                    peer,
                });
                let keys: Vec<_> = self
                    .incoming
                    .keys()
                    .filter(|(f, _)| *f == fp)
                    .cloned()
                    .collect();
                let peer = self.peer_name(&fp);
                for k in keys {
                    if let Some(inc) = self.incoming.remove(&k) {
                        log::warn!("file transfer from {} interrupted", short(&fp));
                        let name = first_root_name(&inc.roots);
                        let items = inc.roots.len() as u64;
                        let total = inc.total;
                        inc.discard();
                        self.emit_transfer("received", &peer, &name, items, 0, total, "failed");
                    }
                }
            }
            LinkEvent::Frame(fp, frame) => self.frame(fp, frame).await,
        }
    }

    async fn frame(&mut self, fp: Fingerprint, frame: Frame) {
        match frame.header {
            Header::Ping => {}
            Header::Note { text } => {
                if !self.config.messages_enabled() {
                    log::debug!("note from {} ignored: extras are off", short(&fp));
                    return;
                }
                let text = truncate_utf8(&text, MAX_MESSAGE_BYTES).to_string();
                let from = self.peer_name(&fp);
                let from_ip = self
                    .links
                    .peer_ip(&fp)
                    .map(|i| i.to_string())
                    .unwrap_or_default();
                log::info!("note from {from}: {text}");
                crate::desk::append("in", &from, &text);
                self.emit(StreamEvent::Message {
                    from: from.clone(),
                    from_ip,
                    topic: "note".into(),
                    text: text.clone(),
                    time: now_rfc3339(),
                });
                let body = format!("From {from}: {text}");
                tokio::task::spawn_blocking(move || notify_note(&body));
            }
            Header::Message { topic, text } => {
                if crate::door::is_door_topic(&topic) {
                    self.handle_door_frame(fp, &topic, &text);
                    return;
                }
                if !self.config.messages_enabled() {
                    log::debug!("message from {} ignored: extras are off", short(&fp));
                    return;
                }
                if text.len() > MAX_MESSAGE_BYTES {
                    log::warn!(
                        "message from {} rejected: {} bytes above the {MAX_MESSAGE_BYTES} byte limit",
                        short(&fp),
                        text.len()
                    );
                    return;
                }
                let from = self.peer_name(&fp);
                let from_ip = self
                    .links
                    .peer_ip(&fp)
                    .map(|i| i.to_string())
                    .unwrap_or_default();
                log::info!("message from {from} topic {topic} ({} bytes)", text.len());
                self.emit(StreamEvent::Message {
                    from: from.clone(),
                    from_ip,
                    topic: topic.clone(),
                    text: text.clone(),
                    time: now_rfc3339(),
                });
                if topic == "note" {
                    crate::desk::append("in", &from, &text);
                    let body = format!("From {from}: {text}");
                    tokio::task::spawn_blocking(move || notify_note(&body));
                }
            }
            Header::Clip { parts } => {
                if !self.config.clipboard {
                    return;
                }
                let Some(parts) = split_parts(&parts, frame.body) else {
                    log::warn!("malformed clipboard from {}", short(&fp));
                    return;
                };
                let data = ClipData::Parts(parts);
                log::debug!("clipboard from {}: {}", short(&fp), data.describe());
                self.apply(data).await;
            }
            Header::FilesBegin {
                batch,
                entries,
                total,
                open,
            } => {
                if !self.config.files_enabled() {
                    return;
                }
                if total > self.config.file_auto_limit {
                    log::info!(
                        "ignoring {total} bytes of files from {}: above limit",
                        short(&fp)
                    );
                    return;
                }
                let from = self.peer_name(&fp);
                match files::Incoming::begin(
                    &self.config.download_dir,
                    entries,
                    total,
                    self.generation,
                    open,
                ) {
                    Ok(inc) => {
                        log::info!("receiving {total} bytes of files from {}", short(&fp));
                        let name = first_root_name(&inc.roots);
                        let items = inc.roots.len() as u64;
                        self.incoming.insert((fp, batch), inc);
                        self.emit_transfer("received", &from, &name, items, 0, total, "started");
                    }
                    Err(e) => log::warn!("rejecting files from {}: {e}", short(&fp)),
                }
            }
            Header::FileData { batch, index } => {
                let key = (fp.clone(), batch);
                let mut failed: Option<String> = None;
                let mut progress: Option<(u64, u64, u8, String, u64)> = None;
                {
                    let Some(inc) = self.incoming.get_mut(&key) else {
                        return;
                    };
                    match inc.data(index, &frame.body).await {
                        Err(e) => failed = Some(e.to_string()),
                        Ok(()) => {
                            if inc.last_progress.elapsed() >= Duration::from_millis(150) {
                                let percent = transfer_percent(inc.received, inc.total);
                                if percent != inc.last_percent {
                                    inc.last_progress = Instant::now();
                                    inc.last_percent = percent;
                                    progress = Some((
                                        inc.received,
                                        inc.total,
                                        percent,
                                        first_root_name(&inc.roots),
                                        inc.roots.len() as u64,
                                    ));
                                }
                            }
                        }
                    }
                }
                if let Some(e) = failed {
                    log::warn!("file transfer from {} failed: {e}", short(&key.0));
                    let peer = self.peer_name(&key.0);
                    if let Some(inc) = self.incoming.remove(&key) {
                        let name = first_root_name(&inc.roots);
                        let items = inc.roots.len() as u64;
                        let total = inc.total;
                        inc.discard();
                        self.emit_transfer("received", &peer, &name, items, 0, total, "failed");
                    }
                    return;
                }
                if let Some((bytes, total, _percent, name, items)) = progress {
                    let peer = self.peer_name(&key.0);
                    self.emit_transfer("received", &peer, &name, items, bytes, total, "progress");
                }
            }
            Header::FilesEnd { batch } => {
                if !self.config.files_enabled() {
                    if let Some(inc) = self.incoming.remove(&(fp.clone(), batch)) {
                        inc.discard();
                    }
                    return;
                }
                let Some(mut inc) = self.incoming.remove(&(fp.clone(), batch)) else {
                    return;
                };
                let from = self.peer_name(&fp);
                let name = first_root_name(&inc.roots);
                let items = inc.roots.len() as u64;
                let total = inc.total;
                if let Err(e) = inc.end().await {
                    log::warn!("file transfer from {} failed: {e}", short(&fp));
                    inc.discard();
                    self.emit_transfer("received", &from, &name, items, 0, total, "failed");
                    return;
                }
                log::info!(
                    "received {} bytes of files from {from} into {:?}",
                    inc.total,
                    self.config.download_dir
                );
                let count = inc.roots.len();
                self.emit(StreamEvent::File {
                    direction: "received".into(),
                    from: from.clone(),
                    items: count as u64,
                    bytes: inc.total,
                });
                self.emit_transfer("received", &from, &name, items, total, total, "done");
                let dir = self.config.download_dir.clone();
                let first = inc
                    .roots
                    .first()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned());
                let roots = inc.roots.clone();
                let open_paths = inc.open.then(|| roots.clone());
                tokio::task::spawn_blocking(move || {
                    notify_received(count, first.as_deref(), &dir, Some(&from));
                });
                if let Some(paths) = open_paths {
                    tokio::task::spawn_blocking(move || open_received(&paths));
                }
                if inc.clip_generation == self.generation {
                    self.apply(ClipData::Files(roots)).await;
                } else {
                    log::info!("clipboard changed meanwhile; files kept in the download folder");
                }
            }
            Header::FilesCancel { batch } => {
                if let Some(inc) = self.incoming.remove(&(fp.clone(), batch)) {
                    log::info!("file transfer from {} cancelled by sender", short(&fp));
                    let peer = self.peer_name(&fp);
                    let name = first_root_name(&inc.roots);
                    let items = inc.roots.len() as u64;
                    let total = inc.total;
                    inc.discard();
                    self.emit_transfer("received", &peer, &name, items, 0, total, "cancelled");
                }
            }
        }
    }

    /// Put received contents on the local clipboard without echoing them back.
    async fn apply(&mut self, data: ClipData) {
        let digest = data.digest();
        self.last_applied = Some(digest);
        self.last_seen = Some(digest);
        self.suppress_until = Instant::now() + SUPPRESS;
        let result = tokio::task::spawn_blocking(move || clipboard::write(&data)).await;
        self.suppress_until = Instant::now() + SUPPRESS;
        match result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => log::warn!("could not set clipboard: {e}"),
            Err(e) => log::warn!("could not set clipboard: {e}"),
        }
    }
}

/// One small desktop note so a received file never arrives silently.
fn notify_received(count: usize, first: Option<&str>, dir: &std::path::Path, sender: Option<&str>) {
    #[cfg(target_os = "linux")]
    {
        let what = match (count, first) {
            (1, Some(name)) => format!("Saved {name}"),
            (n, _) => format!("Saved {n} items"),
        };
        let body = format!("{what} in {}", dir.display());
        let title = match sender {
            Some(name) => format!("Files from {name}"),
            None => "Files received".into(),
        };
        let _ = std::process::Command::new("notify-send")
            .args(["-a", "Lan Mouse", "-i", "folder-download", &title, &body])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (count, first, dir, sender);
    }
}

/// Open received files on this PC (used when a viewer receives dropped files).
fn open_received(paths: &[PathBuf]) {
    #[cfg(target_os = "linux")]
    {
        for path in paths {
            let _ = std::process::Command::new("xdg-open")
                .arg(path)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }
    #[cfg(windows)]
    {
        for path in paths {
            let _ = std::process::Command::new("explorer")
                .arg(path)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }
    #[cfg(target_os = "macos")]
    {
        for path in paths {
            let _ = std::process::Command::new("open")
                .arg(path)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
    }
}

fn transfer_percent(bytes: u64, total: u64) -> u8 {
    if total == 0 {
        return 100;
    }
    ((bytes.min(total) as u128 * 100) / total as u128).min(100) as u8
}

fn batch_name(entries: &[FileEntry]) -> String {
    entries
        .first()
        .map(|e| e.path.split('/').next().unwrap_or("").to_string())
        .unwrap_or_default()
}

fn first_root_name(roots: &[PathBuf]) -> String {
    roots
        .first()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis().min(u64::MAX as u128) as u64
}

fn door_error(
    id: String,
    to: &str,
    error: impl Into<String>,
    started: Instant,
) -> crate::door::DoorReply {
    crate::door::DoorReply {
        v: crate::door::DOOR_VERSION,
        id,
        from: String::new(),
        to: to.to_string(),
        ok: false,
        answer: None,
        error: Some(error.into()),
        time_ms: elapsed_ms(started),
    }
}

fn truncate_utf8(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    rfc3339(secs)
}

/// Format Unix seconds as UTC RFC 3339 without a date dependency.
fn rfc3339(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Show a note from the other PC as a desktop message.
fn notify_note(text: &str) {
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("notify-send")
            .args([
                "-a",
                "Lan Mouse",
                "-i",
                "dialog-information",
                "Lan Mouse message",
                text,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MessageBoxW,
        };
        use windows::core::HSTRING;
        let body = HSTRING::from(text);
        let title = HSTRING::from("Lan Mouse message");
        // SAFETY: both strings are valid NUL-terminated UTF-16 for the call.
        unsafe {
            let _ = MessageBoxW(
                None,
                &body,
                &title,
                MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
            );
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = text;
    }
}

fn clip_frame(parts: &[(ClipKind, Vec<u8>)]) -> Frame {
    let header = Header::Clip {
        parts: parts
            .iter()
            .map(|(kind, d)| ClipPart {
                kind: *kind,
                len: d.len() as u64,
            })
            .collect(),
    };
    let body = parts.iter().flat_map(|(_, d)| d.iter().copied()).collect();
    Frame::with_body(header, body)
}

fn split_parts(parts: &[ClipPart], body: Vec<u8>) -> Option<Vec<(ClipKind, Vec<u8>)>> {
    let total: u64 = parts.iter().map(|p| p.len).sum();
    if total != body.len() as u64 {
        return None;
    }
    let mut out = Vec::new();
    let mut offset = 0usize;
    for p in parts {
        let end = offset + p.len as usize;
        out.push((p.kind, body[offset..end].to_vec()));
        offset = end;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_formats_utc() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_797_465_600), "2026-12-17T00:00:00Z");
        assert_eq!(rfc3339(1_709_210_096), "2024-02-29T12:34:56Z");
    }

    #[test]
    fn transfer_percent_covers_edges() {
        assert_eq!(transfer_percent(0, 0), 100);
        assert_eq!(transfer_percent(0, 100), 0);
        assert_eq!(transfer_percent(50, 100), 50);
        assert_eq!(transfer_percent(99, 100), 99);
        assert_eq!(transfer_percent(100, 100), 100);
        assert_eq!(transfer_percent(150, 100), 100);
    }

    #[test]
    fn long_utf8_is_cut_on_a_char_boundary() {
        let text = "é".repeat(10);
        let cut = truncate_utf8(&text, 5);
        assert!(cut.len() <= 5);
        assert!(cut.is_char_boundary(cut.len()));
        assert_eq!(cut, "éé");
    }
}
