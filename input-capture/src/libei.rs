use ashpd::{
    desktop::{
        Session,
        input_capture::{
            Activated, ActivatedBarrier, Barrier, BarrierID, Capabilities, CreateSessionOptions,
            InputCapture, Region, ReleaseOptions, Zones,
        },
    },
    enumflags2::BitFlags,
};
use async_trait::async_trait;
use futures::{FutureExt, StreamExt};
use reis::{
    ei::{self, handshake::ContextType},
    event::{Connection, DeviceCapability, EiEvent},
    tokio::EiConvertEventStream,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    env, io,
    num::NonZeroU32,
    os::unix::net::UnixStream,
    pin::Pin,
    rc::Rc,
    sync::{Arc, LazyLock},
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tokio::{
    sync::{
        Notify,
        mpsc::{self, Receiver, Sender},
    },
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

use futures_core::Stream;

use input_event::Event;

use crate::CaptureEvent;

use super::{
    Capture as LanMouseInputCapture, Position,
    error::{CaptureError, LibeiCaptureCreationError},
};

/* there is a bug in xdg-remote-desktop-portal-gnome / mutter that
 * prevents receiving further events after a session has been disabled once.
 * Therefore the session needs to be recreated when the barriers are updated */

/* mutter also kills the session whenever ei devices come and go, so there the
 * whole session has to be torn down and recreated on every device change.
 * Elsewhere that is pure overhead: each restart costs a CreateSession +
 * ConnectToEIS round trip, and compositors that keep per-session state around
 * (hyprland leaks a keymap fd per eis session, see hyprwm/Hyprland) can be
 * driven out of file descriptors by the churn.
 * Set LM_RESTART_SESSION_ON_DEVICE_CHANGE=1/0 to override the default. */
static RESTART_SESSION_ON_DEVICE_CHANGE: LazyLock<bool> =
    LazyLock::new(restart_session_on_device_change);

fn restart_session_on_device_change() -> bool {
    match env::var("LM_RESTART_SESSION_ON_DEVICE_CHANGE").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => env::var("XDG_CURRENT_DESKTOP")
            .is_ok_and(|desktops| desktops.to_uppercase().split(':').any(|d| d == "GNOME")),
    }
}

/// events that necessitate restarting the capture session
#[derive(Clone, Copy, Debug)]
enum LibeiNotifyEvent {
    Create(Position),
    Destroy(Position),
}

#[allow(dead_code)]
pub struct LibeiInputCapture {
    input_capture: Pin<Box<InputCapture>>,
    capture_task: JoinHandle<Result<(), CaptureError>>,
    event_rx: Receiver<(Position, CaptureEvent)>,
    notify_capture: Sender<LibeiNotifyEvent>,
    /// Cancelled when the transfer capture layer releases the active
    /// activation. The portal activation is released only when the token for
    /// that exact activation is cancelled, so a late release can never be
    /// lost while the session is between activations.
    release_slot: Rc<RefCell<Option<CancellationToken>>>,
    cancellation_token: CancellationToken,
    terminated: bool,
}

/// returns (start pos, end pos), inclusive
fn pos_to_barrier(r: &Region, pos: Position) -> (i32, i32, i32, i32) {
    let (x, y) = (r.x_offset(), r.y_offset());
    let (w, h) = (r.width() as i32, r.height() as i32);
    match pos {
        Position::Left => (x, y, x, y + h - 1),
        Position::Right => (x + w, y, x + w, y + h - 1),
        Position::Top => (x, y, x + w - 1, y),
        Position::Bottom => (x, y + h, x + w - 1, y + h),
    }
}

/// Ashpd does not expose fields
#[derive(Clone, Copy, Debug)]
struct ICBarrier {
    barrier_id: BarrierID,
    position: (i32, i32, i32, i32),
}

impl ICBarrier {
    fn new(barrier_id: BarrierID, position: (i32, i32, i32, i32)) -> Self {
        Self {
            barrier_id,
            position,
        }
    }
}

impl From<ICBarrier> for Barrier {
    fn from(barrier: ICBarrier) -> Self {
        Barrier::new(barrier.barrier_id, barrier.position)
    }
}

fn select_barriers(
    zones: &Zones,
    clients: &[Position],
    next_barrier_id: &mut NonZeroU32,
) -> (Vec<ICBarrier>, HashMap<BarrierID, Position>) {
    let mut pos_for_barrier = HashMap::new();
    let mut barriers: Vec<ICBarrier> = vec![];

    for pos in clients {
        let mut client_barriers = zones
            .regions()
            .iter()
            .map(|r| {
                let id = *next_barrier_id;
                *next_barrier_id = next_barrier_id
                    .checked_add(1)
                    .expect("barrier id out of range");
                let position = pos_to_barrier(r, *pos);
                pos_for_barrier.insert(id, *pos);
                ICBarrier::new(id, position)
            })
            .collect();
        barriers.append(&mut client_barriers);
    }
    (barriers, pos_for_barrier)
}

async fn update_barriers(
    input_capture: &InputCapture,
    session: &Session<InputCapture>,
    active_clients: &[Position],
    next_barrier_id: &mut NonZeroU32,
) -> Result<(Vec<ICBarrier>, HashMap<BarrierID, Position>), ashpd::Error> {
    let zones = input_capture
        .zones(session, Default::default())
        .await?
        .response()?;
    log::debug!("zones: {zones:?}");

    let (barriers, id_map) = select_barriers(&zones, active_clients, next_barrier_id);
    log::debug!("barriers: {barriers:?}");
    log::debug!("client for barrier id: {id_map:?}");

    let ashpd_barriers: Vec<Barrier> = barriers.iter().copied().map(|b| b.into()).collect();
    let response = input_capture
        .set_pointer_barriers(
            session,
            &ashpd_barriers,
            zones.zone_set(),
            Default::default(),
        )
        .await?;
    let response = response.response()?;
    log::debug!("{response:?}");
    Ok((barriers, id_map))
}

async fn create_session(
    input_capture: &InputCapture,
) -> std::result::Result<(Session<InputCapture>, BitFlags<Capabilities>), ashpd::Error> {
    log::debug!("creating input capture session");
    let create_session_options = CreateSessionOptions::default().set_capabilities(
        Capabilities::Keyboard | Capabilities::Pointer | Capabilities::Touchscreen,
    );
    input_capture
        .create_session(None, create_session_options)
        .await
}

async fn connect_to_eis(
    input_capture: &InputCapture,
    session: &Session<InputCapture>,
) -> Result<(ei::Context, Connection, EiConvertEventStream), CaptureError> {
    log::debug!("connect_to_eis");
    let fd = input_capture
        .connect_to_eis(session, Default::default())
        .await?;

    // create unix stream from fd
    let stream = UnixStream::from(fd);
    stream.set_nonblocking(true)?;

    // create ei context
    let context = ei::Context::new(stream)?;
    let (conn, event_stream) = context
        .handshake_tokio("de.feschber.LanMouse", ContextType::Receiver)
        .await?;

    Ok((context, conn, event_stream))
}

async fn libei_event_handler(
    mut ei_event_stream: EiConvertEventStream,
    context: ei::Context,
    event_tx: Sender<(Position, CaptureEvent)>,
    release_session: Arc<Notify>,
    current_pos: Rc<Cell<Option<Position>>>,
) -> Result<(), CaptureError> {
    loop {
        let ei_event = ei_event_stream
            .next()
            .await
            .ok_or(CaptureError::EndOfStream)??;
        log::trace!("from ei: {ei_event:?}");
        let client = current_pos.get();
        handle_ei_event(ei_event, client, &context, &event_tx, &release_session).await?;
    }
}

impl LibeiInputCapture {
    pub async fn new() -> std::result::Result<Self, LibeiCaptureCreationError> {
        let input_capture = Box::pin(InputCapture::new().await?);
        let input_capture_ptr = input_capture.as_ref().get_ref() as *const InputCapture;
        let first_session = Some(create_session(unsafe { &*input_capture_ptr }).await?);

        let (event_tx, event_rx) = mpsc::channel(1);
        let (notify_capture, notify_rx) = mpsc::channel(1);
        let release_slot = Rc::new(RefCell::new(None));

        let cancellation_token = CancellationToken::new();

        let capture = do_capture(
            input_capture_ptr,
            notify_rx,
            release_slot.clone(),
            first_session,
            event_tx,
            cancellation_token.clone(),
        );
        let capture_task = tokio::task::spawn_local(capture);

        let producer = Self {
            input_capture,
            event_rx,
            capture_task,
            notify_capture,
            release_slot,
            cancellation_token,
            terminated: false,
        };

        Ok(producer)
    }
}

async fn do_capture(
    input_capture: *const InputCapture,
    mut capture_event: Receiver<LibeiNotifyEvent>,
    release_slot: Rc<RefCell<Option<CancellationToken>>>,
    session: Option<(Session<InputCapture>, BitFlags<Capabilities>)>,
    event_tx: Sender<(Position, CaptureEvent)>,
    cancellation_token: CancellationToken,
) -> Result<(), CaptureError> {
    let mut session = session.map(|s| s.0);

    /* safety: libei_task does not outlive Self */
    let input_capture = unsafe { &*input_capture };
    let mut active_clients: Vec<Position> = vec![];
    let mut next_barrier_id = NonZeroU32::new(1).expect("id must be non-zero");

    let mut zones_changed = input_capture.receive_zones_changed().await?;

    loop {
        // do capture session
        let cancel_session = CancellationToken::new();
        let cancel_update = CancellationToken::new();

        let mut capture_event_occured: Option<LibeiNotifyEvent> = None;
        let mut zones_have_changed = false;

        // kill session if clients need to be updated
        let handle_session_update_request = async {
            tokio::select! {
                _ = cancellation_token.cancelled() => {
                    log::debug!("cancelled")
                }, /* exit requested */
                _ = cancel_update.cancelled() => {
                    log::debug!("update task cancelled");
                }, /* session exited */
                _ = zones_changed.next() => {
                    log::debug!("zones changed!");
                    zones_have_changed = true
                }, /* zones have changed */
                e = capture_event.recv() => if let Some(e) = e { /* clients changed */
                    log::debug!("capture event: {e:?}");
                    capture_event_occured.replace(e);
                },
            }
            // kill session (might already be dead!)
            log::debug!("=> cancelling session");
            cancel_session.cancel();
        };

        if !active_clients.is_empty() {
            // create session
            let mut session = match session.take() {
                Some(s) => s,
                None => create_session(input_capture).await?.0,
            };

            let capture_session = do_capture_session(
                input_capture,
                &mut session,
                &event_tx,
                &active_clients,
                &mut next_barrier_id,
                &release_slot,
                (cancel_session.clone(), cancel_update.clone()),
            );

            let (capture_result, ()) = tokio::join!(capture_session, handle_session_update_request);
            log::debug!("capture session + session_update task done!");

            // disable capture
            log::debug!("disabling input capture");
            if let Err(e) = input_capture.disable(&session, Default::default()).await {
                log::warn!("input_capture.disable(&session) {e}");
            }
            if let Err(e) = session.close().await {
                log::warn!("session.close(): {e}");
            }

            // propagate error from capture session
            capture_result?;
        } else {
            handle_session_update_request.await;
        }

        // update clients if requested
        if let Some(event) = capture_event_occured.take() {
            match event {
                LibeiNotifyEvent::Create(p) => active_clients.push(p),
                LibeiNotifyEvent::Destroy(p) => active_clients.retain(|&pos| pos != p),
            }
        }

        // break
        if cancellation_token.is_cancelled() {
            break Ok(());
        }
    }
}

/// After releasing an activation, ignore new activations briefly. The pointer
/// rests on the edge right after crossing, so queued barrier signals from that
/// push must be released without starting another capture.
/// Short window for repeated portal activations from one push. Keep it small:
/// returning to the edge right after a switch must work without a second push.
const PORTAL_HANDOVER_GRACE: Duration = Duration::from_millis(150);

struct ActiveActivation {
    activated: Activated,
    pos: Position,
    barrier: Option<ICBarrier>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActivationAction {
    Begin,
    Track,
    ReleaseStale,
}

fn activation_action(active: bool, in_grace: bool) -> ActivationAction {
    if active {
        ActivationAction::Track
    } else if in_grace {
        ActivationAction::ReleaseStale
    } else {
        ActivationAction::Begin
    }
}

fn activation_target(
    activated: &Activated,
    barriers: &[ICBarrier],
    pos_for_barrier_id: &HashMap<BarrierID, Position>,
) -> (Position, Option<ICBarrier>) {
    // Some compositors omit the position; fall back to the origin instead of
    // panicking the daemon.
    let cursor = activated.cursor_position().unwrap_or((0.0, 0.0));
    if activated.cursor_position().is_none() {
        log::warn!("compositor did not report the cursor position");
    }
    let barrier_id = match activated.barrier_id() {
        Some(ActivatedBarrier::Barrier(id)) => id,
        // workaround for KDE plasma not reporting barrier ids
        Some(ActivatedBarrier::UnknownBarrier) | None => {
            find_corresponding_client(barriers, cursor)
        }
    };
    let (barrier_id, pos) = match pos_for_barrier_id.get(&barrier_id) {
        Some(pos) => (barrier_id, *pos),
        None => {
            log::warn!("INVALID BARRIER ID: Id {barrier_id} does not exist!");
            let id = find_corresponding_client(barriers, cursor);
            let Some(&pos) = pos_for_barrier_id.get(&id) else {
                log::warn!("no barrier id matches the cursor position; ignoring activation");
                return (
                    *pos_for_barrier_id
                        .values()
                        .next()
                        .unwrap_or(&Position::Left),
                    None,
                );
            };
            (id, pos)
        }
    };
    let barrier = barriers
        .iter()
        .copied()
        .find(|b| b.barrier_id == barrier_id);
    (pos, barrier)
}

async fn do_capture_session(
    input_capture: &InputCapture,
    session: &mut Session<InputCapture>,
    event_tx: &Sender<(Position, CaptureEvent)>,
    active_clients: &[Position],
    next_barrier_id: &mut NonZeroU32,
    release_slot: &Rc<RefCell<Option<CancellationToken>>>,
    cancel: (CancellationToken, CancellationToken),
) -> Result<(), CaptureError> {
    let (cancel_session, cancel_update) = cancel;
    // current client
    let current_pos = Rc::new(Cell::new(None));

    // connect to eis server
    let (context, _conn, ei_event_stream) = connect_to_eis(input_capture, session).await?;

    // set barriers
    let (barriers, pos_for_barrier_id) =
        update_barriers(input_capture, session, active_clients, next_barrier_id).await?;

    log::debug!("enabling session");
    input_capture.enable(session, Default::default()).await?;

    // cancellation token to release session
    let release_session = Arc::new(Notify::new());

    // async event task
    let cancel_ei_handler = CancellationToken::new();
    let event_chan = event_tx.clone();
    let pos = current_pos.clone();
    let cancel_session_clone = cancel_session.clone();
    let release_session_clone = release_session.clone();
    let cancel_ei_handler_clone = cancel_ei_handler.clone();
    let ei_task = async move {
        tokio::select! {
            r = libei_event_handler(
                ei_event_stream,
                context,
                event_chan,
                release_session_clone,
                pos,
            ) => {
                log::debug!("libei exited: {r:?} cancelling session task");
                cancel_session_clone.cancel();
            }
            _ = cancel_ei_handler_clone.cancelled() => {},
        }
        Ok::<(), CaptureError>(())
    };

    let capture_session_task = async {
        // receiver for activation tokens
        let mut activated = input_capture.receive_activated().await?;
        let mut ei_devices_changed = false;
        let mut active: Option<ActiveActivation> = None;
        let mut suppress_until: Option<Instant> = None;
        loop {
            let active_token = release_slot.borrow().clone();
            tokio::select! {
                activated = activated.next() => {
                    let activated = activated.ok_or(CaptureError::ActivationClosed)?;
                    log::debug!("activated: {activated:?}");
                    let (pos, barrier) =
                        activation_target(&activated, &barriers, &pos_for_barrier_id);
                    let in_grace = suppress_until.is_some_and(|until| Instant::now() < until);
                    match activation_action(active.is_some(), in_grace) {
                        ActivationAction::Track => {
                            // The portal can emit several activations for one push
                            // against an edge; only the newest activation can be
                            // released, so track it without sending Begin again.
                            if let Some(current) = active.as_mut() {
                                log::debug!("activation superseded while capturing; tracking the latest one");
                                current.activated = activated;
                                current.pos = pos;
                                current.barrier = barrier;
                                current_pos.replace(Some(pos));
                            }
                        }
                        ActivationAction::ReleaseStale => {
                            log::debug!("releasing stale activation during handover grace");
                            if let Err(e) = release_capture(
                                input_capture,
                                session,
                                &activated,
                                pos,
                                barrier,
                            )
                            .await
                            {
                                log::warn!("could not release stale input capture activation: {e}");
                            }
                        }
                        ActivationAction::Begin => {
                            suppress_until = None;
                            current_pos.replace(Some(pos));
                            let token = CancellationToken::new();
                            *release_slot.borrow_mut() = Some(token);
                            // client entered => send event
                            event_tx.send((pos, CaptureEvent::Begin)).await.expect("no channel");
                            active = Some(ActiveActivation {
                                activated,
                                pos,
                                barrier,
                            });
                        }
                    }
                }
                _ = async {
                    match active_token.as_ref() {
                        Some(token) => token.cancelled().await,
                        None => std::future::pending::<()>().await,
                    }
                } => {
                    if let Some(current) = active.take() {
                        *release_slot.borrow_mut() = None;
                        current_pos.replace(None);
                        log::debug!(
                            "releasing input capture activation {:?}",
                            current.activated.activation_id()
                        );
                        release_capture(
                            input_capture,
                            session,
                            &current.activated,
                            current.pos,
                            current.barrier,
                        )
                        .await?;
                        suppress_until = Some(Instant::now() + PORTAL_HANDOVER_GRACE);
                    }
                }
                _ = release_session.notified() => { /* release session */
                    log::debug!("ei devices changed");
                    ei_devices_changed = true;
                }
                _ = cancel_session.cancelled() => { /* kill session notify */
                    log::debug!("session cancel requested");
                    break
                },
            }
            if ei_devices_changed {
                /* for whatever reason, GNOME seems to kill the session
                 * as soon as devices are added or removed, so we need
                 * to cancel */
                break;
            }
        }
        release_slot.borrow_mut().take();
        current_pos.replace(None);
        // cancel libei task
        log::debug!("session exited: killing libei task");
        cancel_ei_handler.cancel();
        Ok::<(), CaptureError>(())
    };

    let (a, b) = tokio::join!(ei_task, capture_session_task);

    cancel_update.cancel();

    log::debug!("both session and ei task finished!");
    a?;
    b?;

    Ok(())
}

/// Compute a safe cursor release coordinate strictly inside the activated barrier's zone.
/// Compositors such as Hyprland can report an activation cursor_position that overshoots
/// past the barrier edge (e.g. x = -6 on a Left barrier at x = 0), so clamping onto the
/// barrier coordinate before applying the 1px inward offset prevents re-trigger loops.
fn release_cursor_position(
    cursor: (f32, f32),
    barrier: Option<ICBarrier>,
    pos: Position,
) -> (f64, f64) {
    let (x, y) = (cursor.0 as f64, cursor.1 as f64);
    const OFFSET: f64 = 1.0;
    match (pos, barrier.map(|b| b.position)) {
        (Position::Left, Some((bx, y1, _, y2))) => (
            x.max(bx as f64) + OFFSET,
            y.clamp(y1.min(y2) as f64, y1.max(y2) as f64),
        ),
        (Position::Right, Some((bx, y1, _, y2))) => (
            x.min(bx as f64) - OFFSET,
            y.clamp(y1.min(y2) as f64, y1.max(y2) as f64),
        ),
        (Position::Top, Some((x1, by, x2, _))) => (
            x.clamp(x1.min(x2) as f64, x1.max(x2) as f64),
            y.max(by as f64) + OFFSET,
        ),
        (Position::Bottom, Some((x1, by, x2, _))) => (
            x.clamp(x1.min(x2) as f64, x1.max(x2) as f64),
            y.min(by as f64) - OFFSET,
        ),
        (Position::Left, None) => (x + OFFSET, y),
        (Position::Right, None) => (x - OFFSET, y),
        (Position::Top, None) => (x, y + OFFSET),
        (Position::Bottom, None) => (x, y - OFFSET),
    }
}

async fn release_capture(
    input_capture: &InputCapture,
    session: &Session<InputCapture>,
    activated: &Activated,
    current_pos: Position,
    barrier: Option<ICBarrier>,
) -> Result<(), CaptureError> {
    if let Some(activation_id) = activated.activation_id() {
        log::debug!("releasing input capture {activation_id}");
    }
    let mut release_options =
        ReleaseOptions::default().set_activation_id(activated.activation_id());
    if let Some((x, y)) = activated.cursor_position() {
        log::debug!("client entered @ ({x}, {y})");
        let cursor_position = release_cursor_position((x, y), barrier, current_pos);
        release_options = release_options.set_cursor_position(Some(cursor_position));
    } else {
        log::warn!("compositor did not report cursor position; releasing without a position");
    }
    input_capture.release(session, release_options).await?;
    Ok(())
}

fn find_corresponding_client(barriers: &[ICBarrier], pos: (f32, f32)) -> BarrierID {
    barriers
        .iter()
        .copied()
        .min_by_key(|b| {
            let (x1, y1, x2, y2) = b.position;
            let (x1, y1, x2, y2) = (x1 as f32, y1 as f32, x2 as f32, y2 as f32);
            distance_to_line(((x1, y1), (x2, y2)), pos) as i32
        })
        .map(|b| b.barrier_id)
        .expect("active capture always has at least one barrier")
}

fn distance_to_line(line: ((f32, f32), (f32, f32)), p: (f32, f32)) -> f32 {
    let ((x1, y1), (x2, y2)) = line;
    let (x0, y0) = p;
    /*
     * we use the fact that for the triangle spanned by the line and p,
     * the height of the triangle is the desired distance and can be calculated by
     * h = 2A / b with b being the line_length and
     */
    let double_triangle_area = ((y2 - y1) * x0 - (x2 - x1) * y0 + x2 * y1 - y2 * x1).abs();
    let line_length = ((y2 - y1).powf(2.0) + (x2 - x1).powf(2.0)).sqrt();
    let distance = double_triangle_area / line_length;
    log::debug!("distance to line({line:?}, {p:?}) = {distance}");
    distance
}

async fn handle_ei_event(
    ei_event: EiEvent,
    current_client: Option<Position>,
    context: &ei::Context,
    event_tx: &Sender<(Position, CaptureEvent)>,
    release_session: &Notify,
) -> Result<(), CaptureError> {
    let all_capabilities = DeviceCapability::Pointer
        | DeviceCapability::PointerAbsolute
        | DeviceCapability::Keyboard
        | DeviceCapability::Touch
        | DeviceCapability::Scroll
        | DeviceCapability::Button;
    match ei_event {
        EiEvent::SeatAdded(s) => {
            s.seat.bind_capabilities(all_capabilities);
            context.flush().map_err(|e| io::Error::new(e.kind(), e))?;
        }
        EiEvent::SeatRemoved(_) => {
            log::debug!("releasing session: {ei_event:?}");
            release_session.notify_waiters();
        }
        /* EiEvent::DeviceAdded(_) | */
        EiEvent::DeviceRemoved(_) => {
            if *RESTART_SESSION_ON_DEVICE_CHANGE {
                log::debug!("releasing session: {ei_event:?}");
                release_session.notify_waiters();
            } else {
                log::debug!("ignoring device change: {ei_event:?}");
            }
        }
        EiEvent::DevicePaused(_) | EiEvent::DeviceResumed(_) => {}
        EiEvent::DeviceStartEmulating(_) => log::debug!("START EMULATING"),
        EiEvent::DeviceStopEmulating(_) => log::debug!("STOP EMULATING"),
        EiEvent::Disconnected(d) => {
            return Err(CaptureError::Disconnected(format!("{:?}", d.reason)));
        }
        _ => {
            if let Some(pos) = current_client {
                for event in Event::from_ei_event(ei_event) {
                    event_tx
                        .send((pos, CaptureEvent::Input(event)))
                        .await
                        .expect("no channel");
                }
            }
        }
    }
    Ok(())
}

#[async_trait(?Send)]
impl LanMouseInputCapture for LibeiInputCapture {
    async fn create(&mut self, pos: Position) -> Result<(), CaptureError> {
        let _ = self
            .notify_capture
            .send(LibeiNotifyEvent::Create(pos))
            .await;
        Ok(())
    }

    async fn destroy(&mut self, pos: Position) -> Result<(), CaptureError> {
        let _ = self
            .notify_capture
            .send(LibeiNotifyEvent::Destroy(pos))
            .await;
        Ok(())
    }

    async fn release(&mut self) -> Result<(), CaptureError> {
        if let Some(token) = self.release_slot.borrow().as_ref() {
            token.cancel();
        }
        Ok(())
    }

    async fn terminate(&mut self) -> Result<(), CaptureError> {
        self.cancellation_token.cancel();
        let task = &mut self.capture_task;
        log::debug!("waiting for capture to terminate...");
        let res = if !task.is_finished() {
            task.await.expect("libei task panic")
        } else {
            Ok(())
        };
        self.terminated = true;
        log::debug!("done!");
        res
    }
}

impl Drop for LibeiInputCapture {
    fn drop(&mut self) {
        if !self.terminated {
            // Async drop is not stable yet. Cancel the task instead of
            // panicking the daemon during teardown.
            log::warn!("LibeiInputCapture dropped without being terminated");
            self.cancellation_token.cancel();
        }
    }
}

impl Stream for LibeiInputCapture {
    type Item = Result<(Position, CaptureEvent), CaptureError>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<Self::Item>> {
        match self.capture_task.poll_unpin(cx) {
            Poll::Ready(r) => match r.expect("failed to join") {
                Ok(()) => Poll::Ready(None),
                Err(e) => Poll::Ready(Some(Err(e))),
            },
            Poll::Pending => self.event_rx.poll_recv(cx).map(|e| e.map(Result::Ok)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn barrier(pos: (i32, i32, i32, i32)) -> Option<ICBarrier> {
        Some(ICBarrier::new(NonZeroU32::new(1).unwrap(), pos))
    }

    #[test]
    fn release_clamps_overshot_left_barrier() {
        let b = barrier((0, 1080, 0, 2159));
        assert_eq!(
            release_cursor_position((-6.0, 1623.0), b, Position::Left),
            (1.0, 1623.0)
        );
    }

    #[test]
    fn release_keeps_inward_left_offset_when_not_overshot() {
        let b = barrier((0, 1080, 0, 2159));
        assert_eq!(
            release_cursor_position((4.0, 1623.0), b, Position::Left),
            (5.0, 1623.0)
        );
    }

    #[test]
    fn release_clamps_nonzero_offset_left_barrier() {
        let b = barrier((1920, 0, 1920, 1079));
        assert_eq!(
            release_cursor_position((1914.0, 500.0), b, Position::Left),
            (1921.0, 500.0)
        );
    }

    #[test]
    fn release_clamps_overshot_right_barrier() {
        let b = barrier((1920, 0, 1920, 1079));
        assert_eq!(
            release_cursor_position((1926.0, 500.0), b, Position::Right),
            (1919.0, 500.0)
        );
    }

    #[test]
    fn release_clamps_overshot_top_and_bottom_barriers() {
        let top = barrier((0, 0, 1919, 0));
        assert_eq!(
            release_cursor_position((960.0, -4.0), top, Position::Top),
            (960.0, 1.0)
        );

        let bottom = barrier((0, 1080, 1919, 1080));
        assert_eq!(
            release_cursor_position((960.0, 1085.0), bottom, Position::Bottom),
            (960.0, 1079.0)
        );
    }

    #[test]
    fn release_clamps_along_barrier_span() {
        let left = barrier((0, 1080, 0, 2159));
        assert_eq!(
            release_cursor_position((-2.0, 2200.0), left, Position::Left),
            (1.0, 2159.0)
        );

        let top = barrier((0, 0, 1919, 0));
        assert_eq!(
            release_cursor_position((-10.0, -1.0), top, Position::Top),
            (0.0, 1.0)
        );
    }

    #[test]
    fn release_falls_back_when_barrier_missing() {
        assert_eq!(
            release_cursor_position((100.0, 200.0), None, Position::Left),
            (101.0, 200.0)
        );
        assert_eq!(
            release_cursor_position((100.0, 200.0), None, Position::Right),
            (99.0, 200.0)
        );
        assert_eq!(
            release_cursor_position((100.0, 200.0), None, Position::Top),
            (100.0, 201.0)
        );
        assert_eq!(
            release_cursor_position((100.0, 200.0), None, Position::Bottom),
            (100.0, 199.0)
        );
    }

    #[test]
    fn activation_action_tracks_latest_and_releases_stale_in_grace() {
        assert_eq!(activation_action(false, false), ActivationAction::Begin);
        assert_eq!(activation_action(true, false), ActivationAction::Track);
        assert_eq!(activation_action(true, true), ActivationAction::Track);
        assert_eq!(
            activation_action(false, true),
            ActivationAction::ReleaseStale
        );
    }
}
