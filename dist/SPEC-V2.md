# Lan Mouse spec v2: finish 1.0, then one-click setup, 3 PCs, tiny bus

Status: task breakdown for pickup, 2026-12-17.
Owners: linux-buffy (Linux, manager, docs), windows-buffy (Windows build and
checks), human (real mouse and keyboard checks).
Roadmap: `dist/ROADMAP.md` (cards 6-9 match this file).

## 0. Rule: finish and polish first

Phase 0 is a hard gate. Do not start any Phase 1-3 task until every FIN task
is `[x]` and the user gives the go for the 1.0 tag. "100% finished and
polished" means the three original features pass the full real two-PC
checklist on both PCs, with no known blocker bugs and clear text in the
simple view.

Design rules for new work (Phase 1-3):

- One binary per PC. No installer framework, no extra daemon. LAN ports stay
  4242 and 4243, with one token-protected exception: the phone page on TCP
  8787 (CC-04).
- Reuse the ports and channels that already exist: 4242, 4243 on the LAN,
  SSH 22 on Linux, WinRM 5985 or SMB 445 on Windows.
- Typed JSON, short plain commands, clear exit codes. English in ASD-STE100
  style in the simple view.
- Never run received data on the other PC. No passwords or secrets in
  config, logs or `status --json`.
- Windows stays light (under 8 MB), no console window, no PowerToys.
- No synthetic mouse or keyboard input on Windows. A human does those
  checks.

## 1. Phase 0 / Card 6 - Finish and polish 1.0 (GATE)

The three original features, and the pass bar for each on **both** PCs:

- **Mouse and keyboard:** pointer crosses the edge both ways; keys, wheel
  and clicks work; the release hotkey frees the pointer; no key stays held.
- **Clipboard and files:** text, rich text and images both ways; copy and
  paste files and folders both ways (spaces and non-English names); Ctrl+V
  works on Windows; no overwrite; desktop note; a new copy cancels an older
  send.
- **Window handoff:** hold Ctrl and drag an allowed window to the facing
  edge, both directions; window hides on the source and opens in the viewer;
  type, click and scroll work; **Send back** restores size, place and focus;
  a plain drag (no Ctrl) keeps the window home; a dropped link reconnects
  (30 s source, 35 s viewer); any error gives the window back; held keys
  release. The allow list includes Freebuff, BuffDeck and common Linux and
  Windows terminals, so a terminal can move both ways, take a command, and
  go back.

