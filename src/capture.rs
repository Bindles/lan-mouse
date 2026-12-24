use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};

use futures::StreamExt;
use input_capture::{
    CaptureError, CaptureEvent, CaptureHandle, InputCapture, InputCaptureError, Position,
};
use input_event::{Event, KeyboardEvent, scancode};
use lan_mouse_proto::ProtoEvent;
use local_channel::mpsc::{Receiver, Sender, channel};
use tokio::task::{JoinHandle, spawn_local};
use tokio_util::sync::CancellationToken;

use crate::connect::LanMouseConnection;

pub(crate) struct Capture {
    cancellation_token: CancellationToken,
    request_tx: Sender<CaptureRequest>,
    task: JoinHandle<()>,
    event_rx: Receiver<ICaptureEvent>,
}

pub(crate) enum ICaptureEvent {
    /// a client was entered
    CaptureBegin(CaptureHandle),
    /// capture disabled
    CaptureDisabled,
    /// capture disabled
    CaptureEnabled,
    /// A (new) client was entered.
    /// In contrast to [`ICaptureEvent::CaptureBegin`] this
    /// event is only triggered when the capture was
    /// explicitly released in the meantime by
    /// either the remote client leaving its device region,
    /// a new device entering the screen or the release bind.
    ClientEntered(u64),
    /// The previously active client was left, i.e. capture
    /// was released for the given handle. Mirrors
    /// [`ICaptureEvent::ClientEntered`] for the leave side
    /// and fires on every release path (release-bind chord,
    /// remote `Leave`, explicit `Release` request, send
    /// failure, or destroy of the active capture).
    ClientLeft(u64),
    /// A local Super+Alt+F1/F2/F3 chord was pressed while capturing input.
    SwitchRequested(String),
    /// The local Super+Alt+F4 chord asked to lock or unlock the mouse.
    LockRequested,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptureType {
    /// a normal input capture
    Default,
    /// A capture only interested in [`CaptureEvent::Begin`] events.
    /// The capture is released immediately, if there is no
    /// Default capture at the same position.
    EnterOnly,
}

#[derive(Clone, Debug)]
enum CaptureRequest {
    /// capture must release the mouse
    Release,
    /// add a capture client
    Create(CaptureHandle, Position, CaptureType),
    /// destory a capture client
    Destroy(CaptureHandle),
    /// reenable input capture
    Reenable,
    /// set release bind
    SetReleaseBind(Vec<scancode::Linux>),
    /// remove all edge captures while on, restore them while off
    SetGameMode(bool),
    /// start controlling a client without crossing the screen edge
    Start(CaptureHandle),
}

impl Capture {
    pub(crate) fn new(
        backend: Option<input_capture::Backend>,
        conn: LanMouseConnection,
        release_bind: Vec<scancode::Linux>,
    ) -> Self {
        let (request_tx, request_rx) = channel();
        let (event_tx, event_rx) = channel();
        let cancellation_token = CancellationToken::new();
        let capture_task = CaptureTask {
            active_client: None,
            backend,
            cancellation_token: cancellation_token.clone(),
            captures: Default::default(),
            conn,
            event_tx,
            request_rx,
            release_bind: Rc::new(RefCell::new(release_bind)),
            game_mode: false,
            state: Default::default(),
            waiting_since: None,
            pending_input: Default::default(),
            last_switch_hotkey: None,
            switch_start: Default::default(),
        };
        let task = spawn_local(capture_task.run());
        Self {
            cancellation_token,
            request_tx,
            task,
            event_rx,
        }
    }

    pub(crate) fn reenable(&self) {
        self.request_tx
            .send(CaptureRequest::Reenable)
            .expect("channel closed");
    }

    pub(crate) async fn terminate(&mut self) {
        self.cancellation_token.cancel();
        log::debug!("terminating capture");
        if let Err(e) = (&mut self.task).await {
            log::warn!("{e}");
        }
    }

    pub(crate) fn create(
        &self,
        handle: CaptureHandle,
        pos: lan_mouse_ipc::Position,
        capture_type: CaptureType,
    ) {
        let pos = to_capture_pos(pos);
        self.request_tx
            .send(CaptureRequest::Create(handle, pos, capture_type))
            .expect("channel closed");
    }

