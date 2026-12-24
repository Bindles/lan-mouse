# Flock door — one shared layer for asus, legion, chicken

Lan Mouse is the flock's lowest layer. Every PC has a name, and any PC can
send a small plain command to a named PC and get the answer back over the
existing encrypted Lan Mouse link. No Freebuff Desktop, no AI chat, no extra
LAN port and no extra pairing are needed: the daemon answers by itself.

## Names

| Name      | PC                         | Lan Mouse peer name          |
|-----------|----------------------------|------------------------------|
| `asus`    | ASUS-TUF-Z790 (this PC)    | `ASUS-TUF-Z790`              |
| `legion`  | 11400 / Legion PC          | `LegionPC`                   |
| `chicken` | Alienware Aurora R13 Linux | `bindles-alienware-aurorar13`|

The name and peer map live in `config.toml` next to the standard Lan Mouse
config:

```toml
[door]
name = "asus"        # this PC's layer name
port = 4250          # optional local door port (default 4250)

[door.peers]
legion = "LegionPC"
chicken = "bindles-alienware-aurorar13"
```

Without this section the name comes from the hostname (`asus`, `legion` or
`chicken`) and the table above is used. A peer value can be the other PC's
Lan Mouse hostname, its IP address or its fingerprint.

## Commands from a shell

```
lan-mouse door asus ping          # -> pong
lan-mouse door asus name          # -> asus
lan-mouse door asus load          # -> cpu 7% (24 cores)
lan-mouse door chicken ping       # -> pong (over the LAN, paired PC)
lan-mouse door asus ping --json   # one JSON line
lan-mouse door chicken ping --timeout 8
```

`--json` prints one line:

```json
{"v":1,"id":"14176-1797...","ok":true,"from":"chicken","to":"asus","cmd":"ping","answer":"pong","time_ms":3}
```

Errors exit with code 1 and print a clear message (`timeout: no answer from
chicken`, `unknown command ...`).

## Commands for other programs (BuffDeck, flock box, listeners)

The daemon listens on loopback only: `127.0.0.1:4250`. Send one JSON line,
read one JSON line back, close.

Request (client -> `127.0.0.1:4250`):

```json
{"to":"chicken","cmd":"ping","arg":"","timeout_ms":5000}
```

Only `to` and `cmd` are required. `id` is optional (one is generated).
`timeout_ms` defaults to 5000 (max 30000).

Answer (daemon -> client):

```json
{"v":1,"id":"...","ok":true,"from":"chicken","to":"asus","cmd":"ping","answer":"pong","time_ms":3}
```

On failure: `"ok":false` and `"error":"..."`. Unknown commands, a missing
peer or a timeout all answer with one error line; the door never runs a shell.

Plain commands:

- `ping` -> `pong`
- `name` -> the answering PC's layer name
- `load` -> `cpu <percent>% (<cores> cores)` (sampled over 120 ms)

## Over the LAN wire

The door reuses Lan Mouse's existing encrypted TCP 4242 data link (the same
TLS link used for clipboard syncing). It uses two reserved message topics
and is handled before the optional Transfer-mode messages gate, so it works
with messages/transfer mode OFF:

Request topic `flock.cmd`:

```json
{"v":1,"id":"<id>","from":"asus","to":"chicken","cmd":"ping","arg":""}
```

Reply topic `flock.reply`:

```json
{"v":1,"id":"<id>","from":"chicken","to":"asus","ok":true,"answer":"pong","time_ms":1}
```

A PC answers a `flock.cmd` only when `to` equals its own layer name; it sends
the `flock.reply` back over the same link. Any PC may send; any linked PC may
answer. Requests for other names are ignored. Self commands (`to` == own
name) are answered locally and never touch the network.

## Input sharing stays OFF by default

Keyboard and mouse control between PCs is a separate switch:
`input-sharing` next to `config.toml` (missing = OFF).

```
lan-mouse input status   # shows OFF/ON
lan-mouse input off      # stays on this PC; restarts daemon with dummy input backends
lan-mouse input on       # turns keyboard/mouse sharing on (same as `lan-mouse start`)
```

While OFF the daemon forces dummy capture and emulation backends, rejects
incoming Enter events, and does not install the Windows F1 key listener.
Clipboard sync and the command door keep running. `lan-mouse start` (the
Start Lan Mouse launcher) is the normal way to turn input ON; `lan-mouse
input off` returns to OFF.

## Boot start (hidden, no admin)

On Windows the Startup folder runs `wscript.exe "C:\Apps\Lan Mouse\Flock Layer.vbs"`,
which runs `Flock Layer.exe --config <config> layer-watch` hidden (no console).
`Flock Layer.exe` is a copy of `lan-mouse.exe` with its own name, so input
on/off restarts of `lan-mouse.exe` do not stop the watcher. `layer-watch`
checks the local IPC every 5 s and starts the daemon with `CREATE_NO_WINDOW`
if it is down. Nothing needs an admin prompt. On Linux the existing
`lan-mouse.service` user unit starts the daemon at login.

Status: `lan-mouse status --json` includes `"input_sharing": false` and
`"door": {"name":"asus","port":4250}`.