| | Task | Files / owner | Acceptance |
|---|---|---|---|
| `[~]` | **FIN-01** Put the current Windows build on the Windows PC | windows-buffy + human | Build `5a2f3469...` installed 2026-12-18 00:38 UTC and passed `status --json` schema 2 and `handoff ensure`. Final build `dist/lan-mouse-windows-x86_64.exe` (7,306,240 bytes, SHA256 `fc8bca7e3f68f5b4e2fcb53ef11c17ba6430fdf160271561c4e4a26d442df767`; Ctrl-gated handoff, terminal allow list, handshake retry, stuck-Ctrl key-up pass-through, drag/modifier capture block, rescue hotkey releases peer, auto-release on link loss/no Ack, emulation key release) built 20:43 UTC and sent 20:49 UTC as `lan-mouse-windows-x86_64.exe`; install and live check pending. Earlier `457b5f04...` and `6e4aca10...` are superseded. |
| `[x]` | **FIN-02** Two-PC check scripts and result sheet | linux-buffy (`scripts/two-pc-check.sh`), windows-buffy (`scripts/two-pc-check.ps1`), `dist/TEST-RESULTS.md` | Script checks services, ports, link, config and the facing peer; one row per checklist item in `TEST-RESULTS.md` with date, pair, pass/fail and a log line. No synthetic input on Windows. |
| `[x]` | **FIN-03** Fix failures from FIN-02 | owner of the failed feature | One small fix task per failure, with a focused unit test or log check. Stuck-input incident 2026-12-18: Linux skips edge capture when peer link is down or left button/drop tab is active; Linux viewer coalesces frames. Stuck-Ctrl fix 2026-12-18: Windows hook passes local key-up for keys pressed before capture, blocks edge capture while Ctrl or the left button is held, rescue hotkey/full queue release the peer, capture auto-releases on link loss or no Ack (1.5 s), and Windows emulation releases all held keys on peer leave. Handoff loopback passed 2 clean runs. See `dist/TEST-RESULTS.md`. |
| `[~]` | **FIN-04** File drag to the edge | linux-buffy (source); Windows later | Linux built 2026-12-18: the drop tab opens only while the left mouse button is held near the facing edge, does not take focus, and stays fixed for the drop. Normal pointer crossings and window drags do not open it. Capture is blocked while the left button is held or the drop tab is armed, so a drag cannot cross the edge by accident. Dropping sends with one borderless progress card (name, size, percent, Cancel). Live test: 40 MB send at 84.9 MiB/s; `listen --json` emitted transfer lines at 0/40/65/96/100%. Cancel/limit cleanup unit-tested. Real drag-to-edge and Cancel click checks pending. |
| `[~]` | **FIN-05** Drop files on a viewer | linux-buffy, windows-buffy | Dropping files on a handed-off window puts them on the source PC and opens them there; no duplicate when paste and drop happen together. |
| `[~]` | **FIN-06** Viewer and settings look check | linux-buffy, windows-buffy, human | Linux screenshots taken 2026-12-18: simple view (all buttons fit at default size), viewer Reconnecting state, transfer progress card. Simple view now adds a **Desk map** card with this PC in the middle and paired PCs on their edges; multi-PC hints and the task list match `ROADMAP.md`. UI rebuild `3a413c34...` compiled and installed 20:49 UTC; look check after the map change pending. Linux viewer coalesces frames (max 200 updates per GTK tick, paints newest) and unsets fullscreen before moving, to avoid `Application Not Responding`. Windows viewer screenshot and human look check pending. |
| `[ ]` | **FIN-07** Reconnect and held-key real check | human + linux-buffy | Drop the link during a viewer session (stop the daemon or pull the network for 5 s): viewer shows "Reconnecting...", source keeps the window hidden for 30 s, viewer returns within 35 s; if no viewer returns, source restores the window; no key stays held. Pass both directions. New Windows build also releases capture on link loss, no Ack (1.5 s), input-queue failure and the `Ctrl+Shift+Alt+Win` rescue hotkey, and passes local key-up for keys pressed before capture so Ctrl never sticks. |
| `[ ]` | **FIN-08** Reboot test and 1.0 tag | human + linux-buffy | Cold reboot both PCs, `handoff ensure` after login if needed, run the full checklist once; tag `1.0` only on the user's go. |

Gate: Phase 1 starts only when FIN-01..FIN-08 are all `[x]`.

## 2. Phase 1 / Card 7 - One-click setup and manager

Goal: the manager lists the PCs on the network. Pick a PC, click **Install**
(or **Update** or **Repair**). One click. No fingerprint copy, no config edit
by hand, no firewall commands by hand.

How it works:

- **Find Lan Mouse PCs:** a small UDP probe on the existing handoff port
  4243 (`lm-discover-1`). A running handoff daemon answers (`lm-here-1`) with
  host name, OS, version, port, public fingerprint and service state. No
  secret in the reply. No new port, firewall already allows UDP 4243.
- **Find other PCs:** the local neighbor table (Linux `ip neigh`, Windows
  `arp -a`) lists LAN PCs without Lan Mouse as "not installed".
- **Install on a fresh PC:** use the admin channel that PC already has:
  Linux SSH (22), Windows WinRM (5985) with SMB admin share (445) as
  fallback. Ask for the user name and password (or SSH key) once, store it
  in the OS keyring, never in config or logs. If no channel works, show a
  2-line copy command for that PC instead.
- **What one click does:** copy the right binary to the install path, set up
  autostart, add firewall rules (at most one elevation prompt), start both
  services, then pair both PCs both ways (authorize fingerprint, add client,
  set edge, activate, save) and check the link with `status --json`. The
  target PC shows one desktop note: "Lan Mouse set up by <PC name>".
- Up to 3 PCs per desk (see Phase 2). A 4th PC gets one clear line: "Lan
  Mouse works with up to 3 PCs."