    pub(crate) fn destroy(&self, handle: CaptureHandle) {
        self.request_tx
            .send(CaptureRequest::Destroy(handle))
            .expect("channel closed");
    }

    pub(crate) fn release(&self) {
        self.request_tx
            .send(CaptureRequest::Release)
            .expect("channel closed");
    }

    /// Start control of `handle` without an edge crossing. The backend starts
    /// capture directly when it can; Linux falls back to moving the pointer
    /// onto that client's edge barrier.
    pub(crate) fn start_client(&self, handle: CaptureHandle) {
        self.request_tx
            .send(CaptureRequest::Start(handle))
            .expect("channel closed");
    }

    pub(crate) async fn event(&mut self) -> ICaptureEvent {
        self.event_rx.recv().await.expect("channel closed")
    }

    pub(crate) fn set_release_bind(&mut self, bind: Vec<scancode::Linux>) {
        let _ = self.request_tx.send(CaptureRequest::SetReleaseBind(bind));
    }

    pub(crate) fn set_game_mode(&self, on: bool) {
        self.request_tx
            .send(CaptureRequest::SetGameMode(on))
            .expect("channel closed");
    }
}

/// debounce a statement `$st`, i.e. the statement is executed only if the
/// time since the previous execution is at least `$dur`.
/// `$prev` is used to keep track of this timestamp
macro_rules! debounce {
    ($prev:ident, $dur:expr, $st:stmt) => {
        let exec = match $prev.get() {
            None => true,
            Some(instant) if instant.elapsed() > $dur => true,
            _ => false,
        };
        if exec {
            $prev.replace(Some(Instant::now()));
            $st
        }
    };
}

struct CaptureTask {
    active_client: Option<CaptureHandle>,
    backend: Option<input_capture::Backend>,
    cancellation_token: CancellationToken,
    captures: Vec<(CaptureHandle, Position, CaptureType)>,
    conn: LanMouseConnection,
    event_tx: Sender<ICaptureEvent>,
    release_bind: Rc<RefCell<Vec<scancode::Linux>>>,
    /// game mode removes all edge barriers until it is turned off
    game_mode: bool,
    request_rx: Receiver<CaptureRequest>,
    state: State,
    /// when we started waiting for the peer to acknowledge `Enter`
    waiting_since: Option<Instant>,
    /// input captured while waiting for the peer to acknowledge `Enter`,
    /// sent as soon as the `Ack` arrives
    pending_input: VecDeque<Event>,
    /// debounce for the Super+Alt+F1/F2/F3 switch chord while input is captured
    last_switch_hotkey: Option<Instant>,
    /// quick-switch start waiting for its capture `Begin`, and a start that
    /// was cancelled before that `Begin` arrived
    switch_start: SwitchStart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BeginOutcome {
    Accept,
    Cancelled,
}

/// Tracks a quick switch from `Start(handle)` until the backend reports
/// `Begin` for it. A release or a second switch before `Begin` cancels the
/// start, so a late `Begin` (for example from a pointer warp) cannot enter
/// the old PC after the user already came back.
#[derive(Default)]
struct SwitchStart {
    pending: Option<CaptureHandle>,
    cancelled: Option<CaptureHandle>,
}

impl SwitchStart {
    fn begin(&mut self, handle: CaptureHandle) {
        if self.pending != Some(handle) {
            if let Some(old) = self.pending.replace(handle) {
                self.cancelled = Some(old);
            }
        }
    }

    fn cancel(&mut self) {
        if let Some(handle) = self.pending.take() {
            self.cancelled = Some(handle);
        }
    }

