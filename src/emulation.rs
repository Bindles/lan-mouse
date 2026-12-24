use crate::config::local_commit;
use crate::listen::{LanMouseListener, ListenEvent, ListenerCreationError};
use futures::StreamExt;
use input_emulation::{EmulationHandle, InputEmulation, InputEmulationError};
use input_event::{Event, PointerEvent};
use lan_mouse_proto::{Position, ProtoEvent};
use local_channel::mpsc::{Receiver, Sender, channel};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    net::{IpAddr, SocketAddr},
    rc::Rc,
    time::{Duration, Instant},
};
use tokio::{
    select,
    task::{JoinHandle, spawn_local},
};

/// Silence from a peer before its input control is dropped. Long enough to
/// survive a short Wi-Fi or peer stall; short enough to release held keys.
const PEER_STALE_TIMEOUT: Duration = Duration::from_secs(3);

/// emulation handling events received from a listener
pub(crate) struct Emulation {
    task: JoinHandle<()>,
    request_tx: Sender<EmulationRequest>,
    event_rx: Receiver<EmulationEvent>,
}

pub(crate) enum EmulationEvent {
    Connected {
        addr: SocketAddr,
        fingerprint: String,
    },
    ConnectionAttempt {
        fingerprint: String,
    },
    /// new connection
    Entered {
        /// address of the connection
        addr: SocketAddr,
        /// position of the connection
        pos: lan_mouse_ipc::Position,
        /// certificate fingerprint of the connection
        fingerprint: String,
    },
    /// connection closed
    Disconnected {
        addr: SocketAddr,
    },
    /// the port of the listener has changed
    PortChanged(Result<u16, ListenerCreationError>),
    /// emulation was disabled
    EmulationDisabled,
    /// emulation was enabled
    EmulationEnabled,
    /// capture should be released
    ReleaseNotify,
    /// peer sent us a Hello with its build commit hash. Used to
    /// populate `client_manager.peer_commit` from the listen side
    /// too — without this, peer-version visibility silently fails
    /// whenever the outgoing connection in the *other* direction is
    /// broken (one-way setups, asymmetric NAT, peer's TCP listener
    /// down). The connect-side path stays as the primary source;
    /// this is the defensive fallback.
    PeerHello {
        addr: SocketAddr,
        commit: [u8; 8],
    },
}

enum EmulationRequest {
    Reenable,
    Release(SocketAddr),
    OutgoingEnter(IpAddr),
    OutgoingLeave(IpAddr),
    ChangePort(u16),
    SetGameMode(bool),
    Terminate,
}

impl Emulation {
    pub(crate) fn new(
        backend: Option<input_emulation::Backend>,
        listener: LanMouseListener,
    ) -> Self {
        let emulation_proxy = EmulationProxy::new(backend);
        let (request_tx, request_rx) = channel();
        let (event_tx, event_rx) = channel();
        let emulation_task = ListenTask {
            listener,
            emulation_proxy,
            request_rx,
            event_tx,
            enter_gate: Default::default(),
            outgoing_entered: Default::default(),
            game_mode: false,
        };
        let task = spawn_local(emulation_task.run());
        Self {
            task,
            request_tx,
            event_rx,
        }
    }

    pub(crate) fn send_leave_event(&self, addr: SocketAddr) {
        self.request_tx
            .send(EmulationRequest::Release(addr))
            .expect("channel closed");
    }

    pub(crate) fn reenable(&self) {
        self.request_tx
            .send(EmulationRequest::Reenable)
            .expect("channel closed");
    }

    /// Record that this PC is controlling `ip`, so an Enter from that peer
    /// while it is still controlled is ignored as a bounce.
    pub(crate) fn note_outgoing_enter(&self, ip: IpAddr) {
        self.request_tx
            .send(EmulationRequest::OutgoingEnter(ip))
            .expect("channel closed");
    }

    /// This PC released control of `ip`. A real Enter from `ip` is accepted
    /// again at once, so a fast return to the edge is not swallowed.
    pub(crate) fn note_outgoing_leave(&self, ip: IpAddr) {
        self.request_tx
            .send(EmulationRequest::OutgoingLeave(ip))
            .expect("channel closed");
    }