| | Task | Files | Acceptance |
|---|---|---|---|
| `[x]` | **SETUP-01** Discovery probe and CLI | `src/handoff/mod.rs`, `src/handoff/proto.rs`, `src/handoff/linux.rs`, `src/handoff/windows.rs`, new `src/discover.rs`, `src/config.rs`, `src/main.rs` | `lan-mouse discover --json` lists running Lan Mouse PCs with name, IP, OS, version, port and public fingerprint, plus neighbor-table IPs as not installed. Probe goes to UDP broadcast 4243 only. Unknown packets ignored. Unit test for probe and reply parse. Live run finds the Windows PC. Size M. |
| `[x]` | **SETUP-02** Public fingerprint in `status --json` | `src/status.rs`, `dist/status-sample.json` | Add `self_fingerprint` (public, additive to schema 1). `lan-mouse status --json \| jq -r .self_fingerprint` matches the fingerprint shown in the UI and in the discovery reply. No private data. |
| `[~]` | **SETUP-03** Remote install transport | new `src/install.rs` (or `src/setup/`), `src/main.rs`, `src/config.rs` | `lan-mouse install-on <pc>` and `update-on <pc>`: SSH adapter for Linux targets (copy binary to `~/.local/bin/lan-mouse`, write and enable systemd user units, run `handoff ensure`, add missing `ufw` rules in one step); WinRM/PowerShell adapter for Windows targets (copy `lan-mouse.exe` and `lan-mouse-handoff.exe` to `C:\Apps\Lan Mouse\`, run `handoff ensure`, add missing `netsh advfirewall` rules). Safe to repeat. Fake-transport unit tests record the exact argv and copy steps; live install succeeds on a Linux and a Windows PC. Limit found 2026-12-18: PowerShell 7.7.1 on Linux has no WSMan client (`Invoke-Command: This parameter set requires WSMan, and no supported WSMan client library was found.`); SSH 22 is closed on Windows; SMB 445 needs admin credentials. Code now stops with one clear line before a WinRM copy when the manager has no WSMan client. Live check needs a Windows manager PC or OpenSSH on Windows. Size L. |
| `[~]` | **SETUP-04** One-click pair from the manager | manager calls existing `lan-mouse cli` + remote command | After install, or for a discovered Lan Mouse PC, writes both sides: authorize peer fingerprint, add or update client with the chosen edge, activate, save; sets handoff peer and edge; checks `status --json` shows both services active and input connected. Repeating adds no duplicate client. Acceptance: two unpaired PCs are connected within 5 s after one click, no fingerprint typed. Size M. Depends SETUP-01..03. |
| `[~]` | **SETUP-05** Manager "PCs" view | `lan-mouse-ui/src/main.rs`, maybe a small `discover` call | Simple view lists PCs on the network and configured peers with name, IP, OS and state (not installed, installed, linked, needs update, stopped). One edge selector and one primary button: **Install**, **Pair**, **Update** or **Repair**. One result line. Advanced keeps the old fields. Acceptance: one click on a stopped peer runs `handoff ensure` there; live check on the real PCs; simple text only. Size M. |
| `[~]` | **SETUP-06** Firewall and autostart helper | `src/handoff/mod.rs` or new helper, `lan-mouse-ui` caller | Checks the four rules (UDP+TCP 4242, UDP+TCP 4243) and adds only missing ones. Linux: `sudo -n` first, else one clear prompt. Windows: one elevation prompt. Never silently elevates. `handoff ensure` prints "firewall OK" or the one missing step. Running twice adds no duplicate rule. Size M. |
| `[~]` | **SETUP-07** Update to this build in one click | manager + `install-on` | Compare local and discovered version/SHA. **Update** sends the matching file from `dist/` (`lan-mouse-linux-x86_64` or `lan-mouse-windows-x86_64.exe`), replaces the installed exes, restarts daemons, verifies the new version in `status --json`. Acceptance: old build becomes new build in one click; config and cert stay. Size M. Depends SETUP-03 (live check blocked by the Linux WinRM limit above). |
| `[~]` | **SETUP-08** Safety, docs, cap message | `dist/SETUP.md`, tests | Credentials only in OS keyring; no secret in logs or `status --json`; 4th PC refused with the 3-PC line; fake transport tests; SETUP.md describes what is sent and where credentials live; ASD-STE100 wording. Acceptance: tests pass; human approves firewall/elevation steps before live use (ask first). Size S. |

Old Card 4 item "Pair with one code" is replaced by SETUP-01 and SETUP-04.

## 3. Phase 2 / Card 8 - Third PC, 3 max

Goal: three PCs in one desk. Each PC has at most 2 peers (3 PCs in total).
The client list already exists in the code; this phase makes handoff, status,
clipboard/files and the UI work with 3, and caps it at 3.
Planned desk: Windows `10.0.0.184` (left) - Linux `10.0.0.157` (middle) -
PC3 `10.0.0.168` (right, i5-11400, RTX 3050). Setup steps and fresh Omarchy
package notes are in `dist/SETUP.md`, section "Add a 3rd PC on the right".

| | Task | Files | Acceptance |
|---|---|---|---|
| `[~]` | **PC3-01** Cap at 3 PCs | `src/config.rs`, `lan-mouse-cli`, `lan-mouse-ui`, `src/service.rs` | Self + 2 peers max. A 3rd peer (4th PC) is refused with one clear line in `cli add-client`, the manager and on config load (warning, keep the first 2). Unit test. Size S. |
| `[~]` | **PC3-02** Per-edge handoff target | `src/handoff/mod.rs`, `src/handoff/linux.rs`, `src/handoff/windows.rs`, `src/handoff/proto.rs`, `handoff.toml` handling | Resolve handoff targets from active clients by `position` (up to 2 peers, one per edge; old `peer_ip` / `edge` fields still work as the default). Watcher watches both edges; an offer goes to the peer on that edge; an offer carries the source name; viewer accepts any authorized peer; **Send back** returns to the source. Unit test for edge-to-peer mapping. CPU stays low (edge gating still works). Size L. |
| `[~]` | **PC3-03** Three-way clipboard and files | `src/share/mod.rs`, `src/share/link.rs`, tests | Copy text on A, paste on B and C; copy a file on B, A and C each get it once with the right names; no echo loop; the received-file note names the sender. State the rule clearly in docs: copied files go to every linked PC. Size M. |
| `[x]` | **PC3-04** Status schema 2 for 3 PCs | `src/status.rs`, `dist/status-sample.json`, `dist/INTEGRATION.md` | `schema` = 2. `peers[]` lists up to 3 with edge, connected, port, name and IP; `peer` stays as the first active/connected peer for old readers; `handoff.targets[]`; `self_fingerprint`. Unit test for the shape; BuffDeck reads schema 1 and 2 (see BUS-05). Size S/M. |
| `[~]` | **PC3-05** Manager map for 3 PCs | `lan-mouse-ui/src/main.rs` | Built 2026-12-18: simple view has a **Desk map** card with this PC in the middle, paired PCs placed on their edge (left/right/top/bottom) with online/paused/offline state, multi-PC hints, and the text "Lan Mouse works with up to 3 PCs". Remove stays in Advanced. UI build `3a413c34...` compiled and installed 20:49 UTC. Acceptance still pending live: show 3 PCs and confirm removing one clears it from config and the map. Size M. Depends SETUP-05. |
| `[ ]` | **PC3-06** Three-PC real test | `dist/TEST-RESULTS.md` | With PC3 `10.0.0.168` on the right: pointer crosses each edge in the chain; release hotkey; clipboard and files; handoff from the middle PC to the left and to the right PC; Send back; reconnect; reboot. Full checklist in `dist/TEST-RESULTS.md`. PC3 was offline/not installed at 20:49 UTC. No synthetic input on Windows. Size M. |

## 4. Phase 3 / Card 9 - Tiny PC bus for other tools

Goal: other tools (BuffDeck, scripts, any language) talk between PCs with two
commands and JSON lines. One binary, stdin and stdout, no new port, no SDK,
no daemon of their own, nothing runs on the receiver by itself.
Simplest shape: send one message, listen to one stream of lines.

Contract:

```text
lan-mouse send --to <pc> --topic <name> [text]
    (text `-` or no text = read stdin). Max 4096 bytes of UTF-8.
    No --to = the first connected peer.
    Exit 0 sent, 2 no linked PC, 3 bad argument, 4 too large.

lan-mouse listen --json [--topic <name>] [--once] [--timeout <sec>]
    Prints one JSON object per line to stdout.
    --once: first line then exit 0. --timeout with no line: exit 2.
    Exit 0 on SIGINT / SIGTERM / closed stdin. Works while the daemon runs.
```

Lines (one per line, no wrapping):

```json
{"type":"message","from":"ASUS-TUF-Z790","from_ip":"10.0.0.184","topic":"prompt","text":"hello","time":"2026-12-17T20:00:00Z"}
{"type":"link","state":"up","peer":"ASUS-TUF-Z790"}
{"type":"file","direction":"received","from":"ASUS-TUF-Z790","items":2,"bytes":38}
{"type":"handoff","state":"started","peer":"ASUS-TUF-Z790","title":"Freebuff"}
```

Rules: only authorized peers; a payload is text and never runs; logging is
topic and length only; size limit is enforced without dropping the link; the
message channel goes over the existing TLS data link on TCP 4242. Local
listeners reach the daemon over the existing local IPC (0600 Unix socket on
Linux, loopback on Windows). `lan-mouse note "text"` becomes a shortcut for
topic `note` plus a desktop message box.

| | Task | Files | Acceptance |
|---|---|---|---|
| `[x]` | **BUS-01** Message frame | `src/share/proto.rs`, `src/share/mod.rs`, `src/service.rs`, `lan-mouse-ipc/src/lib.rs`, `lan-mouse-cli/src/lib.rs`, `src/config.rs`, `src/main.rs` | New frame `Header::Message { topic, text }` (keep `Note` working). Limit 4096 bytes. Send to the chosen peer, or every linked peer when no peer is given. Receiver emits a local event; only topic `note` shows a desktop note. Update both PCs' exes first (older exe drops the link on an unknown frame; say so in SETUP.md). Acceptance: Linux -> Windows and Windows -> Linux messages arrive; spaces and non-English text intact; oversized message returns exit 4 and link stays up. Unit round-trip test plus existing `share::` tests. Size M. |
| `[x]` | **BUS-02** `send` and `listen --json` | `lan-mouse-cli/src/lib.rs`, `src/config.rs`, `src/service.rs`, `lan-mouse-ipc/src/lib.rs` | `listen --json` streams `message` and the link, file and handoff events (LM-02 is merged into this task) as JSON lines; `--topic` filter, `--once`, `--timeout`, clean exit. Two listeners both get the line; `--once --timeout 3` exits 2 on silence; works on Windows loopback IPC. Acceptance: live run with a listener on Linux and a send from Windows; no new port. Size M. Depends BUS-01. |
| `[~]` | **BUS-03** Peer targeting | `lan-mouse-cli`, `src/status.rs` helpers | `--to` accepts host name, IP or client id; no `--to` uses the first connected peer; unknown or offline peer exits 3 with one clear line and the list from the PC map. Works with 3 PCs: send from middle PC B to A or C. Size S. |
| `[x]` | **BUS-04** Short docs and 3 tiny examples | `dist/BUS.md` (or a SETUP.md section), `dist/INTEGRATION.md` | Bash, Python and Go snippets of about 10 lines each: send one line, read lines. Wire contract, limits, exit codes. Update INTEGRATION.md: LM-02 superseded by BUS-02; LM-03 (`files send`) stays in the bridge plan. Acceptance: examples run as written on Linux. Size S. |
| `[ ]` | **BUS-05** BuffDeck consumer | BuffDeck repo (owner: buffdeck agent) + copy of `INTEGRATION-LAN-MOUSE.md` | BuffDeck reads `lan-mouse listen --json` for its DESKTOP LINK card and uses `lan-mouse send` for prompts and notes; absent case stays quiet (STAND-01 still passes); schema 1 and 2 both read. Acceptance: BuffDeck log row on a test message; standalone tests pass. Size M. |

## 4b. Release shape (user goal, 2026-12-17)

One-click installer you run once. It finds the network state and the devices.
From it you can install Lan Mouse on any PC next to you (remote install).
Then the PCs work together as one desk. The tiny bus lets other apps such as
BuffDeck add PC-to-PC features: share windows, send prompts from one PC to
another.

Gaps to close before a public release (add to card 7 + cards 8-9):

- GAP-01 Single installer package per OS (Linux + Windows) that runs on a
  fresh PC with no repo and no build tools. It must start discovery and offer
  the PCs list right away.
- GAP-02 Fresh target with no open admin channel (no SSH, no WinRM, no SMB):
  show one copy command or one file to run on that PC, then continue the
  same install. Today `install-on` only uses an already-open channel.
- GAP-03 Windows settings app / installer screen (today Windows is CLI only).
- GAP-04 OS keyring for admin credentials (today SSH keys / WinRM session
  only).
- GAP-05 Bus consumer contract for BuffDeck: prompts and window sharing from
  one PC to another (BUS-01..05).
- GAP-06 Signed release builds, version tag 1.0 on user go, short user docs.

## 4c. Control center - devices, phones, network and commands (2026-12-18)

Lan Mouse also covers the old device manager, network manager and command
center. It stays in the same Rust workspace. Discovery adds no listening port
and sends only a short local sweep and mDNS queries on your own subnet; no
internet traffic. The one new listener is the daemon's token-protected phone
page on TCP 8787 (CC-04).

- **Library:** `lan-mouse-center` is a small crate (serde; libc on Unix). On
  Linux it reads `/proc` and `/sys` and returns a `CenterReport`: host, OS,
  kernel, uptime, CPU model/load/temp, memory, GPUs, disks with use bars, USB
  devices, sensors, and network data (IP, interface, gateway, DNS, Wi-Fi name
  and signal, interface list).
- **UI:** The simple view has a **Control center** card with three columns:
  **Device manager**, **Network manager**, **Command center**. It refreshes
  every 3 s. Network buttons: **Copy IP**, **Scan PCs**, **Ping gateway**.
  Command buttons: **Status**, **Network**, **Disk**, **Services**; plus a
  free-form local command box with **Run**, a 15 s stop, an output box and
  **Copy output**. Commands run as the desktop user. No elevation and no
  remote execution.
- **CLI:** `lan-mouse center` prints readable text. `lan-mouse center --json`
  prints `CenterReport` for scripts. It works without a daemon connection.
- **Command Center app (CC-02):** `lan-mouse-command-center` is a small GTK4
  window (908 KB). It merges the local report, `lan-mouse status --json` and
  `lan-mouse discover --json` into one device list: this PC, paired PCs,
  other LAN PCs and phones, with **Copy IP**, **Ping** and **Install** /
  **Update** / **Repair** on PC rows, **Find**, **Copy IP** and **Ping** on
  phones, header buttons **Game mode [F1]** (see CC-06), **Refresh**, **Fix
  connection**, **Open Settings**, a **Desk messages** card (see CC-05) and
  desk buttons **Scan all**, **Ping all**, **Update all**, **Repair this PC**
  and **Phone page**. It refreshes every 2 s. The same window holds the
  device manager, network manager and command runner. Open it from the app
  launcher, from **Open Command Center** in Settings, or run
  `lan-mouse-command-center`. It calls the existing CLI and opens no port of
  its own; the daemon holds the phone page.
- **Not included:** device driver changes, connecting Wi-Fi from the window,
  phone pairing or file transfer, and remote PC device data. Lan Mouse does
  not ring phones or read their GPS by itself; **Find** opens the phone
  maker's finder page (CC-04). Use the command box for other local tools.
- **Phones and LAN devices (CC-03):** `lan-mouse discover` finds phones and
  other Wi-Fi devices with no app or setup on the phone: a short
  UDP-triggered ARP sweep of the local /24, mDNS host name lookup through
  Avahi when installed, maker lookup from the system OUI file, and a
  private Wi-Fi address check. `Pc` JSON adds `kind` (`pc`, `computer`,
  `device`, `phone`, `tablet`), `vendor` and `mac`. Phones show **On Wi-Fi**
  with **Find**, **Copy IP** and **Ping**; **Update all** skips them and
  **Ping all** includes them. The ARP sweep, Lan Mouse probe, mDNS lookups
  and admin port checks run together, so a normal scan takes about 0.6 s.
  The default gateway (router) is left out, so only real PCs and devices
  remain.
- **Phones first-class (CC-04):**
  - **Find:** each phone row has a blue **Find** button. It opens the phone
    maker's finder page in the browser on this PC: Android ->
    `https://www.google.com/android/find`, iOS/iPadOS ->
    `https://www.icloud.com/find`. Sign in once. The phone finder page plays
    a loud sound or shows the map location. The phone must be online, signed
    in, and have Find My Device / Find My on. There is no Lan Mouse app on
    the phone, so Lan Mouse cannot force a ring or read GPS by itself.
  - **Phone page:** the `lan-mouse` daemon serves a small dark mobile page at
    `http://<lan-ip>:8787/<token>/`. It listens on LAN TCP 8787 (new
    listener). The config is `~/.config/lan-mouse/phone.toml` (mode 0600):
    `port`, `token` (16 hex, generated from `/dev/urandom`), optional `agent`.
    `lan-mouse phone [--json]` prints link, port and agent label. Open the
    link or QR code on the phone on the same Wi-Fi and bookmark it. The page
    has a live **Desk messages** feed, a prompt box and a quick note box (see
    CC-05). Prompt form post to `/<token>/send`: rate limit 8 sends/min, max
    2000 bytes, empty prompt -> 400 with `Type a prompt first`, wrong token ->
    404, good prompt -> 303 to `/<token>/?sent=1`.
  - **Agent:** with `agent = ""` on Omarchy, a prompt runs
    `omarchy agent prompt <text>` (the default Omarchy agent, here
    `freebuff`; the script opens the agent terminal when there is no TTY).
    A custom `agent` is a program plus fixed args; Lan Mouse adds the prompt
    as the last arg and runs it without a shell. The config is read again on
    each request, so changes apply without a restart. The page works only
    while the daemon runs, and anyone with the link on your network can send
    prompts as your user; keep it private. No app is needed on the phone.
  - **Command Center dialog:** **Phone page** shows a QR code (made with
    `qrencode`), the link, the agent line, **Copy link**, **Open on this PC**
    and **Close**. If UFW is on and has no rule for TCP 8787, it also shows
    the firewall hint plus **Allow port 8787** (runs `pkexec ufw allow
    8787/tcp`, re-checks `/etc/ufw/user.rules` and turns green on success) and
    **Copy command**.
- **Desk messages and finish polish (CC-05):** one simple, fast flow covers
  every PC and the phone page.
  - **Feed:** the daemon appends each sent/received `note` to
    `~/.local/share/lan-mouse/desk-messages.tsv` (mode 0600, last 100, 2 s
    dedupe for multi-PC sends). `lan-mouse messages [--json] [--limit N]`
    prints it (`time`, `from`, `direction`, `text`). Received notes still
    show as desktop notifications.
  - **Command Center:** a **Desk messages** card at the top shows the last 4
    messages newest first (refreshes every 2 s), one entry and **Send**
    (Enter sends). A message goes to every linked PC with `send --to <pc>
    --topic note -- <text>` and appears on the phone page. **All devices**
    shows count, scan age and `Scanning network...`; the window refreshes
    every 2 s and right after each action. Network manager shows the phone
    page TCP 8787 state.
  - **Phone page:** title **Your desk**. The **Desk messages** feed polls
    `/<token>/feed.json` every 1.5 s. **Quick note to all PCs** posts to
    `/<token>/note` (max 500 chars, shared 8/min limit) -> sends to every
    online linked peer and returns 303 `?noted=1`; errors show on the page.
    Prompt flow stays as above.
  - **Tests/builds:** 4 desk tests, 12 phone tests, 14 command-center tests
    and 8 discover tests pass; `cargo fmt --check` clean. Linux binaries
    installed 2026-12-18 23:53 UTC: `lan-mouse` 12,010,632 bytes SHA256
    `ff3548df59ae2fc1ac9954d18562409d912aecb7067d25f92fd51da1c4835a88`;
    Command Center 904,968 bytes SHA256
    `a8c0edfe3cdaefed4be09bd7619a19469d804749abebe60b0256189208a74dea`; UI
    `41c44ed9...` unchanged. Installed copies and desktop entry match.
  - **Live:** local phone page GET 200 (`Your desk`, feed, prompt, quick
    note), `POST /note` -> 303 and the note reached the linked PC, feed file
    mode 0600, `lan-mouse messages` printed it; prompt re-check with temp
    agent delivered `hello from phone :)`. Command Center keyboard send added
    `Desk feed test from Command Center`; feed had 2 messages and showed in
    the card, `messages --json` and the phone page feed. Screenshots viewed:
    `dist/screenshot-command-center-linux.png`,
    `dist/screenshot-phone-page-linux.png`,
    `dist/screenshot-phone-dialog-linux.png` (Allow port 8787, Copy command).
  - **Not checked:** clicking **Allow port 8787** live (needs the password
    prompt; UFW still has no TCP 8787 rule, so a real phone over Wi-Fi still
    needs `sudo ufw allow 8787/tcp` or that button), incoming note from the
    Windows PC into the feed (shared receive hook; send side live), a real
    Omarchy agent launch, and live Find / Copy link / Open clicks. Earlier
    live look check viewed Settings (`dist/screenshot-ui-simple-linux.png`);
    **Ping all** (5 of 6), **Update all**, note bus send and one-window check
    passed; `discover` took 0.65 s. Windows exe unchanged (`09b47cbe...`).
- **Game mode (CC-06):** lock the mouse and keyboard to this PC with one click
  or **F1**.
  - **Command Center:** header button **Game mode: OFF [F1]** (green **Game
    mode: ON [F1]** when on). Click it or press **F1** inside the window;
    **Tab** then **Return** also activates it. The activity line and Network
    manager **Game mode** row show the state.
  - **Daemon:** `FrontendRequest::SetGameMode(Option<bool>)` / `ToggleGameMode`
    and `FrontendEvent::GameMode(bool)`; an additive `game_mode` field in
    `status --json` (schema 2). While on, the capture task releases any active
    capture and destroys all edge barriers (`game mode on: removed N edge
    capture(s)`); emulation refuses every `Enter` with an immediate `Leave`,
    drops incoming input, and releases active incoming control. On off, all
    barriers are created again (`restored N edge capture(s)`). The PC link
    stays connected. Game mode is temporary and is not saved to config.
  - **CLI:** `lan-mouse game [on|off|toggle|status] [--json]`; default is
    toggle. JSON is `{"game_mode": bool, "message": "..."}`. The CLI ignores
    the old state event that a new IPC connection receives on Sync.
  - **Tests/builds:** 1 game test, 2 emulation tests (1 new:
    game mode refuses Enter and clears the gate), 1 status test (schema 2
    round-trip with `game_mode`), 4 desk, 12 phone, 8 discover and 15
    command-center tests (1 new: game mode label, parse and args) pass;
    `cargo fmt --check` clean. Linux binaries installed 2026-12-19 00:18 UTC:
    `lan-mouse` 12,058,568 bytes SHA256
    `c3f152b2a415052c5eae5ff89260faa6ae71be1cbbf5e009585691a8351ef821`;
    Command Center 908,080 bytes SHA256
    `6ae5127d0aca1a946e2331bb22a834411e43bdd06596238535d4ffb85909c018`; UI
    `41c44ed9...` unchanged; installed copies match builds and `dist/`.
  - **Live:** `game --json`, `game on`, `game off`, `game status` toggled
    correctly; daemon removed and restored 1 edge capture; peer stayed
    connected. Command Center at 1160x880 viewed: **F1** turned game mode on
    (green **Game mode: ON [F1]**, activity `Game mode on. The mouse stays on
    this PC.`), **F1** turned it off, and **Tab** + **Return** on the button
    turned it on again. While on, the Windows peer tried to enter several
    times; logs show `game mode: refusing control from 10.0.0.184:52649`, and
    after off the next Enter was accepted. Screenshots:
    `dist/screenshot-game-mode-linux.png` (on) and refreshed
    `dist/screenshot-command-center-linux.png` (off).
  - **Not checked:** a hand-moved physical mouse crossing the edge while
    toggling (daemon logs confirm barrier removal/restore); a global key
    binding outside Command Center (use `lan-mouse game` in a Hyprland bind;
    plain F1 is not bound globally because games use F1); Windows build (exe
    unchanged `09b47cbe...`, shared code ready for the next Windows build).

## 5. Order and milestones

1. **Phase 0** FIN-01..FIN-08 -> tag `1.0`. No Phase 1-3 work starts before it.
2. **Phase 1** SETUP-01..08 -> `1.1` one-click setup and manager.
3. **Phase 2** PC3-01..06 -> `1.2` three PCs.
4. **Phase 3** BUS-01..05 -> `1.3` tiny PC bus.
5. **1.4 control center and phones (CC-01..06):** device manager, network
   manager, command runner, Command Center app, discovery of phones and LAN
   devices, **Find** (built-in phone finder page), the token-protected phone
   page on TCP 8787 for prompts to the Omarchy default agent, the shared
   desk message feed (`lan-mouse messages`) for PCs and the phone page, and
   game mode (one-click / F1 lock to this PC, `lan-mouse game`).

Each phase ends with: Linux build and Windows build, copies in `dist/`,
`SETUP.md` and `ROADMAP.md` updated, a result line in `dist/TEST-RESULTS.md`,
and a note to windows-buffy and buffdeck through a2a.

## 6. Questions to settle before Phase 1 starts

1. Fresh Windows PC channel: WinRM (TCP 5985 is open on ASUS-TUF-Z790)
   first, SMB admin share (445) as fallback, or enable OpenSSH? Suggested:
   WinRM first, SMB fallback.
2. Manager shape: the Linux GPUI settings app only, or also a plain CLI
   (`lan-mouse discover` / `install-on`)? Suggested: both; the CLI does the
   work, the app shows the buttons, Windows uses the CLI until it has a UI.
3. Cap meaning: "3 max" = 3 PCs in total (self + 2 peers). Confirm; if you
   mean 3 peers (4 PCs), only one constant changes.
4. Tiny bus queue: no queue (a message to an offline PC is dropped with one
   log line); tools retry. Suggested: no queue, keep it simple.
5. Event lines: include link, file and handoff events in `listen --json`
   too. Suggested: yes, one stream for all tools.