    fn on_begin(&mut self, handle: CaptureHandle) -> BeginOutcome {
        if self.cancelled == Some(handle) {
            self.cancelled = None;
            self.pending = None;
            return BeginOutcome::Cancelled;
        }
        if self.pending == Some(handle) {
            self.pending = None;
        }
        BeginOutcome::Accept
    }
}

/// An input event from a capture handle is only valid while this PC holds
/// that capture. A stray event after release must not send `Enter` and queue
/// input to a peer.
fn orphan_input(active_client: Option<CaptureHandle>, event: &CaptureEvent) -> bool {
    active_client.is_none() && matches!(event, CaptureEvent::Input(_))
}

/// How long an armed edge-drop tab keeps blocking pointer capture on its edge.
/// The handoff watcher refreshes the `lan-mouse-drop` file every ~90 ms while
/// the tab is open; a stale file (watcher stopped) must not block capture.
const DROP_ARM_MAX_AGE: Duration = Duration::from_millis(1500);

/// How long a left-button-down marker may block pointer capture. The handoff
/// watcher refreshes `lan-mouse-left` while the button is held; a marker left
/// behind by a stopped watcher or a lost release must expire by itself.
const LEFT_ARM_MAX_AGE: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaptureBlock {
    LeftHeld,
    DropTab,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EdgePriority {
    /// a normal outgoing client capture on this edge
    Outgoing,
    /// the return barrier of an incoming peer: release and ask the peer to leave
    ReturnBarrier,
    /// a client capture shares the edge with an incoming return barrier
    DropOutgoing,
}

/// Decides what an edge activation means when a client capture and an incoming
/// return barrier sit on the same edge. The return barrier must win; otherwise
/// this PC sends both Enter (outgoing capture) and Leave (return barrier) to
/// the controlling peer, which releases and bounces in a loop.
fn edge_priority(capture_type: Option<CaptureType>, has_incoming_barrier: bool) -> EdgePriority {
    match (capture_type, has_incoming_barrier) {
        (Some(CaptureType::EnterOnly), _) => EdgePriority::ReturnBarrier,
        (Some(CaptureType::Default), true) => EdgePriority::DropOutgoing,
        _ => EdgePriority::Outgoing,
    }
}

fn capture_block_for(
    pos: Position,
    drop_text: &str,
    drop_age: Option<Duration>,
    left_held: bool,
    left_age: Option<Duration>,
) -> Option<CaptureBlock> {
    if left_held && left_age.is_some_and(|age| age <= LEFT_ARM_MAX_AGE) {
        return Some(CaptureBlock::LeftHeld);
    }
    if drop_age.is_some_and(|age| age <= DROP_ARM_MAX_AGE) && drop_text.trim() == pos.to_string() {
        return Some(CaptureBlock::DropTab);
    }
    None
}

fn state_is_one(name: &str) -> bool {
    std::fs::read_to_string(crate::runtime_state_path(name))
        .map(|s| s.trim() == "1")
        .unwrap_or(false)
}

/// Why pointer capture must stay on this PC at `pos`, if it must: the left
/// button is held (window/file drag) or the edge drop tab is open for this edge.
/// The handoff watcher writes the edge name to `$XDG_RUNTIME_DIR/lan-mouse-drop`
/// and removes it when the tab closes. The pointer crossing the edge during a
/// drag must stay on this PC so the drop or window handoff can finish.
fn capture_block_at(pos: Position) -> Option<CaptureBlock> {
    let drop_path = crate::runtime_state_path("lan-mouse-drop");
    let drop_text = std::fs::read_to_string(&drop_path).unwrap_or_default();
    let drop_age = file_age(&drop_path);
    let left_path = crate::runtime_state_path("lan-mouse-left");
    let left_age = file_age(&left_path);
    capture_block_for(
        pos,
        &drop_text,
        drop_age,
        state_is_one("lan-mouse-left"),
        left_age,
    )
}

fn file_age(path: &std::path::Path) -> Option<Duration> {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.elapsed().ok())
}

/// upper bound for [`CaptureTask::pending_input`]: a few seconds of mouse
/// motion at 1000 Hz would be far more than a sane round trip
const MAX_PENDING_INPUT: usize = 2048;

impl CaptureTask {
    fn add_capture(&mut self, handle: CaptureHandle, pos: Position, capture_type: CaptureType) {
        self.captures.push((handle, pos, capture_type));
    }

    fn remove_capture(&mut self, handle: CaptureHandle) {
        self.captures.retain(|&(h, ..)| handle != h);
    }

    fn get_pos(&self, handle: CaptureHandle) -> Option<Position> {
        self.captures
            .iter()
            .find(|(h, ..)| *h == handle)
            .map(|(_, p, _)| *p)
    }

    fn get_type(&self, handle: CaptureHandle) -> Option<CaptureType> {
        self.captures
            .iter()
            .find(|(h, ..)| *h == handle)
            .map(|(_, _, t)| *t)
    }