    pub(crate) fn request_port_change(&self, port: u16) {
        self.request_tx
            .send(EmulationRequest::ChangePort(port))
            .expect("channel closed")
    }

    pub(crate) fn set_game_mode(&self, on: bool) {
        self.request_tx
            .send(EmulationRequest::SetGameMode(on))
            .expect("channel closed");
    }

    pub(crate) async fn event(&mut self) -> EmulationEvent {
        self.event_rx.recv().await.expect("channel closed")
    }

    /// wait for termination
    pub(crate) async fn terminate(&mut self) {
        log::debug!("terminating emulation");
        self.request_tx
            .send(EmulationRequest::Terminate)
            .expect("channel closed");
        if let Err(e) = (&mut self.task).await {
            log::warn!("{e}");
        }
    }
}

struct ListenTask {
    listener: LanMouseListener,
    emulation_proxy: EmulationProxy,
    request_rx: Receiver<EmulationRequest>,
    event_tx: Sender<EmulationEvent>,
    /// Peers whose `Enter` already made this PC release its capture. A source
    /// repeats `Enter` on every input event until its `Ack` arrives; each
    /// repeat must not nudge the pointer or release capture again.
    enter_gate: EnterGate,
    /// Peers this PC currently controls (outgoing capture), keyed by IP.
    /// Enters from these peers are bounces, not handovers, until this PC
    /// releases capture. A time window would swallow a real fast return.
    outgoing_entered: HashSet<IpAddr>,
    /// game mode refuses control from other PCs
    game_mode: bool,
}

#[derive(Default)]
struct EnterGate {
    active: HashMap<SocketAddr, lan_mouse_ipc::Position>,
}

impl EnterGate {
    /// Returns true for the first Enter from a peer, false for repeats while
    /// that peer is still on this PC at the same edge.
    fn enter(&mut self, addr: SocketAddr, pos: lan_mouse_ipc::Position) -> bool {
        match self.active.get(&addr) {
            Some(&current) if current == pos => false,
            _ => {
                self.active.insert(addr, pos);
                true
            }
        }
    }

    fn leave(&mut self, addr: SocketAddr) {
        self.active.remove(&addr);
    }

    /// True while `addr` has control of this PC (its Enter was accepted and
    /// no Leave, close or stale timeout has ended it).
    fn is_active(&self, addr: SocketAddr) -> bool {
        self.active.contains_key(&addr)
    }
}

