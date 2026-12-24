use crate::{
    capture::{Capture, CaptureType, ICaptureEvent},
    client::ClientManager,
    config::{Config, ConfigClient},
    connect::{ConnectionHandle, LanMouseConnection},
    crypto,
    dns::{DnsEvent, DnsResolver},
    emulation::{Emulation, EmulationEvent},
    listen::{LanMouseListener, ListenerCreationError},
};
use futures::StreamExt;
use lan_mouse_ipc::{
    AsyncFrontendListener, ClientHandle, FrontendEvent, FrontendRequest, IpcError,
    IpcListenerCreationError, MAX_PEERS, Position, Status,
};
use log;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs, io,
    net::{IpAddr, SocketAddr},
    rc::Rc,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};
use thiserror::Error;
use tokio::{
    process::Command,
    signal,
    sync::{Notify, mpsc},
};

#[derive(Debug, Error)]
pub enum ServiceError {
    #[error(transparent)]
    IpcListen(#[from] IpcListenerCreationError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    ListenError(#[from] ListenerCreationError),
    #[error("failed to load certificate: `{0}`")]
    Certificate(#[from] crypto::Error),
}

pub struct Service {
    /// configuration
    config: Config,
    /// input capture
    capture: Capture,
    /// input emulation
    emulation: Emulation,
    /// dns resolver
    resolver: DnsResolver,
    /// starts the same outgoing workers used by capture sends and recovery
    connection: Rc<ConnectionHandle>,
    /// frontend listener
    frontend_listener: AsyncFrontendListener,
    /// authorized public key sha256 fingerprints
    authorized_keys: Arc<RwLock<HashMap<String, String>>>,
    /// (outgoing) client information
    client_manager: ClientManager,
    /// current port
    port: u16,
    /// the public key fingerprint for (D)TLS
    public_key_fingerprint: String,
    /// commands for notes, messages and files through the share task
    share_tx: Option<mpsc::UnboundedSender<crate::share::ShareCommand>>,
    /// events from the share task (stream lines and send results)
    share_events: mpsc::UnboundedReceiver<FrontendEvent>,
    /// keeps the share event channel open when sharing is disabled
    _share_event_tx: mpsc::UnboundedSender<FrontendEvent>,
    /// notify for pending frontend events
    frontend_event_pending: Notify,
    /// frontend events queued for sending
    pending_frontend_events: VecDeque<FrontendEvent>,
    /// status of input capture (enabled / disabled)
    capture_status: Status,
    /// status of input emulation (enabled / disabled)
    emulation_status: Status,
    /// game mode keeps the mouse and keyboard on this PC
    game_mode: bool,
    /// keyboard and mouse sharing is enabled by the user's switch
    input_sharing: bool,
    /// client that currently owns the captured pointer, if any
    active_capture_client: Option<ClientHandle>,
    /// target chosen by the quick switch hotkey, until capture enters it
    pending_switch: Option<ClientHandle>,
    /// the quick switch hotkey asked to return to this PC
    switching_back: bool,
    /// last quick switch target, so repeated presses cycle through peers
    last_switch_target: Option<ClientHandle>,
    /// last time any peer was seen; used for idle shutdown
    last_peer_seen: Instant,
    /// return barriers for peers that entered this PC, one per peer IP
    incoming: IncomingBarriers,
    /// client at the returned-to edge, captured again once the peer releases
    /// control after a return barrier (one push returns the cursor)
    resume_after_return: Option<(IpAddr, ClientHandle)>,
    next_trigger_handle: u64,
}

#[derive(Debug)]
struct Incoming {
    fingerprint: String,
    addr: SocketAddr,
    pos: Position,
    /// When this peer last sent Enter. Hits on the return-edge
    /// EnterOnly barrier within RETURN_BARRIER_GRACE of this
    /// instant are ignored so the arriving pointer is not bounced
    /// back immediately.
    last_entered: Instant,
}

/// Return barriers for peers that control this PC.
///
/// Keyed by peer IP, not by `SocketAddr`: the peer's UDP source port changes
/// on reconnect. A barrier left over from an old port stays on the edge, the
/// edge handler sees an incoming barrier and drops the outgoing capture on
/// every push, so the cursor sticks at the edge instead of going back to the
/// left PC. One barrier per peer, and a Leave from any port of that peer
/// clears it.
#[derive(Default)]
struct IncomingBarriers {
    conns: HashSet<SocketAddr>,
    info: HashMap<ClientHandle, Incoming>,
}

impl IncomingBarriers {
    fn is_empty(&self) -> bool {
        self.info.is_empty()
    }

    fn contains_addr(&self, addr: SocketAddr) -> bool {
        self.conns.contains(&addr)
    }

    fn get(&self, handle: &ClientHandle) -> Option<&Incoming> {
        self.info.get(handle)
    }

    fn find_mut_by_addr(&mut self, addr: SocketAddr) -> Option<&mut Incoming> {
        self.info.values_mut().find(|i| i.addr == addr)
    }

    #[cfg(test)]
    fn has_barrier_at(&self, pos: Position) -> bool {
        self.info.values().any(|i| i.pos == pos)
    }

    /// Add a barrier for a new Enter. Returns old handles for the same peer
    /// that must be destroyed.
    fn insert(&mut self, handle: ClientHandle, incoming: Incoming) -> Vec<ClientHandle> {
        // One barrier per peer IP: drop older barriers for the same peer, for
        // example after a reconnect from a new source port.
        let stale: Vec<ClientHandle> = self
            .info
            .iter()
            .filter(|(h, i)| **h != handle && i.addr.ip() == incoming.addr.ip())
            .map(|(h, _)| *h)
            .collect();
        for h in &stale {
            if let Some(old) = self.info.remove(h) {
                self.conns.remove(&old.addr);
            }
        }
        self.conns.insert(incoming.addr);
        self.info.insert(handle, incoming);
        stale
    }

    /// Remove barriers matching `addr`. Returns the removed handles and their
    /// peer addresses.
    fn addrs(&self) -> Vec<SocketAddr> {
        self.info.values().map(|i| i.addr).collect()
    }

    fn remove_addr(&mut self, addr: SocketAddr) -> Vec<(ClientHandle, SocketAddr)> {
        // Match by peer IP too: a Leave can arrive from a new source port
        // after a reconnect. Left unmatched, the old barrier stays on the
        // edge and blocks the outgoing capture forever.
        let handles: Vec<ClientHandle> = self
            .info
            .iter()
            .filter(|(_, i)| i.addr == addr || i.addr.ip() == addr.ip())
            .map(|(h, _)| *h)
            .collect();
        handles
            .into_iter()
            .filter_map(|h| {
                let old = self.info.remove(&h)?;
                self.conns.remove(&old.addr);
                Some((h, old.addr))
            })
            .collect()
    }
}

impl Service {
    pub async fn new(config: Config) -> Result<Self, ServiceError> {
        // Never keep a stale left-button/drop marker from blocking screen edges.
        crate::extras::clear_input_markers();
        let client_manager = ClientManager::default();
        for client in config.clients() {
            client_manager.add_with_config(client);
        }

        // load certificate
        let cert = crypto::load_or_generate_key_and_cert(config.cert_path())?;
        let public_key_fingerprint = crypto::certificate_fingerprint(&cert);

        // create frontend communication adapter, exit if already running
        let frontend_listener = AsyncFrontendListener::new().await?;

        let authorized_keys = Arc::new(RwLock::new(config.authorized_fingerprints()));
        // listener + connection
        let listener =
            LanMouseListener::new(config.port(), cert.clone(), authorized_keys.clone()).await?;
        let resolver = DnsResolver::new()?;
        let conn = LanMouseConnection::new(cert.clone(), client_manager.clone(), resolver.lookup());
        let connection = conn.handle();

        // clipboard and file sharing over a separate, reliable link
        let (share_event_tx, share_events) = mpsc::unbounded_channel();
        let share_tx = crate::share::spawn(
            crate::share::ShareConfig::from_config(&config),
            cert.clone(),
            authorized_keys.clone(),
            client_manager.clone(),
            share_event_tx.clone(),
        );

        // input capture + emulation
        let capture_backend = config.capture_backend().map(|b| b.into());
        let capture = Capture::new(capture_backend, conn, config.release_bind());
        let emulation_backend = config.emulation_backend().map(|b| b.into());
        let emulation = Emulation::new(emulation_backend, listener);

        let port = config.port();
        let input_sharing = config.input_sharing_enabled();
        let service = Self {
            config,
            capture,
            emulation,
            frontend_listener,
            resolver,
            connection,
            share_tx,
            share_events,
            _share_event_tx: share_event_tx,
            authorized_keys,
            public_key_fingerprint,
            client_manager,
            frontend_event_pending: Default::default(),
            port,
            pending_frontend_events: Default::default(),
            capture_status: Default::default(),
            emulation_status: Default::default(),
            game_mode: false,
            input_sharing,
            active_capture_client: None,
            pending_switch: None,
            switching_back: false,
            last_switch_target: None,
            last_peer_seen: Instant::now(),
            incoming: Default::default(),
            resume_after_return: None,
            next_trigger_handle: 0,
        };
        write_capture_state(false);
        Ok(service)
    }

    pub async fn run(&mut self) -> Result<(), ServiceError> {
        crate::door::spawn_server(self.config.door_settings());
        let active = self.client_manager.active_clients();
        for handle in active.iter() {
            // small hack: `activate_client()` checks, if the client
            // is already active in client_manager and does not create a
            // capture barrier in that case so we have to deactivate it first
            self.client_manager.deactivate_client(*handle);
        }

        for handle in active {
            self.activate_client(handle);
        }

        // Register for Ctrl+C and SIGTERM (systemd stop/restart) once and keep
        // both listeners alive for the whole loop, so no signal is missed.
        #[cfg(unix)]
        let mut sigterm = signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to wait for SIGTERM");
        let shutdown = async {
            #[cfg(unix)]
            tokio::select! {
                r = signal::ctrl_c() => r.expect("failed to wait for CTRL+C"),
                _ = sigterm.recv() => {}
            }
            #[cfg(not(unix))]
            signal::ctrl_c().await.expect("failed to wait for CTRL+C");
        };
        tokio::pin!(shutdown);

        let mut idle_tick = tokio::time::interval(Duration::from_secs(30));
        idle_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        idle_tick.tick().await;
        loop {
            tokio::select! {
                _ = idle_tick.tick() => {
                    if self.check_idle_shutdown() {
                        break;
                    }
                }
                request = self.frontend_listener.next() => self.handle_frontend_request(request),
                _ = self.frontend_event_pending.notified() => self.handle_frontend_pending().await,
                event = self.emulation.event() => self.handle_emulation_event(event),
                event = self.capture.event() => self.handle_capture_event(event),
                event = self.resolver.event() => self.handle_resolver_event(event),
                event = self.share_events.recv() => {
                    if let Some(event) = event {
                        self.notify_frontend(event);
                    }
                }
                _ = self.config.changed() => self.handle_config_change(),
                _ = &mut shutdown => break,
            }
        }

        write_capture_state(false);
        log::info!("terminating service ...");
        log::debug!("terminating capture ...");
        self.capture.terminate().await;
        log::debug!("terminating emulation ...");
        self.emulation.terminate().await;
        log::debug!("terminating dns resolver ...");
        self.resolver.terminate().await;

        Ok(())
    }

    /// Shut the daemon down when no peer has been seen for the configured
    /// number of minutes. The systemd unit does not restart a clean exit; on
    /// Linux the wake timer starts it again when the peer answers ping.
    fn check_idle_shutdown(&mut self) -> bool {
        let Some(limit) = self.config.idle_shutdown_duration() else {
            return false;
        };
        let peer_seen = !self.incoming.is_empty()
            || self
                .client_manager
                .get_client_states()
                .iter()
                .any(|(_, _, state)| state.alive || state.active_addr.is_some());
        if peer_seen {
            self.last_peer_seen = Instant::now();
            return false;
        }
        if self.last_peer_seen.elapsed() >= limit {
            log::warn!(
                "no peer detected for {} minute(s); shutting Lan Mouse off",
                self.config.idle_shutdown_minutes()
            );
            crate::extras::clear();
            return true;
        }
        false
    }

    fn handle_frontend_request(&mut self, request: Option<Result<FrontendRequest, IpcError>>) {
        let request = match request.expect("frontend listener closed") {
            Ok(r) => r,
            Err(e) => return log::error!("error receiving request: {e}"),
        };
        match request {
            FrontendRequest::Activate(handle, active) => {
                self.set_client_active(handle, active);
                self.save_config();
            }
            FrontendRequest::AuthorizeKey(desc, fp) => {
                self.add_authorized_key(desc, fp);
                self.save_config();
            }
            FrontendRequest::ChangePort(port) => self.change_port(port),
            FrontendRequest::Create => {
                self.add_client();
                self.save_config();
            }
            FrontendRequest::Delete(handle) => {
                self.remove_client(handle);
                self.save_config();
            }
            FrontendRequest::EnableCapture => self.capture.reenable(),
            FrontendRequest::EnableEmulation => self.emulation.reenable(),
            FrontendRequest::SetGameMode(mode) => match mode {
                Some(on) => self.set_game_mode(on),
                None => self.notify_frontend(FrontendEvent::GameMode(self.game_mode)),
            },
            FrontendRequest::ToggleGameMode => self.set_game_mode(!self.game_mode),
            FrontendRequest::Enumerate() => self.enumerate(),
            FrontendRequest::UpdateFixIps(handle, fix_ips) => {
                self.update_fix_ips(handle, fix_ips);
                self.save_config();
            }
            FrontendRequest::UpdateHostname(handle, host) => {
                self.update_hostname(handle, host);
                self.save_config();
            }
            FrontendRequest::UpdatePort(handle, port) => {
                self.update_port(handle, port);
                self.save_config();
            }
            FrontendRequest::UpdatePosition(handle, pos) => {
                self.update_pos(handle, pos);
                self.save_config();
            }
            FrontendRequest::ResolveDns(handle) => self.resolve(handle),
            FrontendRequest::Sync => self.sync_frontend(),
            FrontendRequest::RemoveAuthorizedKey(key) => {
                self.remove_authorized_key(key);
                self.save_config();
            }
            FrontendRequest::UpdateEnterHook(handle, enter_hook) => {
                self.update_enter_hook(handle, enter_hook)
            }
            FrontendRequest::UpdateLeaveHook(handle, leave_hook) => {
                self.update_leave_hook(handle, leave_hook)
            }
            FrontendRequest::SaveConfiguration => self.save_config(),
            FrontendRequest::Note(text) => {
                if let Some(tx) = &self.share_tx {
                    let _ = tx.send(crate::share::ShareCommand::Note(text));
                } else {
                    log::warn!("note not sent: clipboard and file sharing are off");
                }
            }
            FrontendRequest::SendMessage { to, topic, text } => {
                if let Some(tx) = &self.share_tx {
                    let _ = tx.send(crate::share::ShareCommand::SendMessage { to, topic, text });
                } else {
                    self.notify_frontend(FrontendEvent::SendResult {
                        code: 2,
                        message: "no linked PC".into(),
                    });
                }
            }
            FrontendRequest::SendFiles { paths, to, open } => {
                let paths = paths.into_iter().map(std::path::PathBuf::from).collect();
                if let Some(tx) = &self.share_tx {
                    let _ = tx.send(crate::share::ShareCommand::SendFiles { paths, to, open });
                } else {
                    self.notify_frontend(FrontendEvent::SendResult {
                        code: 2,
                        message: "no linked PC".into(),
                    });
                }
            }
            FrontendRequest::CancelTransfer => {
                if let Some(tx) = &self.share_tx {
                    let _ = tx.send(crate::share::ShareCommand::CancelTransfer);
                }
            }
            FrontendRequest::PublishEvent(event) => {
                self.notify_frontend(FrontendEvent::Stream(event));
            }
            FrontendRequest::SwitchClient { key, to } => self.switch_request(key, to),
            FrontendRequest::Door { id, to, cmd, arg } => {
                if let Some(tx) = &self.share_tx {
                    let _ = tx.send(crate::share::ShareCommand::DoorSend { id, to, cmd, arg });
                } else {
                    self.notify_frontend(FrontendEvent::DoorReply {
                        id,
                        from: String::new(),
                        to,
                        ok: false,
                        answer: None,
                        error: Some("door is not running".into()),
                        time_ms: 0,
                    });
                }
            }
        }
    }

    /// Per-PC switch (`lan-mouse switch --to <peer>` or `--key f1..f3`) and
    /// Super+Alt+F1/F2/F3. With no target, cycles through connected peers or
    /// comes back here when controlling a peer.
    fn switch_request(&mut self, key: Option<String>, to: Option<String>) {
        if key.is_some() && to.is_some() {
            self.refuse_switch("Use either a switch key or a target PC, not both.");
            return;
        }
        let local = crate::handoff::local_name();
        if let Some(key) = key {
            self.switch_key(&key, &local);
            return;
        }
        if let Some(to) = to {
            let to = to.trim().to_string();
            if crate::switch::normalize_key(&to).is_ok() {
                self.switch_key(&to, &local);
            } else {
                self.switch_to_peer(&to, &local);
            }
            return;
        }
        if self.active_capture_client.is_some() {
            self.switch_to_local(&local);
            return;
        }
        if self.game_mode {
            self.refuse_switch("Game mode is on. Switch is off.");
            return;
        }
        let candidates: Vec<ClientHandle> = self
            .connected_peers()
            .into_iter()
            .map(|(handle, _)| handle)
            .collect();
        let Some(target) = crate::switch::next_connected(&candidates, self.last_switch_target)
        else {
            self.refuse_switch("No other PC is connected.");
            return;
        };
        self.begin_switch_to(target);
    }

    fn switch_key(&mut self, key: &str, local: &str) {
        let key = match crate::switch::normalize_key(key) {
            Ok(key) => key,
            Err(message) => {
                self.refuse_switch(&message);
                return;
            }
        };
        let configured = self.config.switch_key_peer(&key);
        let connected = self.connected_peers();
        let Some(target) = crate::switch::key_target(&key, configured.as_deref(), &connected)
        else {
            self.refuse_switch(&format!(
                "No connected PC is set for {}.",
                key.to_uppercase()
            ));
            return;
        };
        match target {
            crate::switch::KeyTarget::Local => self.switch_to_local(local),
            crate::switch::KeyTarget::Peer(peer) => {
                if self.game_mode {
                    self.refuse_switch("Game mode is on. Switch is off.");
                } else {
                    self.switch_to_peer(&peer, local);
                }
            }
        }
    }

    fn switch_to_local(&mut self, local: &str) {
        // A switch to a peer may still be in flight before capture enters it.
        // Cancel that too, so "back to this PC" cannot be followed by a late
        // capture on the peer.
        let pending = self.pending_switch.take().is_some();
        self.resume_after_return = None;
        let controlling = self.active_capture_client.is_some() || pending;
        if controlling {
            self.switching_back = self.active_capture_client.is_some();
            self.capture.release();
        }
        // Another PC controls this one right now: give the mouse back to this
        // PC. Tell the peer to release and clear its return barrier on the
        // edge so local input works at once.
        let incoming = self.incoming.addrs();
        for addr in &incoming {
            self.emulation.send_leave_event(*addr);
        }
        for addr in &incoming {
            if let Some(removed) = self.remove_incoming(*addr) {
                self.notify_frontend(FrontendEvent::IncomingDisconnected(removed));
            }
        }
        if controlling || !incoming.is_empty() {
            self.send_switch_result(true, Some(local.to_string()), format!("Back on {local}"));
        } else {
            self.send_switch_result(true, Some(local.to_string()), format!("Already on {local}"));
        }
    }

    fn switch_to_peer(&mut self, peer: &str, local: &str) {
        if self.game_mode {
            self.refuse_switch("Game mode is on. Switch is off.");
            return;
        }
        let clients = self.peers_for_lookup();
        match crate::switch::resolve_peer(peer, local, &clients) {
            crate::switch::SwitchTarget::Local => self.switch_to_local(local),
            crate::switch::SwitchTarget::NotFound => {
                self.refuse_switch(&format!("No PC named `{peer}` is configured."));
            }
            crate::switch::SwitchTarget::Client(handle) => {
                let name = self.client_label(handle);
                let Some((_, state)) = self.client_manager.get_state(handle) else {
                    self.refuse_switch(&format!("No PC named `{peer}` is configured."));
                    return;
                };
                if !state.active {
                    self.refuse_switch(&format!("{name} is not active."));
                    return;
                }
                let connected = state.alive
                    || state.active_addr.is_some()
                    || self.connection.is_connected(handle);
                if !connected {
                    self.refuse_switch(&format!("{name} is not connected."));
                    return;
                }
                if self.active_capture_client == Some(handle) {
                    self.send_switch_result(true, Some(name.clone()), format!("Already on {name}"));
                    return;
                }
                self.begin_switch_to(handle);
            }
        }
    }

    fn connected_peers(&self) -> Vec<(ClientHandle, String)> {
        let mut peers: Vec<(ClientHandle, String)> = self
            .client_manager
            .get_client_states()
            .into_iter()
            .filter(|(handle, _, state)| {
                state.active
                    && (state.alive
                        || state.active_addr.is_some()
                        || self.connection.is_connected(*handle))
            })
            .map(|(handle, _, _)| (handle, self.client_label(handle)))
            .collect();
        peers.sort_by_key(|(handle, _)| *handle);
        peers
    }

    fn peers_for_lookup(&self) -> Vec<(ClientHandle, String, Vec<String>)> {
        self.client_manager
            .get_client_states()
            .into_iter()
            .map(|(handle, config, state)| {
                let mut names: Vec<String> = self
                    .client_manager
                    .get_ips(handle)
                    .unwrap_or_default()
                    .iter()
                    .map(ToString::to_string)
                    .collect();
                if let Some(addr) = state.active_addr {
                    names.push(addr.ip().to_string());
                }
                let hostname = config.hostname.unwrap_or_default();
                (handle, hostname, names)
            })
            .collect()
    }

    fn begin_switch_to(&mut self, target: ClientHandle) {
        let name = self.client_label(target);
        let message = format!("Moving to {name}");
        self.last_switch_target = Some(target);
        self.pending_switch = Some(target);
        self.switching_back = false;
        self.capture.start_client(target);
        self.send_switch_result(true, Some(name), message);
    }

    fn refuse_switch(&mut self, message: &str) {
        log::info!("quick switch: refused: {message}");
        crate::extras::notify("Lan Mouse", message);
        self.notify_frontend(FrontendEvent::SwitchResult {
            ok: false,
            to: None,
            message: message.to_string(),
        });
    }

    fn send_switch_result(&mut self, ok: bool, to: Option<String>, message: String) {
        log::info!("quick switch: {message}");
        self.notify_frontend(FrontendEvent::SwitchResult { ok, to, message });
    }

    fn client_label(&self, handle: ClientHandle) -> String {
        self.client_manager
            .get_state(handle)
            .map(|(config, _)| {
                let ips: Vec<String> = config.fix_ips.iter().map(ToString::to_string).collect();
                match config.hostname.filter(|name| !name.trim().is_empty()) {
                    Some(host) => crate::switch::display_name(&host, &ips),
                    None => ips
                        .first()
                        .cloned()
                        .unwrap_or_else(|| format!("PC {}", handle + 1)),
                }
            })
            .unwrap_or_else(|| "unknown PC".to_string())
    }

    fn save_config(&mut self) {
        let clients = self.client_manager.clients();
        let clients = clients
            .into_iter()
            .map(|(c, s)| ConfigClient {
                ips: HashSet::from_iter(c.fix_ips),
                hostname: c.hostname,
                port: c.port,
                pos: c.pos,
                active: s.active,
                enter_hook: c.cmd,
                leave_hook: c.leave_cmd,
            })
            .collect();
        self.config.set_clients(clients);
        let authorized_keys = self.authorized_keys.read().expect("lock").clone();
        self.config.set_authorized_keys(authorized_keys);
        if let Err(e) = self.config.write_back() {
            log::warn!("failed to write config: {e}");
        }
    }

    fn handle_config_change(&mut self) {
        for h in self.client_manager.registered_clients() {
            self.remove_client(h);
        }
        for c in self.config.clients() {
            let handle = self.client_manager.add_with_config(c);
            log::info!("added client {handle}");
            let (c, s) = self.client_manager.get_state(handle).unwrap();
            if s.active {
                self.client_manager.deactivate_client(handle);
                self.activate_client(handle);
            }
            self.notify_frontend(FrontendEvent::Created(handle, c, s));
        }
        let release_bind = self.config.release_bind();
        self.capture.set_release_bind(release_bind);
        let authorized_keys = self.config.authorized_fingerprints();
        self.authorized_keys
            .write()
            .unwrap()
            .clone_from(&authorized_keys);
        self.sync_frontend();
    }

    async fn handle_frontend_pending(&mut self) {
        while let Some(event) = self.pending_frontend_events.pop_front() {
            self.frontend_listener.broadcast(event).await;
        }
    }

    fn handle_emulation_event(&mut self, event: EmulationEvent) {
        if matches!(
            event,
            EmulationEvent::Entered { .. }
                | EmulationEvent::Connected { .. }
                | EmulationEvent::PeerHello { .. }
        ) {
            self.last_peer_seen = Instant::now();
        }
        match event {
            EmulationEvent::ConnectionAttempt { fingerprint } => {
                self.notify_frontend(FrontendEvent::ConnectionAttempt { fingerprint });
            }
            EmulationEvent::Entered {
                addr,
                pos,
                fingerprint,
            } => {
                if self.game_mode || !self.input_sharing {
                    if !self.input_sharing {
                        log::info!("input sharing is off: ignoring Enter from {addr}");
                    } else {
                        log::info!("game mode: ignoring Enter from {addr}");
                    }
                    self.emulation.send_leave_event(addr);
                    return;
                }
                // A new Enter takes control back from this peer: drop any
                // pending automatic return to that peer.
                self.resume_after_return = None;
                // check if already registered
                if !self.incoming.contains_addr(addr) {
                    self.add_incoming(addr, pos, fingerprint.clone());
                    self.notify_frontend(FrontendEvent::DeviceEntered {
                        fingerprint,
                        addr,
                        pos,
                    });
                } else {
                    self.update_incoming(addr, pos, fingerprint);
                    if let Some(incoming) = self.incoming.find_mut_by_addr(addr) {
                        incoming.last_entered = Instant::now();
                    }
                }
            }
            EmulationEvent::Disconnected { addr } => {
                if let Some(addr) = self.remove_incoming(addr) {
                    self.notify_frontend(FrontendEvent::IncomingDisconnected(addr));
                }
                // The peer released control after our return barrier. Finish
                // the return in the same push: capture the client at that edge
                // again so the cursor goes straight back to the left PC.
                if let Some((ip, handle)) = self.resume_after_return.take() {
                    if ip == addr.ip() && self.peer_connected(handle) {
                        self.begin_switch_to(handle);
                    }
                }
            }
            EmulationEvent::PortChanged(port) => match port {
                Ok(port) => {
                    self.port = port;
                    self.notify_frontend(FrontendEvent::PortChanged(port, None));
                }
                Err(e) => self
                    .notify_frontend(FrontendEvent::PortChanged(self.port, Some(format!("{e}")))),
            },
            EmulationEvent::EmulationDisabled => {
                self.emulation_status = Status::Disabled;
                self.notify_frontend(FrontendEvent::EmulationStatus(self.emulation_status));
            }
            EmulationEvent::EmulationEnabled => {
                self.emulation_status = Status::Enabled;
                self.notify_frontend(FrontendEvent::EmulationStatus(self.emulation_status));
            }
            EmulationEvent::ReleaseNotify => self.capture.release(),
            EmulationEvent::Connected { addr, fingerprint } => {
                self.notify_frontend(FrontendEvent::DeviceConnected { addr, fingerprint });
            }
            EmulationEvent::PeerHello { addr, commit } => {
                if let Some(handle) = self.client_manager.get_client(addr) {
                    self.client_manager.set_peer_commit(handle, Some(commit));
                    self.broadcast_client(handle);
                }
            }
        }
    }

    fn handle_capture_event(&mut self, event: ICaptureEvent) {
        match event {
            ICaptureEvent::CaptureBegin(handle) => {
                // we entered the capture zone for an incoming connection
                // => notify it that its capture should be released
                if let Some(incoming) = self.incoming.get(&handle) {
                    // The return barrier is a 1px layer-shell surface on the
                    // edge the peer entered from. The pointer is often still
                    // sitting on that surface when a new Enter arrives, so
                    // releasing the previous grab re-emits wl_pointer.enter
                    // and would immediately bounce the peer back.
                    const RETURN_BARRIER_GRACE: Duration = Duration::from_millis(150);
                    let addr = incoming.addr;
                    let pos = incoming.pos;
                    let elapsed = incoming.last_entered.elapsed();
                    if elapsed < RETURN_BARRIER_GRACE {
                        log::info!(
                            "ignoring return barrier for {} (entered {:.0}ms ago)",
                            addr,
                            elapsed.as_secs_f64() * 1000.0
                        );
                    } else {
                        self.emulation.send_leave_event(addr);
                        // Remove the return barrier at once. Wait for the peer's
                        // Leave and a second push, and the cursor can stick at
                        // the edge because the stale barrier keeps dropping the
                        // outgoing capture.
                        if let Some(removed) = self.remove_incoming(addr) {
                            self.notify_frontend(FrontendEvent::IncomingDisconnected(removed));
                        }
                        if let Some(handle) = self.client_manager.client_at(pos) {
                            self.resume_after_return = Some((addr.ip(), handle));
                        }
                    }
                }
            }
            ICaptureEvent::CaptureDisabled => {
                self.capture_status = Status::Disabled;
                self.notify_frontend(FrontendEvent::CaptureStatus(self.capture_status));
            }
            ICaptureEvent::CaptureEnabled => {
                self.capture_status = Status::Enabled;
                self.notify_frontend(FrontendEvent::CaptureStatus(self.capture_status));
            }
            ICaptureEvent::ClientEntered(handle) => {
                log::info!("entering client {handle} ...");
                self.active_capture_client = Some(handle);
                if self.pending_switch == Some(handle) {
                    self.pending_switch = None;
                    let name = self.client_label(handle);
                    let message = format!("Now on {name}");
                    log::info!("quick switch: {message}");
                    crate::extras::notify("Lan Mouse", &message);
                }
                if let Some(ips) = self.client_manager.get_ips(handle) {
                    for ip in ips {
                        self.emulation.note_outgoing_enter(ip);
                    }
                }
                write_capture_state(true);
                self.spawn_hook_command(handle, HookKind::Enter);
            }
            ICaptureEvent::ClientLeft(handle) => {
                log::info!("leaving client {handle} ...");
                if self.active_capture_client == Some(handle) {
                    self.active_capture_client = None;
                }
                if let Some(ips) = self.client_manager.get_ips(handle) {
                    for ip in ips {
                        self.emulation.note_outgoing_leave(ip);
                    }
                }
                if self.switching_back {
                    self.switching_back = false;
                    let local = crate::handoff::local_name();
                    let message = format!("Back on {local}");
                    log::info!("quick switch: {message}");
                    crate::extras::notify("Lan Mouse", &message);
                }
                write_capture_state(false);
                self.spawn_hook_command(handle, HookKind::Leave);
            }
            ICaptureEvent::SwitchRequested(key) => self.switch_request(Some(key), None),
            ICaptureEvent::LockRequested => {
                let on = !self.game_mode;
                self.set_game_mode(on);
            }
        }
    }

    fn handle_resolver_event(&mut self, event: DnsEvent) {
        if let Some(handle) = event.apply(&self.client_manager) {
            self.broadcast_client(handle);
        }
    }

    fn resolve(&self, handle: ClientHandle) {
        if let (Some(hostname), Some(settings)) = (
            self.client_manager.get_hostname(handle),
            self.client_manager.connection_changes(handle),
        ) {
            self.resolver.resolve(handle, hostname, settings);
        }
    }

    fn set_game_mode(&mut self, on: bool) {
        if self.game_mode == on {
            self.notify_frontend(FrontendEvent::GameMode(on));
            return;
        }
        self.game_mode = on;
        if on {
            self.pending_switch = None;
            self.switching_back = false;
            self.resume_after_return = None;
        }
        self.capture.set_game_mode(on);
        self.emulation.set_game_mode(on);
        write_capture_state(false);
        if on {
            log::info!("game mode on: mouse stays on this PC");
        } else {
            log::info!("game mode off: edge switching is back");
        }
        self.notify_frontend(FrontendEvent::GameMode(on));
    }

    fn sync_frontend(&mut self) {
        self.enumerate();
        self.notify_frontend(FrontendEvent::GameMode(self.game_mode));
        self.notify_frontend(FrontendEvent::EmulationStatus(self.emulation_status));
        self.notify_frontend(FrontendEvent::CaptureStatus(self.capture_status));
        self.notify_frontend(FrontendEvent::PortChanged(self.port, None));
        self.notify_frontend(FrontendEvent::PublicKeyFingerprint(
            self.public_key_fingerprint.clone(),
        ));
        let keys = self.authorized_keys.read().expect("lock").clone();
        self.notify_frontend(FrontendEvent::AuthorizedUpdated(keys));
    }

    const ENTER_HANDLE_BEGIN: u64 = u64::MAX / 2 + 1;

    fn add_incoming(&mut self, addr: SocketAddr, pos: Position, fingerprint: String) {
        let handle = Self::ENTER_HANDLE_BEGIN + self.next_trigger_handle;
        self.next_trigger_handle += 1;
        let stale = self.incoming.insert(
            handle,
            Incoming {
                fingerprint,
                addr,
                pos,
                last_entered: Instant::now(),
            },
        );
        for old in stale {
            self.capture.destroy(old);
        }
        self.capture.create(handle, pos, CaptureType::EnterOnly);
    }

    fn update_incoming(&mut self, addr: SocketAddr, pos: Position, fingerprint: String) {
        let incoming = self
            .incoming
            .find_mut_by_addr(addr)
            .expect("no such client");
        let mut changed = false;
        if incoming.fingerprint != fingerprint {
            incoming.fingerprint = fingerprint.clone();
            changed = true;
        }
        if incoming.pos != pos {
            incoming.pos = pos;
            changed = true;
        }
        if changed {
            self.remove_incoming(addr);
            self.add_incoming(addr, pos, fingerprint.clone());
            self.notify_frontend(FrontendEvent::IncomingDisconnected(addr));
            self.notify_frontend(FrontendEvent::DeviceEntered {
                fingerprint,
                addr,
                pos,
            });
        }
    }

    fn remove_incoming(&mut self, addr: SocketAddr) -> Option<SocketAddr> {
        let removed = self.incoming.remove_addr(addr);
        let first = removed.first().map(|(_, addr)| *addr);
        for (handle, _) in removed {
            self.capture.destroy(handle);
        }
        first
    }

    fn peer_connected(&self, handle: ClientHandle) -> bool {
        let Some((_, state)) = self.client_manager.get_state(handle) else {
            return false;
        };
        state.active
            && (state.alive || state.active_addr.is_some() || self.connection.is_connected(handle))
    }

    fn notify_frontend(&mut self, event: FrontendEvent) {
        self.pending_frontend_events.push_back(event);
        self.frontend_event_pending.notify_one();
    }

    fn add_authorized_key(&mut self, desc: String, fp: String) {
        self.authorized_keys.write().expect("lock").insert(fp, desc);
        let keys = self.authorized_keys.read().expect("lock").clone();
        self.notify_frontend(FrontendEvent::AuthorizedUpdated(keys));
    }

    fn remove_authorized_key(&mut self, fp: String) {
        self.authorized_keys.write().expect("lock").remove(&fp);
        let keys = self.authorized_keys.read().expect("lock").clone();
        self.notify_frontend(FrontendEvent::AuthorizedUpdated(keys));
    }

    fn enumerate(&mut self) {
        let clients = self.client_manager.get_client_states();
        self.notify_frontend(FrontendEvent::Enumerate(clients));
    }

    fn add_client(&mut self) {
        if self.client_manager.registered_clients().len() >= MAX_PEERS {
            self.notify_frontend(FrontendEvent::Error(
                "Lan Mouse works with up to 3 PCs.".into(),
            ));
            return;
        }
        let handle = self.client_manager.add_client();
        log::info!("added client {handle}");
        let (c, s) = self.client_manager.get_state(handle).unwrap();
        self.notify_frontend(FrontendEvent::Created(handle, c, s));
    }

    fn set_client_active(&mut self, handle: ClientHandle, active: bool) {
        if active {
            self.activate_client(handle);
        } else {
            self.deactivate_client(handle);
        }
    }

    fn deactivate_client(&mut self, handle: ClientHandle) {
        log::debug!("deactivating client {handle}");
        if self.client_manager.deactivate_client(handle) {
            self.capture.destroy(handle);
            self.broadcast_client(handle);
            log::info!("deactivated client {handle}");
        }
    }

    fn activate_client(&mut self, handle: ClientHandle) {
        log::debug!("activating client {handle}");

        /* deactivate potential other client at this position */
        let Some(pos) = self.client_manager.get_pos(handle) else {
            return;
        };

        if let Some(other) = self.client_manager.client_at(pos) {
            if other != handle {
                self.deactivate_client(other);
            }
        }

        /* activate the client */
        if self.client_manager.activate_client(handle) {
            /* notify capture and frontends */
            self.capture.create(handle, pos, CaptureType::Default);
            self.broadcast_client(handle);
            log::info!("activated client {handle} ({pos})");
        }
        self.connection.connect(handle);
    }

    fn change_port(&mut self, port: u16) {
        if self.port != port {
            self.emulation.request_port_change(port);
        } else {
            self.notify_frontend(FrontendEvent::PortChanged(self.port, None));
        }
    }

    fn remove_client(&mut self, handle: ClientHandle) {
        if self
            .client_manager
            .remove_client(handle)
            .map(|(_, s)| s.active)
            .unwrap_or(false)
        {
            self.capture.destroy(handle);
        }
        self.notify_frontend(FrontendEvent::Deleted(handle));
    }

    fn update_fix_ips(&mut self, handle: ClientHandle, fix_ips: Vec<IpAddr>) {
        self.client_manager.set_fix_ips(handle, fix_ips);
        self.broadcast_client(handle);
    }

    fn update_hostname(&mut self, handle: ClientHandle, hostname: Option<String>) {
        log::info!("hostname changed: {hostname:?}");
        if self.client_manager.set_hostname(handle, hostname.clone()) {
            self.resolve(handle);
        }
        self.broadcast_client(handle);
    }

    fn update_port(&mut self, handle: ClientHandle, port: u16) {
        self.client_manager.set_port(handle, port);
        self.broadcast_client(handle);
    }

    fn update_pos(&mut self, handle: ClientHandle, pos: Position) {
        // update state in event input emulator & input capture
        if self.client_manager.set_pos(handle, pos) {
            self.deactivate_client(handle);
            self.activate_client(handle);
        }
        self.broadcast_client(handle);
    }

    fn update_enter_hook(&mut self, handle: ClientHandle, enter_hook: Option<String>) {
        self.client_manager.set_enter_hook(handle, enter_hook);
        self.broadcast_client(handle);
    }

    fn update_leave_hook(&mut self, handle: ClientHandle, leave_hook: Option<String>) {
        self.client_manager.set_leave_hook(handle, leave_hook);
        self.broadcast_client(handle);
    }

    fn broadcast_client(&mut self, handle: ClientHandle) {
        let event = self
            .client_manager
            .get_state(handle)
            .map(|(c, s)| FrontendEvent::State(handle, c, s))
            .unwrap_or(FrontendEvent::NoSuchClient(handle));
        self.notify_frontend(event);
    }

    fn spawn_hook_command(&self, handle: ClientHandle, kind: HookKind) {
        let cmd = match kind {
            HookKind::Enter => self.client_manager.get_enter_cmd(handle),
            HookKind::Leave => self.client_manager.get_leave_cmd(handle),
        };
        let Some(cmd) = cmd else { return };
        tokio::task::spawn_local(async move {
            log::info!("spawning {kind} hook for client {handle}");
            let mut child = match Command::new("sh").arg("-c").arg(cmd.as_str()).spawn() {
                Ok(c) => c,
                Err(e) => {
                    log::warn!("could not execute {kind} hook for client {handle}: {e}");
                    return;
                }
            };
            match child.wait().await {
                Ok(s) => {
                    if s.success() {
                        log::info!("{kind} hook for client {handle} ({cmd}) exited successfully");
                    } else {
                        log::warn!("{kind} hook for client {handle} ({cmd}) exited with {s}");
                    }
                }
                Err(e) => log::warn!("{kind} hook for client {handle} ({cmd}): {e}"),
            }
        });
    }
}

/// Tell the handoff watcher whether this PC has captured the pointer for a
/// remote client. The edge drop tab stays hidden while that is true.
fn write_capture_state(captured: bool) {
    let path = crate::runtime_state_path("lan-mouse-captured");
    if let Err(e) = fs::write(&path, if captured { "1" } else { "0" }) {
        log::warn!("could not write capture state: {e}");
    }
}

#[derive(Clone, Copy, Debug)]
enum HookKind {
    Enter,
    Leave,
}

impl std::fmt::Display for HookKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HookKind::Enter => f.write_str("enter"),
            HookKind::Leave => f.write_str("leave"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn barrier(addr: &str, pos: Position) -> Incoming {
        Incoming {
            fingerprint: "fp".into(),
            addr: addr.parse().unwrap(),
            pos,
            last_entered: Instant::now(),
        }
    }

    /// The peer reconnects from a new UDP port. Its old return barrier stays
    /// on the left edge if barriers are keyed by ip:port. The edge handler
    /// then drops the outgoing capture on every push and the cursor sticks on
    /// the left PC. The new barrier must replace the old one on Enter, and a
    /// Leave from the new port must clear the peer's barrier.
    #[test]
    fn reconnected_peer_does_not_leave_a_stale_return_barrier_on_the_left_edge() {
        let mut barriers = IncomingBarriers::default();
        let old = "10.0.0.184:59619";
        let new = "10.0.0.184:65177";
        assert!(barriers.insert(1, barrier(old, Position::Left)).is_empty());
        // Reconnect with a new port and Enter again: the old barrier is stale.
        let stale = barriers.insert(2, barrier(new, Position::Left));
        assert_eq!(stale, vec![1]);
        // Leave from the new port clears the peer's barrier. The edge is free.
        barriers.remove_addr("10.0.0.184:65177".parse().unwrap());
        assert!(!barriers.has_barrier_at(Position::Left));
        assert!(!barriers.contains_addr(old.parse().unwrap()));
        assert!(!barriers.contains_addr(new.parse().unwrap()));
    }

    /// A Leave that arrives with a new source port must still clear the old
    /// barrier; otherwise has_incoming_barrier stays true and the outgoing
    /// capture to the left PC is dropped (cursor stick).
    #[test]
    fn leave_from_a_new_port_clears_the_peer_barrier() {
        let mut barriers = IncomingBarriers::default();
        let old = "10.0.0.184:59619";
        let new = "10.0.0.184:65177";
        barriers.insert(1, barrier(old, Position::Left));
        let removed = barriers.remove_addr(new.parse().unwrap());
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].0, 1);
        assert!(barriers.is_empty());
        assert!(!barriers.has_barrier_at(Position::Left));
    }
}