    async fn run(mut self) {
        'run: loop {
            let mut auto_retry = false;
            if let Err(e) = self.do_capture().await {
                log::warn!("input capture exited: {e}");
                // A backend session that died (portal restart, compositor
                // reload) comes back by itself. User-denied creation waits
                // for an explicit EnableCapture request.
                auto_retry = matches!(e, InputCaptureError::Capture(_));
                if auto_retry {
                    log::info!("restarting input capture in 1s");
                }
            }
            loop {
                tokio::select! {
                    r = self.request_rx.recv() => match r.expect("channel closed") {
                        CaptureRequest::Reenable => break,
                        CaptureRequest::Create(h, p, t) => self.add_capture(h, p, t),
                        CaptureRequest::Destroy(h) => self.remove_capture(h),
                        CaptureRequest::Release => { /* nothing to do */ }
                        CaptureRequest::SetReleaseBind(bind) => {
                            self.release_bind.borrow_mut().clone_from(&bind);
                        }
                        CaptureRequest::SetGameMode(on) => self.game_mode = on,
                        CaptureRequest::Start(_) => { /* capture session is not running */ }
                    },
                    _ = tokio::time::sleep(Duration::from_secs(1)), if auto_retry => break,
                    _ = self.cancellation_token.cancelled() => break 'run,
                }
            }
        }
        self.conn.terminate().await;
    }

    async fn do_capture(&mut self) -> Result<(), InputCaptureError> {
        /* allow cancelling capture request */
        let mut capture = tokio::select! {
            r = InputCapture::new(self.backend) => r?,
            _ = self.cancellation_token.cancelled() => return Ok(()),
        };

        let _capture_guard = DropGuard::new(
            self.event_tx.clone(),
            ICaptureEvent::CaptureEnabled,
            ICaptureEvent::CaptureDisabled,
        );

        /* create barriers for active clients */
        let r = self.create_captures(&mut capture).await;
        if let Err(e) = r {
            capture.terminate().await?;
            return Err(e.into());
        }

        let r = self.do_capture_session(&mut capture).await;
        if self.active_client.is_some() {
            // The session also ends on cancellation (for example SIGTERM).
            // Release held keys and the pointer on the peer before leaving.
            if let Err(e) = self.release_capture(&mut capture).await {
                log::warn!("releasing capture on shutdown: {e}");
            }
        }

        // FIXME replace with async drop when stabilized
        capture.terminate().await?;

        r
    }

    async fn create_captures(&mut self, capture: &mut InputCapture) -> Result<(), CaptureError> {
        if self.game_mode {
            log::info!("game mode: no edge captures created");
            return Ok(());
        }
        let captures = self.captures.clone();
        for (handle, pos, _type) in captures {
            tokio::select! {
                r = capture.create(handle, pos) => r?,
                _ = self.cancellation_token.cancelled() => return Ok(()),
            }
        }
        Ok(())
    }