/// Input is only accepted from a peer that currently has control. A late
/// in-flight Input datagram after Leave would otherwise recreate an emulation
/// handle and press keys or buttons nobody releases.
fn accept_input(game_mode: bool, gate: &EnterGate, addr: SocketAddr) -> bool {
    !game_mode && gate.is_active(addr)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EnterDecision {
    Enter,
    Duplicate,
    Locked,
    Bounced,
}

fn decide_enter(
    game_mode: bool,
    gate: &mut EnterGate,
    outgoing_entered: &HashSet<IpAddr>,
    addr: SocketAddr,
    pos: lan_mouse_ipc::Position,
) -> EnterDecision {
    if game_mode {
        gate.leave(addr);
        EnterDecision::Locked
    } else if outgoing_entered.contains(&addr.ip()) {
        gate.leave(addr);
        EnterDecision::Bounced
    } else if gate.enter(addr, pos) {
        EnterDecision::Enter
    } else {
        EnterDecision::Duplicate
    }
}

impl ListenTask {
    async fn run(mut self) {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        let mut last_response = HashMap::new();
        let mut rejected_connections = HashMap::new();
        let mut release_warn_last: Option<std::time::Instant> = None;
        let mut release_warn_skipped = 0u32;
        loop {
            select! {
                e = self.listener.next() => {match e {
                    Some(ListenEvent::Msg { event, addr }) => {
                        log::trace!("{event} <-<-<-<-<- {addr}");
                        last_response.insert(addr, Instant::now());
                        match event {
                            ProtoEvent::Enter(pos) => {
                                if let Some(fingerprint) = self.listener.get_certificate_fingerprint(addr).await {
                                    // The source repeats Enter on every input until
                                    // it gets Ack. Only the first one may release
                                    // capture and nudge the pointer; repeats only
                                    // get another Ack. In game mode the peer gets
                                    // an immediate Leave so control stays on its PC.
                                    let ipc_pos = to_ipc_pos(pos);
                                    match decide_enter(
                                        self.game_mode,
                                        &mut self.enter_gate,
                                        &self.outgoing_entered,
                                        addr,
                                        ipc_pos,
                                    ) {
                                        EnterDecision::Locked => {
                                            log::info!("game mode: refusing control from {addr}");
                                            self.emulation_proxy.remove(addr);
                                            self.listener.reply(addr, ProtoEvent::Leave(0)).await;
                                        }
                                        EnterDecision::Bounced => {
                                            log::info!(
                                                "ignoring bounced Enter from {addr}: this PC still controls {}",
                                                addr.ip()
                                            );
                                            self.emulation_proxy.remove(addr);
                                            self.listener.reply(addr, ProtoEvent::Leave(0)).await;
                                        }
                                        EnterDecision::Enter => {
                                            log::info!("releasing capture: {addr} entered this device");
                                            // Record Entered *before* ReleaseNotify so the
                                            // return-barrier grace period starts before
                                            // ungrab can re-emit wl_pointer.enter.
                                            self.event_tx.send(EmulationEvent::Entered{addr, pos: ipc_pos, fingerprint}).expect("channel closed");
                                            self.event_tx.send(EmulationEvent::ReleaseNotify).expect("channel closed");
                                            self.listener.reply(addr, ProtoEvent::Ack(0)).await;
                                            // Nudge the pointer inward off the 1px return
                                            // barrier so a later jitter does not bounce
                                            // the peer after the grace period. Keep it
                                            // small so entering does not jump the cursor.
                                            let (dx, dy) = match pos {
                                                Position::Bottom => (0.0, -16.0),
                                                Position::Top => (0.0, 16.0),
                                                Position::Left => (16.0, 0.0),
                                                Position::Right => (-16.0, 0.0),
                                            };
                                            self.emulation_proxy.consume(
                                                Event::Pointer(PointerEvent::Motion { time: 0, dx, dy }),
                                                addr,
                                            );
                                        }
                                        EnterDecision::Duplicate => {
                                            log::debug!("duplicate Enter from {addr}; re-acking");
                                            self.listener.reply(addr, ProtoEvent::Ack(0)).await;
                                        }
                                    }
                                }
                            }
                            ProtoEvent::Leave(_) => {
                                self.enter_gate.leave(addr);
                                self.emulation_proxy.remove(addr);
                                self.listener.reply(addr, ProtoEvent::Ack(0)).await;
                                // The source ended its control. Remove its return
                                // barrier now, so this PC can go back across that
                                // edge without the old barrier sending Leave.
                                self.event_tx.send(EmulationEvent::Disconnected { addr }).expect("channel closed");
                            }
                            // handled below through ListenEvent::Closed
                            ProtoEvent::Input(event) => {
                                if accept_input(self.game_mode, &self.enter_gate, addr) {
                                    self.emulation_proxy.consume(event, addr)
                                } else {
                                    log::debug!("dropping input from {addr}: no active control on this PC");
                                }
                            }
                            ProtoEvent::Ping => self.listener.reply(addr, ProtoEvent::Pong(self.emulation_proxy.emulation_active.get())).await,
                            // Peer's version handshake reply (or proactive Hello
                            // from an older main build). We already sent our own
                            // Hello on Accept, so record the peer's commit without
                            // echoing again.
                            ProtoEvent::Hello { commit } => {
                                self.event_tx.send(EmulationEvent::PeerHello { addr, commit }).expect("channel closed");
                            }
                            _ => {}
                        }
                    }
                    Some(ListenEvent::Accept { addr, fingerprint }) => {
                        // Initiate the version handshake from the listen side: v0.11.0
                        // connect-side receive_loop silently skips unknown EventType::Hello,
                        // whereas v0.11.0 listeners would drop the connection (#559).
                        self.listener.reply(addr, ProtoEvent::Hello { commit: local_commit() }).await;
                        self.event_tx.send(EmulationEvent::Connected { addr, fingerprint }).expect("channel closed");
                    }
                    Some(ListenEvent::Closed { addr }) => {
                        // The peer connection is gone (peer restart, crash or
                        // network drop). Release held keys and buttons now
                        // instead of waiting for the stale timeout.
                        last_response.remove(&addr);
                        self.enter_gate.leave(addr);
                        self.emulation_proxy.remove(addr);
                        self.event_tx.send(EmulationEvent::Disconnected { addr }).expect("channel closed");
                    }
                    Some(ListenEvent::Rejected { fingerprint }) => {
                        if rejected_connections.insert(fingerprint.clone(), Instant::now())
                            .is_none_or(|i| i.elapsed() >= Duration::from_secs(2)) {
                                self.event_tx.send(EmulationEvent::ConnectionAttempt { fingerprint }).expect("channel closed");
                            }
                    }
                    None => break
                }}
                event = self.emulation_proxy.event() => {
                    self.event_tx.send(event).expect("channel closed");
                }
                request = self.request_rx.recv() => match request.expect("channel closed") {
                    // reenable emulation
                    EmulationRequest::Reenable => self.emulation_proxy.reenable(),
                    // Ask the other end to release capture and drop its control here.
                    EmulationRequest::Release(addr) => {
                        self.enter_gate.leave(addr);
                        self.emulation_proxy.remove(addr);
                        self.listener.reply(addr, ProtoEvent::Leave(0)).await;
                    }
                    EmulationRequest::OutgoingEnter(ip) => {
                        self.outgoing_entered.insert(ip);
                    }
                    EmulationRequest::OutgoingLeave(ip) => {
                        self.outgoing_entered.remove(&ip);
                    }
                    EmulationRequest::ChangePort(port) => {
                        self.listener.request_port_change(port);
                        let result = self.listener.port_changed().await;
                        self.event_tx.send(EmulationEvent::PortChanged(result)).expect("channel closed");
                    }
                    EmulationRequest::SetGameMode(on) => {
                        self.game_mode = on;
                        if on {
                            let active: Vec<SocketAddr> = self.enter_gate.active.keys().copied().collect();
                            for addr in active {
                                log::info!("game mode: releasing incoming control from {addr}");
                                self.enter_gate.leave(addr);
                                self.emulation_proxy.remove(addr);
                                self.listener.reply(addr, ProtoEvent::Leave(0)).await;
                                self.event_tx.send(EmulationEvent::Disconnected { addr }).expect("channel closed");
                            }
                        }
                    }
                    EmulationRequest::Terminate => break,
                },
                _ = interval.tick() => {
                    let stale: Vec<SocketAddr> = last_response
                        .iter()
                        .filter(|(_, instant)| instant.elapsed() > PEER_STALE_TIMEOUT)
                        .map(|(&addr, _)| addr)
                        .collect();
                    for addr in stale {
                        last_response.remove(&addr);
                        let now = std::time::Instant::now();
                        if release_warn_last
                            .is_none_or(|last| now.duration_since(last) >= Duration::from_secs(30))
                        {
                            if release_warn_skipped > 0 {
                                log::warn!(
                                    "releasing keys: {addr} not responding! ({} similar messages skipped)",
                                    release_warn_skipped
                                );
                                release_warn_skipped = 0;
                            } else {
                                log::warn!("releasing keys: {addr} not responding!");
                            }
                            release_warn_last = Some(now);
                        } else {
                            release_warn_skipped += 1;
                        }
                        self.enter_gate.leave(addr);
                        self.emulation_proxy.remove(addr);
                        // Tell the source to release its capture and held keys
                        // instead of waiting for its own heartbeat timeout.
                        self.listener.reply(addr, ProtoEvent::Leave(0)).await;
                        // Drop the dead connection so its read loop exits
                        // instead of keeping the address around forever.
                        self.listener.close_connection(addr).await;
                        self.event_tx.send(EmulationEvent::Disconnected { addr }).expect("channel closed");
                    }
                }
            }
        }
        self.listener.terminate().await;
        self.emulation_proxy.terminate().await;
    }
}

/// proxy handling the actual input emulation,
/// discarding events when it is disabled
pub(crate) struct EmulationProxy {
    emulation_active: Rc<Cell<bool>>,
    exit_requested: Rc<Cell<bool>>,
    request_tx: Sender<ProxyRequest>,
    event_rx: Receiver<EmulationEvent>,
    task: JoinHandle<()>,
}

enum ProxyRequest {
    Input(Event, SocketAddr),
    Remove(SocketAddr),
    Terminate,
    Reenable,
}

impl EmulationProxy {
    fn new(backend: Option<input_emulation::Backend>) -> Self {
        let (request_tx, request_rx) = channel();
        let (event_tx, event_rx) = channel();
        let emulation_active = Rc::new(Cell::new(false));
        let exit_requested = Rc::new(Cell::new(false));
        let emulation_task = EmulationTask {
            backend,
            exit_requested: exit_requested.clone(),
            request_rx,
            event_tx,
            handles: Default::default(),
            next_id: 0,
        };
        let task = spawn_local(emulation_task.run());
        Self {
            emulation_active,
            exit_requested,
            request_tx,
            task,
            event_rx,
        }
    }

    async fn event(&mut self) -> EmulationEvent {
        let event = self.event_rx.recv().await.expect("channel closed");
        if let EmulationEvent::EmulationEnabled = event {
            self.emulation_active.replace(true);
        }
        if let EmulationEvent::EmulationDisabled = event {
            self.emulation_active.replace(false);
        }
        event
    }

    fn consume(&self, event: Event, addr: SocketAddr) {
        // ignore events if emulation is currently disabled
        if self.emulation_active.get() {
            self.request_tx
                .send(ProxyRequest::Input(event, addr))
                .expect("channel closed");
        }
    }

    fn remove(&self, addr: SocketAddr) {
        self.request_tx
            .send(ProxyRequest::Remove(addr))
            .expect("channel closed");
    }

    fn reenable(&self) {
        self.request_tx
            .send(ProxyRequest::Reenable)
            .expect("channel closed");
    }

    async fn terminate(&mut self) {
        self.exit_requested.replace(true);
        self.request_tx
            .send(ProxyRequest::Terminate)
            .expect("channel closed");
        let _ = (&mut self.task).await;
    }
}

struct EmulationTask {
    backend: Option<input_emulation::Backend>,
    exit_requested: Rc<Cell<bool>>,
    request_rx: Receiver<ProxyRequest>,
    event_tx: Sender<EmulationEvent>,
    handles: HashMap<SocketAddr, EmulationHandle>,
    next_id: EmulationHandle,
}

impl EmulationTask {
    async fn run(mut self) {
        loop {
            let mut auto_retry = false;
            if let Err(e) = self.do_emulation().await {
                log::warn!("input emulation exited: {e}");
                // A running emulation session that died comes back by itself.
                // A denied or unavailable backend waits for an explicit
                // EnableEmulation request so permission prompts do not loop.
                auto_retry = matches!(e, InputEmulationError::Emulate(_));
                if auto_retry {
                    log::info!("restarting input emulation in 1s");
                }
            }
            if self.exit_requested.get() {
                break;
            }
            // wait for a reenable request, or retry a dead session
            loop {
                tokio::select! {
                    req = self.request_rx.recv() => match req.expect("channel closed") {
                        ProxyRequest::Reenable => break,
                        ProxyRequest::Terminate => return,
                        ProxyRequest::Input(..) => { /* emulation inactive => ignore */ }
                        ProxyRequest::Remove(..) => { /* emulation inactive => ignore */ }
                    },
                    _ = tokio::time::sleep(Duration::from_secs(1)), if auto_retry => break,
                }
            }
        }
    }

    async fn do_emulation(&mut self) -> Result<(), InputEmulationError> {
        log::info!("creating input emulation ...");
        let mut emulation = tokio::select! {
            r = InputEmulation::new(self.backend) => r?,
            // allow termination event while requesting input emulation
            _ = wait_for_termination(&mut self.request_rx) => return Ok(()),
        };

        // used to send enabled and disabled events
        let _emulation_guard = DropGuard::new(
            self.event_tx.clone(),
            EmulationEvent::EmulationEnabled,
            EmulationEvent::EmulationDisabled,
        );

        // create active handles
        if let Err(e) = self.create_clients(&mut emulation).await {
            emulation.terminate().await;
            return Err(e);
        }

        let res = self.do_emulation_session(&mut emulation).await;
        // FIXME replace with async drop when stabilized
        emulation.terminate().await;
        res
    }

    async fn create_clients(
        &mut self,
        emulation: &mut InputEmulation,
    ) -> Result<(), InputEmulationError> {
        for handle in self.handles.values() {
            tokio::select! {
                _ = emulation.create(*handle) => {},
                _ = wait_for_termination(&mut self.request_rx) => return Ok(()),
            }
        }
        Ok(())
    }

    async fn do_emulation_session(
        &mut self,
        emulation: &mut InputEmulation,
    ) -> Result<(), InputEmulationError> {
        loop {
            tokio::select! {
                e = self.request_rx.recv() => match e.expect("channel closed") {
                    ProxyRequest::Input(event, addr) => {
                        let handle = match self.handles.get(&addr) {
                            Some(&handle) => handle,
                            None => {
                                let handle = self.next_id;
                                self.next_id += 1;
                                emulation.create(handle).await;
                                self.handles.insert(addr, handle);
                                handle
                            }
                        };
                        emulation.consume(event, handle).await?;
                    },
                    ProxyRequest::Remove(addr) => {
                        if let Some(handle) = self.handles.remove(&addr) {
                            emulation.destroy(handle).await;
                        }
                    }
                    ProxyRequest::Terminate => break Ok(()),
                    ProxyRequest::Reenable => continue,
                },
            }
        }
    }
}

fn to_ipc_pos(pos: Position) -> lan_mouse_ipc::Position {
    match pos {
        Position::Left => lan_mouse_ipc::Position::Left,
        Position::Right => lan_mouse_ipc::Position::Right,
        Position::Top => lan_mouse_ipc::Position::Top,
        Position::Bottom => lan_mouse_ipc::Position::Bottom,
    }
}

async fn wait_for_termination(rx: &mut Receiver<ProxyRequest>) {
    loop {
        match rx.recv().await.expect("channel closed") {
            ProxyRequest::Terminate => return,
            ProxyRequest::Input(_, _) => continue,
            ProxyRequest::Remove(_) => continue,
            ProxyRequest::Reenable => continue,
        }
    }
}

struct DropGuard<T> {
    tx: Sender<T>,
    on_drop: Option<T>,
}

impl<T> DropGuard<T> {
    fn new(tx: Sender<T>, on_new: T, on_drop: T) -> Self {
        tx.send(on_new).expect("channel closed");
        let on_drop = Some(on_drop);
        Self { tx, on_drop }
    }
}

impl<T> Drop for DropGuard<T> {
    fn drop(&mut self) {
        self.tx
            .send(self.on_drop.take().expect("item"))
            .expect("channel closed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_mode_refuses_enter_and_clears_gate() {
        use lan_mouse_ipc::Position as IpcPosition;
        let addr: SocketAddr = "10.0.0.184:62479".parse().unwrap();
        let mut gate = EnterGate::default();
        let outgoing = HashSet::new();
        assert_eq!(
            decide_enter(true, &mut gate, &outgoing, addr, IpcPosition::Left),
            EnterDecision::Locked
        );
        assert_eq!(
            decide_enter(false, &mut gate, &outgoing, addr, IpcPosition::Left),
            EnterDecision::Enter
        );
        assert!(gate.active.contains_key(&addr));
        assert_eq!(
            decide_enter(true, &mut gate, &outgoing, addr, IpcPosition::Left),
            EnterDecision::Locked
        );
        assert!(!gate.active.contains_key(&addr));
        assert_eq!(
            decide_enter(false, &mut gate, &outgoing, addr, IpcPosition::Left),
            EnterDecision::Enter
        );
        assert_eq!(
            decide_enter(false, &mut gate, &outgoing, addr, IpcPosition::Left),
            EnterDecision::Duplicate
        );
    }

    #[test]
    fn bounced_enter_is_ignored_while_this_pc_controls_the_peer() {
        use lan_mouse_ipc::Position as IpcPosition;
        let addr: SocketAddr = "10.0.0.184:62479".parse().unwrap();
        let other: SocketAddr = "10.0.0.168:50000".parse().unwrap();
        let mut gate = EnterGate::default();
        let mut outgoing = HashSet::new();
        outgoing.insert(addr.ip());
        assert_eq!(
            decide_enter(false, &mut gate, &outgoing, addr, IpcPosition::Left),
            EnterDecision::Bounced
        );
        assert!(!gate.active.contains_key(&addr));
        assert_eq!(
            decide_enter(false, &mut gate, &outgoing, other, IpcPosition::Left),
            EnterDecision::Enter
        );
    }

    #[test]
    fn fast_return_to_left_edge_after_switch_is_not_swallowed() {
        use lan_mouse_ipc::Position as IpcPosition;
        let asus: SocketAddr = "10.0.0.184:62479".parse().unwrap();
        let mut gate = EnterGate::default();
        let mut outgoing = HashSet::new();
        // Alienware switched to ASUS, so control is active at first.
        outgoing.insert(asus.ip());
        assert_eq!(
            decide_enter(false, &mut gate, &outgoing, asus, IpcPosition::Left),
            EnterDecision::Bounced
        );
        // ASUS return barrier sends Leave; Alienware releases at once.
        outgoing.remove(&asus.ip());
        gate.leave(asus);
        // Coming back left right after the switch must be accepted, with no
        // time window left over from the switch.
        assert_eq!(
            decide_enter(false, &mut gate, &outgoing, asus, IpcPosition::Left),
            EnterDecision::Enter
        );
    }

    #[test]
    fn input_from_a_peer_after_leave_is_dropped() {
        use lan_mouse_ipc::Position as IpcPosition;
        let addr: SocketAddr = "10.0.0.184:62479".parse().unwrap();
        let mut gate = EnterGate::default();
        // Input before any accepted Enter is dropped.
        assert!(!accept_input(false, &gate, addr));
        assert!(gate.enter(addr, IpcPosition::Left));
        assert!(accept_input(false, &gate, addr));
        // Game mode drops input even while the gate would be active.
        assert!(!accept_input(true, &gate, addr));
        // Leave ends control; a late Input datagram must not be replayed.
        gate.leave(addr);
        assert!(!accept_input(false, &gate, addr));
        // A new accepted Enter accepts input again.
        assert!(gate.enter(addr, IpcPosition::Left));
        assert!(accept_input(false, &gate, addr));
    }

    #[test]
    fn duplicate_enter_is_ignored_until_leave() {
        use lan_mouse_ipc::Position as IpcPosition;
        let addr: SocketAddr = "10.0.0.184:62479".parse().unwrap();
        let mut gate = EnterGate::default();
        assert!(gate.enter(addr, IpcPosition::Left));
        assert!(!gate.enter(addr, IpcPosition::Left));
        assert!(!gate.enter(addr, IpcPosition::Left));
        assert!(gate.enter(addr, IpcPosition::Right));
        gate.leave(addr);
        assert!(gate.enter(addr, IpcPosition::Left));
        let other: SocketAddr = "10.0.0.168:50000".parse().unwrap();
        assert!(gate.enter(other, IpcPosition::Left));
    }
}
