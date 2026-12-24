# General Software Architecture

## Safety defaults

Clipboard sync is always on in basic mode: it starts with Lan Mouse and
`lan-mouse start`, needs no confirmation, and old `config.toml` values such as
`clipboard = false` are ignored. All other optional multi-PC features are off
by default: files, window handoff, messages, phone page, Transfer mode and
Game mode. Old `true` values in `config.toml` are ignored; only Transfer mode
for this session turns extras on. They turn on only for the current session after explicit confirmation: tap F1
to open Options, click Transfer mode and confirm **Turn on window handoff**, click
**Risky features: OFF** in Command Center and confirm **Turn on risky features**
(Cancel is the default), or run `lan-mouse extras on --confirm`. While on, the
Command Center button reads **Risky features: ON** and turns them off. Plain
`extras on` and `extras toggle` refuse without `--confirm`; no key press, edge
touch, hover or stray click can enable handoff. The runtime flag lives in `$XDG_RUNTIME_DIR/lan-mouse-extras`
and the confirmation record in `lan-mouse-extras-by` (user and source); both
are cleared on logout, idle shutdown and `lan-mouse start`. The panel shows
`Window handoff: ON` when on, and the log names who turned it on. A fresh
install has nothing on, nothing extra starts at login, and reconnect never
resumes extras or Game mode.

Linux starts mouse sharing at graphical login: `lan-mouse.service` is enabled
by a symlink in `graphical-session.target.wants` and uses `Restart=on-failure`
with a 2 s delay, so a crash recovers by itself while an idle shutdown stays
off until the next login or until the user clicks **Start Lan Mouse**. The handoff unit has no install target and never starts at login;
it starts only while Transfer mode is on for this session. Windows does not start
at login: no Run-key entry and no Startup shortcut. `lan-mouse handoff ensure`
starts the mouse daemon, creates or refreshes the clickable **Start Lan Mouse**
launcher (Linux desktop entry; Windows Desktop and Start Menu shortcut), keeps
Linux login start enabled, and only starts the handoff service/daemon when
Transfer mode is on for this session.

Super+Alt+L toggles the mouse lock (Game mode): edge crossings and incoming
control are refused while it is on. `lan-mouse game toggle` does the same, and
`lan-mouse keys` lists it. F4 is not used at all, so it cannot be confused
with Alt+F4; F3 stays free for the Legion.

Super+Alt+F1/F2/F3 are the quick switch chords: one PC per key, not a cycle.
By default F1 = pon (the ASUS, 10.0.0.184), F2 = chicken (the 11400 PC) and
F3 = stephen (the Legion, 10.0.0.168). `switch_keys` in `config.toml` maps
each key to a peer nickname, hostname or IP; a local hostname/nickname (or
`this`) means "come back here". Pressing the key for the PC you are on gives
the mouse back to that PC and drops any other PC that currently controls it.
The Windows keyboard hook handles the same F1/F2/F3 chords and the
Super+Alt+L lock chord. `lan-mouse switch --key f1|f2|f3` uses the same slots,
`lan-mouse switch --to <peer>` targets one PC by hostname or IP, and plain
`lan-mouse switch` cycles through connected PCs (or comes back here while
controlling one). A switch moves the mouse at once to the position where the
cursor was last left on that PC, and releasing control before starting the next
PC lets the old return barrier go away. On Linux the Hyprland bindings call
`lan-mouse switch --key f1|f2|f3`; while input is captured, the capture task
catches the chord itself because Hyprland shortcuts are inhibited. On Windows
the keyboard hook catches F1/F2/F3 before capture, and ignores injected keys
from the other PC. Game mode, an unknown PC, an inactive PC or a disconnected
PC refuses the switch with a short note, a log line and exit status 1. The
daemon logs and shows a short note with the PC name.

F1 works on both PCs while the mouse daemon runs. On Linux the Hyprland
binding calls `lan-mouse hotkey f1 down|up`. On Windows the mouse daemon
registers a listener with the input-capture keyboard hook, before input is
forwarded to another PC; physical F1 events are kept local (injected events
from the other PC are ignored). Tap F1 to open the Options panel (`lan-mouse
options`: GTK on Linux, a native message dialog on Windows). There is no hold
gesture for Options or Transfer mode; a quick tap always works. Options
toggles Game mode and Transfer mode (the session extras flag for files, window
handoff, messages and the phone page; changing it starts/stops the handoff
daemon on Windows or the handoff service on Linux and restarts the mouse daemon
so file, message and phone sharing match; clipboard sync is always on),
edits the drag process JPEG quality and FPS in `handoff.toml` (clamped 20-98
and 1-60, restarting the handoff service if it runs) and links to Advanced
settings, the key sheet and Command Center. Holding F1 during a window drag
marks an F1 + drag gesture: releasing F1 afterwards does not open Options, and
the handoff watcher still sees F1 as held.