    async fn do_capture_session(
        &mut self,
        capture: &mut InputCapture,
    ) -> Result<(), InputCaptureError> {
        let mut link_check = tokio::time::interval(Duration::from_millis(200));
        link_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = link_check.tick() => {
                    if let Some(handle) = self.active_client {
                        if !self.conn.is_connected(handle) {
                            log::warn!("releasing capture: peer link lost");
                            self.release_capture(capture).await?;
                        } else if self.state == State::WaitingForAck
                            && self
                                .waiting_since
                                .is_some_and(|t| t.elapsed() > Duration::from_millis(3000))
                        {
                            log::warn!("releasing capture: peer did not acknowledge");
                            self.release_capture(capture).await?;
                        }
                    }
                }
                event = capture.next() => match event {
                    Some(event) => self.handle_capture_event(capture, event?).await?,
                    None => return Ok(()),
                },
                (handle, event) = self.conn.recv() => {
                    if let Some(active) = self.active_client {
                        if handle != active {
                            // we only care about events coming from the client we are currently connected to
                            // only `Ack` and `Leave` are relevant
                            continue
                        }
                    }

                    match event {
                        // connection acknowlegded => set state to Sending
                        ProtoEvent::Ack(_) => {
                            if self.state == State::WaitingForAck {
                                log::info!("client {handle} acknowledged the connection!");
                                self.state = State::Sending;
                                self.waiting_since = None;
                                self.flush_pending_input(capture, handle).await?;
                            }
                        }
                        // client disconnected
                        ProtoEvent::Leave(_) => {
                            log::info!("releasing capture: left remote client device region");
                            self.release_capture(capture).await?;
                        },
                        _ => {}
                    }
                },
                e = self.request_rx.recv() => match e.expect("channel closed") {
                    CaptureRequest::Reenable => { /* already active */ },
                    CaptureRequest::Release => self.release_capture(capture).await?,
                    CaptureRequest::Create(h, p, t) => {
                        self.add_capture(h, p, t);
                        if !self.game_mode {
                            capture.create(h, p).await?;
                        }
                    }
                    CaptureRequest::Destroy(h) => {
                        // If the capture we're tearing down is the
                        // currently-active one, treat this as a
                        // release for hook purposes. The release_capture
                        // path also clears active_client and flushes
                        // pressed-key state to the peer; without this,
                        // `cli deactivate` (or a hostname change
                        // re-creating the client) would skip leave_hook.
                        if self.active_client == Some(h) {
                            self.release_capture(capture).await?;
                        }
                        self.remove_capture(h);
                        if !self.game_mode {
                            capture.destroy(h).await?;
                        }
                    }
                    CaptureRequest::SetReleaseBind(bind) => {
                        self.release_bind.borrow_mut().clone_from(&bind);
                    }
                    CaptureRequest::SetGameMode(on) => {
                        self.apply_game_mode(capture, on).await?;
                    }
                    CaptureRequest::Start(h) => {
                        if self.active_client == Some(h) {
                            continue;
                        }
                        let Some(pos) = self.get_pos(h) else {
                            log::warn!("quick switch: capture handle {h} has no position");
                            continue;
                        };
                        if self.active_client.is_some() {
                            // Moving straight from one peer to another: leave the
                            // old peer before starting the new target.
                            self.release_capture(capture).await?;
                        }
                        self.switch_start.begin(h);
                        let started = capture.start(h).await?;
                        if !started {
                            #[cfg(target_os = "linux")]
                            if let Err(e) = crate::switch::warp_to_edge(to_ipc_pos(pos)) {
                                log::warn!("quick switch: {e}");
                            }
                        }
                    }
                },
                _ = self.cancellation_token.cancelled() => break,
            }
        }
        Ok(())
    }

    /// Remove every edge barrier while game mode is on, and create them
    /// again when it is turned off. `self.captures` always lists the wanted
    /// barriers, so a backend restart sees the same set.
    async fn apply_game_mode(
        &mut self,
        capture: &mut InputCapture,
        on: bool,
    ) -> Result<(), CaptureError> {
        if self.game_mode == on {
            return Ok(());
        }
        self.game_mode = on;
        if on {
            if self.active_client.is_some() {
                log::info!("game mode on: releasing the active capture");
                self.release_capture(capture).await?;
            }
            let handles: Vec<CaptureHandle> = self.captures.iter().map(|&(h, ..)| h).collect();
            for h in &handles {
                capture.destroy(*h).await?;
            }
            log::info!("game mode on: removed {} edge capture(s)", handles.len());
        } else {
            let captures = self.captures.clone();
            for &(h, p, _) in &captures {
                capture.create(h, p).await?;
            }
            log::info!("game mode off: restored {} edge capture(s)", captures.len());
        }
        Ok(())
    }

    async fn handle_capture_event(
        &mut self,
        capture: &mut InputCapture,
        event: (CaptureHandle, CaptureEvent),
    ) -> Result<(), CaptureError> {
        let (handle, event) = event;
        log::trace!("({handle}): {event:?}");

        if self.game_mode {
            if event == CaptureEvent::Begin {
                log::debug!("game mode: ignoring capture begin on {handle}");
                let _ = capture.release().await;
            }
            return Ok(());
        }

        // Super+Alt+F1/F2/F3 switch PCs and Super+Alt+F4 locks the mouse
        // while input is captured. The compositor shortcut inhibitor hides
        // these chords from Hyprland.
        if let CaptureEvent::Input(Event::Keyboard(KeyboardEvent::Key { key, state: 1, .. })) =
            &event
        {
            let slot = crate::switch::key_from_scancode(*key);
            let lock = crate::switch::is_lock_scancode(*key);
            if slot.is_some() || lock {
                let meta = capture.keys_pressed(&[scancode::Linux::KeyLeftMeta]);
                let alt = capture.keys_pressed(&[scancode::Linux::KeyLeftAlt])
                    || capture.keys_pressed(&[scancode::Linux::KeyRightalt]);
                if crate::switch::switch_chord_pressed(meta, alt, true) {
                    if self
                        .last_switch_hotkey
                        .is_none_or(|t| t.elapsed() >= Duration::from_millis(350))
                    {
                        self.last_switch_hotkey = Some(Instant::now());
                        self.pending_input.clear();
                        let event = match slot {
                            Some(slot) => ICaptureEvent::SwitchRequested(slot.to_string()),
                            None => ICaptureEvent::LockRequested,
                        };
                        self.event_tx.send(event).expect("channel closed");
                    }
                    return Ok(());
                }
            }
        }

        if event == CaptureEvent::Release {
            log::warn!("releasing capture: backend rescue or input fallback");
            return self.release_capture(capture).await;
        }

        if capture.keys_pressed(&self.release_bind.borrow()) {
            log::info!("releasing capture: release-bind pressed");
            return self.release_capture(capture).await;
        }

        if orphan_input(self.active_client, &event) {
            log::debug!("ignoring input from capture {handle} without an active capture");
            return Ok(());
        }

        if event == CaptureEvent::Begin
            && self.switch_start.on_begin(handle) == BeginOutcome::Cancelled
        {
            log::info!(
                "quick switch: cancelled before entering client {handle}; releasing capture"
            );
            self.pending_input.clear();
            return capture.release().await;
        }

        if event == CaptureEvent::Begin {
            self.event_tx
                .send(ICaptureEvent::CaptureBegin(handle))
                .expect("channel closed");
        }

        // a capture can be destroyed while an event from it is still queued
        let Some(pos) = self.get_pos(handle) else {
            log::debug!("ignoring event for unknown capture {handle}");
            return Ok(());
        };

        let has_incoming_barrier = self
            .captures
            .iter()
            .any(|(_, p, t)| *p == pos && *t == CaptureType::EnterOnly);
        match edge_priority(self.get_type(handle), has_incoming_barrier) {
            EdgePriority::ReturnBarrier => {
                // Return barrier for a peer controlling this PC. Always release
                // the local activation; Service decides whether to send Leave.
                // Use release_capture so an active capture is cleared and the
                // outgoing bounce guard cannot stay set after the return.
                self.pending_input.clear();
                return self.release_capture(capture).await;
            }
            EdgePriority::DropOutgoing => {
                if event == CaptureEvent::Begin {
                    log::info!(
                        "capture: return barrier on {pos} wins; not entering client {handle}"
                    );
                }
                self.pending_input.clear();
                return self.release_capture(capture).await;
            }
            EdgePriority::Outgoing => {}
        }

        // A drag (left button held) or the edge drop tab must stay on this PC.
        // Only check the marker files when a capture starts: checking on every
        // pointer event added four file reads per movement and could drop an
        // active drag in the middle of a click.
        if event == CaptureEvent::Begin {
            if let Some(block) = capture_block_at(pos) {
                match block {
                    CaptureBlock::LeftHeld => {
                        log::info!("capture: left button held on {pos}, keeping pointer on this PC")
                    }
                    CaptureBlock::DropTab => {
                        log::info!("capture: drop tab armed on {pos}, keeping pointer on this PC")
                    }
                }
                self.pending_input.clear();
                return capture.release().await;
            }
        }

        // If the peer link is down, do not grab the pointer at the edge. It
        // would be released again right away and can feel stuck at the edge.
        if !self.conn.is_connected(handle) {
            if event == CaptureEvent::Begin {
                crate::connect::log_throttled(log::Level::Warn, "peer_not_connected", || {
                    format!("capture: peer not connected on {pos}, staying on this PC")
                });
            }
            self.pending_input.clear();
            return capture.release().await;
        }

        // activated a new client
        if event == CaptureEvent::Begin && Some(handle) != self.active_client {
            self.state = State::WaitingForAck;
            self.waiting_since = Some(Instant::now());
            self.pending_input.clear();
            self.active_client.replace(handle);
            self.event_tx
                .send(ICaptureEvent::ClientEntered(handle))
                .expect("channel closed");
        }

        let opposite_pos = to_proto_pos(pos.opposite());

        let event = match event {
            CaptureEvent::Release => return self.release_capture(capture).await,
            CaptureEvent::Begin => ProtoEvent::Enter(opposite_pos),
            CaptureEvent::Input(e) => match self.state {
                // connection not acknowledged: repeat the `Enter` event and keep
                // the input for when the `Ack` arrives. Dropping it made the
                // cursor stall for a whole round trip (tens of ms on Wi-Fi)
                // right after crossing, and lost clicks and keys typed then.
                State::WaitingForAck => {
                    if self.pending_input.len() == MAX_PENDING_INPUT {
                        self.pending_input.pop_front();
                    }
                    self.pending_input.push_back(e);
                    ProtoEvent::Enter(opposite_pos)
                }
                State::Sending => ProtoEvent::Input(e),
            },
        };

        if let Err(e) = self.conn.send(event, handle).await {
            const DUR: Duration = Duration::from_millis(500);
            debounce!(PREV_LOG, DUR, log::warn!("releasing capture: {e}"));
            // Funnel through release_capture so the leave_hook
            // fires and active_client is cleared (without this the
            // active_client field would stay stale until the next
            // Begin from a different handle).
            self.release_capture(capture).await?;
        }
        Ok(())
    }

    /// send the input held back while waiting for the `Ack`
    async fn flush_pending_input(
        &mut self,
        capture: &mut InputCapture,
        handle: CaptureHandle,
    ) -> Result<(), CaptureError> {
        if !self.pending_input.is_empty() {
            log::debug!(
                "sending {} events captured before the ack",
                self.pending_input.len()
            );
        }
        while let Some(e) = self.pending_input.pop_front() {
            if let Err(e) = self.conn.send(ProtoEvent::Input(e), handle).await {
                log::warn!("releasing capture: {e}");
                return self.release_capture(capture).await;
            }
        }
        Ok(())
    }

    async fn release_capture(&mut self, capture: &mut InputCapture) -> Result<(), CaptureError> {
        self.waiting_since = None;
        self.switch_start.cancel();

        self.pending_input.clear();
        // If we have an active client, notify them we're leaving
        if let Some(handle) = self.active_client.take() {
            // Surface the leave to the service layer so it can fire
            // the per-client leave_hook. Sent before the network
            // teardown below so we never race against the peer
            // disappearing.
            self.event_tx
                .send(ICaptureEvent::ClientLeft(handle))
                .expect("channel closed");
            // Synthesize key-up events for every key still held in the
            // capture's pressed_keys set BEFORE sending Leave. Without
            // this, pressing the release-bind chord (typically all four
            // modifiers) leaves the peer with phantom held modifiers:
            // the down events were forwarded while capture was active,
            // but the matching up events arrive after the local tap
            // flips to passthrough and never reach the peer. The peer
            // then runs every subsequent keystroke through those held
            // mods until its watchdog times out (1+ s) or our Leave
            // arrives РІР‚вЂќ and Leave can be lost over UDP/DTLS.
            for key in capture.take_pressed_keys() {
                let key_up = ProtoEvent::Input(Event::Keyboard(KeyboardEvent::Key {
                    time: 0,
                    key: key as u32,
                    state: 0,
                }));
                if let Err(e) = self.conn.send(key_up, handle).await {
                    log::warn!("failed to send key-up to client {handle}: {e}");
                }
            }
            // Reset the modifier mask too. The peer's input-emulation
            // layer keeps a separate XKB-style modifier state that's
            // updated by KeyboardEvent::Modifiers, distinct from the
            // pressed_keys set drained above. Without this, an
            // already-locked CapsLock would survive the release.
            let mods_zero = ProtoEvent::Input(Event::Keyboard(KeyboardEvent::Modifiers {
                depressed: 0,
                latched: 0,
                locked: 0,
                group: 0,
            }));
            if let Err(e) = self.conn.send(mods_zero, handle).await {
                log::warn!("failed to reset modifiers on client {handle}: {e}");
            }

            log::info!("sending Leave event to client {handle}");
            if let Err(e) = self.conn.send(ProtoEvent::Leave(0), handle).await {
                log::warn!("failed to send Leave to client {handle}: {e}");
            }
        }
        capture.release().await
    }
}

thread_local! {
    static PREV_LOG: Cell<Option<Instant>> = const { Cell::new(None) };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    WaitingForAck,
    Sending,
}

fn to_capture_pos(pos: lan_mouse_ipc::Position) -> input_capture::Position {
    match pos {
        lan_mouse_ipc::Position::Left => input_capture::Position::Left,
        lan_mouse_ipc::Position::Right => input_capture::Position::Right,
        lan_mouse_ipc::Position::Top => input_capture::Position::Top,
        lan_mouse_ipc::Position::Bottom => input_capture::Position::Bottom,
    }
}

fn to_ipc_pos(pos: input_capture::Position) -> lan_mouse_ipc::Position {
    match pos {
        input_capture::Position::Left => lan_mouse_ipc::Position::Left,
        input_capture::Position::Right => lan_mouse_ipc::Position::Right,
        input_capture::Position::Top => lan_mouse_ipc::Position::Top,
        input_capture::Position::Bottom => lan_mouse_ipc::Position::Bottom,
    }
}

fn to_proto_pos(pos: input_capture::Position) -> lan_mouse_proto::Position {
    match pos {
        input_capture::Position::Left => lan_mouse_proto::Position::Left,
        input_capture::Position::Right => lan_mouse_proto::Position::Right,
        input_capture::Position::Top => lan_mouse_proto::Position::Top,
        input_capture::Position::Bottom => lan_mouse_proto::Position::Bottom,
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
    fn cancelled_quick_switch_ignores_a_late_begin() {
        let mut start = SwitchStart::default();
        start.begin(2);
        assert_eq!(start.on_begin(2), BeginOutcome::Accept);
        // Release before Begin: the late Begin from the warp is cancelled.
        start.begin(3);
        start.cancel();
        assert_eq!(start.on_begin(3), BeginOutcome::Cancelled);
        // A later real Begin for the same handle is accepted again.
        assert_eq!(start.on_begin(3), BeginOutcome::Accept);
        // Switching from one pending peer to another cancels the old one.
        start.begin(2);
        start.begin(4);
        assert_eq!(start.on_begin(2), BeginOutcome::Cancelled);
        assert_eq!(start.on_begin(4), BeginOutcome::Accept);
    }

    #[test]
    fn stray_input_without_an_active_capture_is_dropped() {
        let motion = CaptureEvent::Input(Event::Pointer(input_event::PointerEvent::Motion {
            time: 0,
            dx: 1.0,
            dy: 0.0,
        }));
        assert!(orphan_input(None, &motion));
        assert!(!orphan_input(Some(0), &motion));
        assert!(!orphan_input(None, &CaptureEvent::Begin));
        assert!(!orphan_input(None, &CaptureEvent::Release));
    }

    #[test]
    fn return_barrier_wins_over_outgoing_capture_on_the_same_left_edge() {
        use CaptureType::*;
        assert_eq!(
            edge_priority(Some(EnterOnly), true),
            EdgePriority::ReturnBarrier
        );
        assert_eq!(
            edge_priority(Some(Default), true),
            EdgePriority::DropOutgoing
        );
        assert_eq!(edge_priority(Some(Default), false), EdgePriority::Outgoing);
        assert_eq!(edge_priority(None, true), EdgePriority::Outgoing);
    }

    #[test]
    fn capture_block_respects_left_button_and_fresh_drop_edge() {
        let fresh = Some(Duration::from_millis(200));
        let stale = Some(LEFT_ARM_MAX_AGE + Duration::from_millis(1));
        assert_eq!(
            capture_block_for(Position::Left, "", None, true, fresh),
            Some(CaptureBlock::LeftHeld)
        );
        assert_eq!(
            capture_block_for(Position::Left, "", None, true, stale),
            None
        );
        assert_eq!(
            capture_block_for(Position::Left, "", None, true, None),
            None
        );
        assert_eq!(
            capture_block_for(Position::Left, "left\n", fresh, false, None),
            Some(CaptureBlock::DropTab)
        );
        assert_eq!(
            capture_block_for(Position::Left, "right\n", fresh, false, None),
            None
        );
        assert_eq!(
            capture_block_for(Position::Left, "left\n", None, false, None),
            None
        );
        assert_eq!(
            capture_block_for(
                Position::Left,
                "left\n",
                Some(DROP_ARM_MAX_AGE + Duration::from_millis(1)),
                false,
                fresh
            ),
            None
        );
    }
}