When no peer answers for `idle_shutdown_minutes` (default 5; 0 disables it),
the mouse daemon exits and the handoff watcher exits (and on Windows stops the
mouse daemon). The older `idle_shutdown_hours` setting is still read when
`idle_shutdown_minutes` is absent. On Linux, `lan-mouse-wake.timer` runs
`lan-mouse wake` every 30 s: while the mouse service is stopped, it pings the
configured peer PCs and starts `lan-mouse.service` when one answers, so Lan
Mouse stays off while the other PC is off. On SIGTERM (systemd stop or restart)
the daemon runs the same cleanup as Ctrl+C: it drops any active capture, sends
key releases and `Leave` to the peer, and clears the capture marker.
`lan-mouse daemon` checks connected clients and incoming connections every
30 s; the handoff watcher checks the peer offer port and mouse TCP port every
30 s.

Window handoff requires F1 to be held while an allowed window is moved to the
facing edge, and extras/handoff to be allowed. The sender probes the peer
offer port before moving a window, accepts a viewer for 15 s, and restores
after 15 s if a viewer drops. On Linux the source window is moved to a private
headless output while handed off and returns afterwards. On Windows the source
window now always stays visible and is only mirrored. Windows does not send
windows from its drag watcher; only an explicit `handoff send --window|--address`
call sends a window.

## Peer Address and Connection Recovery

Activating a client starts its outgoing connection without waiting for captured
input or capture authorization. The service and capture task share a control
handle: activation and send fallback both ensure the same per-client worker.
That worker owns the connection, heartbeat, and recovery lifecycle.

```mermaid
flowchart LR
    Activate --> Worker["One worker per client"]
    SendFallback["Send fallback"] --> Worker
    Worker --> Resolve
    Resolve --> Connect
    Connect -->|failure| Backoff
    Backoff --> Resolve
    Connect -->|success| Connected
    Connected -->|transport lost| Backoff
```

Before every attempt, hostname clients use the existing asynchronous resolver.
The resolver uses the operating system's name-service stack, including supported
Bonjour/Avahi `.local` names. Fresh results replace cached DNS addresses; explicit
fixed IPs remain additional candidates. Configure a resolvable hostname and leave
fixed IPs empty when the peer's address is dynamic. A fixed IP alone cannot
discover its replacement.

Retries continue without further input, starting at one second and doubling to a
maximum of thirty seconds. A responding connection resets the delay only after
it has stayed up for 10 seconds and answered a ping, so a flapping peer is not
reconnected every second. A link is kept for 5 seconds without a heartbeat
answer before it is dropped, and input control is released after 5 seconds of
peer silence.
`Pong(false)` means the peer's emulation is disabled, not that its transport
should be reconnected. Input that could not be sent is not queued for replay.

Preconnection reduces first-crossing delays; it does not guarantee the peer is
ready. Sends can still fail while connection setup is pending or remote input
emulation is disabled. Establishing a connection does not send an `Enter` or
pointer event and does not take control of the peer.

Endpoint edits restart pending work. Deactivation, deletion, and daemon shutdown
cancel it. Late DNS results and cleanup from an old connection cannot overwrite
an edited or replacement client. EOF stops both receive paths without replaying
the previous frame. Existing protocol and certificate-authorization behavior
are unchanged. Network recovery does not grant or restore portal permissions.

## Events

Each instance of lan-mouse can emit and receive events, where
an event is either a mouse or keyboard event for now.

The general Architecture is shown in the following flow chart:
```mermaid
graph TD
    A[Wayland Backend] -->|WaylandEvent| D{Input}
    B[X11 Backend] -->|X11Event| D{Input}
    C[Windows Backend] -->|WindowsEvent| D{Input}
    D -->|Abstract Event| E[Emitter]
    E -->|Udp Event| F[Receiver]
    F -->|Abstract Event| G{Dispatcher}
    G -->|Wayland Event| H[Wayland Backend]
    G -->|X11 Event| I[X11 Backend]
    G -->|Windows Event| J[Windows Backend]
```

### Input
The input component is responsible for translating inputs from a given backend
to a standardized format and passing them to the event emitter.

### Emitter
The event emitter serializes events and sends them over the network
to the correct client.

### Receiver
The receiver receives events over the network and deserializes them into
the standardized event format.

### Dispatcher
The dispatcher component takes events from the event receiver and passes them
to the correct backend corresponding to the type of client.


## Requests

// TODO this currently works differently

Aside from events, requests can be sent via a simple protocol.
For this, a simple tcp server is listening on the same port as the udp
event receiver and accepts requests for connecting to a device or to
request the keymap of a device.

```mermaid
sequenceDiagram
    Alice->>+Bob: Request Connection (secret)
    Bob-->>-Alice: Ack (Keyboard Layout)
```

## Problems
The general Idea is to have a bidirectional connection by default, meaning
any connected device can not only receive events but also send events back.

This way when connecting e.g. a PC to a Laptop, either device can be used
to control the other.

It needs to be ensured, that whenever a device is controlled the controlled
device does not transmit the events back to the original sender.
Otherwise events are multiplied and either one of the instances crashes.

To keep the implementation of input backends simple this needs to be handled
on the server level.

## Device State - Active and Inactive
To solve this problem, each device can be in exactly two states:

Either events are sent or received.

This ensures that
- a) Events can never result in a feedback loop.
- b) As soon as a virtual input enters another client, lan-mouse will stop receiving events,
which ensures clients can only be controlled directly and not indirectly through other clients.

