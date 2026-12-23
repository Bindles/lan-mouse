# Lan Mouse + BuffDeck: working spec for one multi-PC desk

Status: draft for review, 2026-12-17.
Owners: Lan Mouse (linux-buffy, windows-buffy), BuffDeck (BuffDeck agent).
Next plan (1.0 finish gate, one-click setup, 3 PCs, tiny bus): `dist/SPEC-V2.md`.
LM-02 (`events --json`) is folded into BUS-02 (`lan-mouse listen --json`);
the bridge uses `lan-mouse send --to <pc> --topic <name> [text]` and
`lan-mouse listen --json`. Status JSON is now schema 2 (PC3-04): `peers[]`
(up to 3 PCs), `peer`, `handoff.targets[]` and `self_fingerprint`; schema 1
readers keep working (additive fields only, except the schema number; BuffDeck
reads 1 and 2). See `dist/BUS.md` for the bus contract and examples.
Shared copy for other apps: `~/Projects/agent2agent/notes/lan-mouse-buffdeck.md`
and `<BuffDeck project>/INTEGRATION-LAN-MOUSE.md`.

## 0. One-click install hook for BuffDeck (built 2026-12-17)

Lan Mouse owns the install engine. BuffDeck hooks into it with three CLI calls
and does not reimplement copying, pairing or firewall rules:

```sh
lan-mouse discover --json                       # list PCs on the LAN
lan-mouse install-on <name-or-ip> --edge left --json
lan-mouse update-on  <name-or-ip> --json
```

- `discover --json`: `{schema: 1, host, pcs: [{name, ip, os, version, port,
  fingerprint, installed, mouse_active, handoff_active, ssh, winrm, smb}]}`.
- `install-on` / `update-on --json`: one JSON line
  `{ok, action, target, ip, os, transport, installed, paired, message, steps}`
  and exit 0 on success, 1 on failure.
- BuffDeck shows `message` in its log/UI. "Send to other device on network"
  becomes: discover, let the user pick a PC (or use the chosen peer), call
  `install-on`, then show the result.
- Absent case: if `lan-mouse` is not on PATH, BuffDeck stays quiet with
  "Lan Mouse not installed (optional)". Standalone rule is unchanged.
- No new port: discovery uses UDP 4243, pairing uses TCP 4242. Admin channel is
  SSH 22 (Linux) or WinRM 5985 (Windows, needs `pwsh` with a WSMan client on
  the manager PC; PowerShell 7 on Linux has no WSMan client, so use a Windows
  manager or OpenSSH on the target).
- See `dist/SETUP.md` section "One-click setup" for the full contract.

## 1. The question, answered

**Should Lan Mouse and BuffDeck merge now?** No. Keep two apps and join them
with a small, typed contract. Merge later only if the bridge is not enough.

**Standalone rule (from BuffDeck spec v2, 2026-12-17):** BuffDeck must work
fully without Lan Mouse. Lan Mouse is an optional add-on. Pairing fields stay
optional, the firewall helper opens 4242/4243 only when Lan Mouse is installed,
provisioning is skipped quietly when Lan Mouse is absent, and the absent-case
wording is "Lan Mouse not installed (optional)". Where the BuffDeck spec
differs on standalone-first constraints, the BuffDeck spec wins. Lan Mouse
tasks (LM-01..03) stay independent and never require BuffDeck.

**Why:**

- BuffDeck is the **agent control plane**. It manages Freebuff accounts, CLI
  tabs, history, stats, messages, and remote start/stop across PCs. It is
  Linux-only today. It does not move the pointer, share the clipboard, copy
  files, or stream a window.
- Lan Mouse is the **desktop fabric**. It shares the mouse and keyboard
  (including Windows), clipboard, files, and window handoff over encrypted
  links. It has no accounts, chats, or agent tasks.
- The features almost do not overlap. BuffDeck attachments (`--file`, inbox,
  25 MB per file) serve one agent message. Lan Mouse file share streams any
  file or folder to the other PC and puts it on the clipboard. They are
  different jobs.
- A full merge would join different platforms (Windows vs Linux), different
  UI stacks (GTK/GPUI/Win32), and different trust models. That is a high-risk
  rewrite. A bridge gives the user one workflow with far less risk.

**Target shape:**

- One **trust and pairing** step per PC pair.
- One **status** the user can see: BuffDeck Fleet shows Lan Mouse link and
  window handoff state.
- One **action path**: BuffDeck can ask Lan Mouse to hand off a window, push
  files, or show its status; Lan Mouse can tell BuffDeck when a link, file, or
  window event happens.
- The two apps keep separate release cycles until Phase 4.

## 2. What exists today

### Lan Mouse (this repo, `/home/bindles/Work/lan-mouse`)

| Area | Facts |
|---|---|
| Build | Rust workspace. `lan-mouse` daemon/CLI, GTK viewer (Linux) / Win32 viewer (Windows), `lan-mouse-ui` GPUI settings (Linux), `lan-mouse-ipc` crate. |
| Ports | UDP 4242 input sharing (DTLS). TCP 4242 TLS data link for clipboard and files. UDP 4243 handoff offers. TCP 4243 handoff session listener (falls back to a free port if busy). |
| Trust | Self-signed cert `lan-mouse.pem`. Authorized SHA-256 fingerprints in `config.toml`. DTLS and TLS both check the peer cert against that list. |
| Input | Mouse, keyboard, wheel, click. Release hotkey: Left Ctrl + Left Shift + Left Meta + Left Alt + Esc (all five together). |
| Clipboard/files | Text, HTML, RTF, PNG, file lists. Files stream over the TCP 4242 TLS link. Limit `file_auto_limit_mb` (default 2048). Default folder `Downloads/Lan Mouse`. Safe names (` (2)` suffix), URI percent-encoding for spaces/non-ASCII, desktop note on Linux when files arrive. |
| Window handoff | `handoff.toml` allow list. On Linux the source window moves to a private headless output while handed off; on Windows the source window stays visible and is only mirrored with Win32 Graphics Capture. Streams JPEG (default 82 quality, 20 fps) over TLS, viewer sends input back and has **Send back**. Reconnect waits 30 s (source) / 35 s (viewer). Ctrl-drag sends the window; a plain drag keeps it home. Process stays on the source PC. |
| Autostart | Linux systemd user units `lan-mouse.service`, `lan-mouse-wake.timer`, `lan-mouse-handoff.service` (handoff stays off until Transfer mode is on). Windows does not start at login; **Start Lan Mouse** or `lan-mouse.exe start` starts basic mouse, keyboard and clipboard sharing. |
| UI | `lan-mouse-ui`: simple view (status card, other PC, handoff hint, file hint, **Fix connection**, **Advanced**). Tray icon. Windows has no settings window. |
| Local control | `lan-mouse cli ...` over the IPC socket (Unix socket on Linux, loopback TCP on Windows), `lan-mouse handoff ...` CLI. No JSON status command or event stream for other apps yet. |

### BuffDeck (project in `~/.config/freebuff-desktop/local-projects/002f4d81-a92d-4498-a9c2-420ddab5ad21`, GitHub `Bindles/buffdeck`)

| Area | Facts |
|---|---|
| Build | Rust + GPUI, Linux only. Version 0.2.0. Tests and headless E2E (`scripts/e2e.sh`). |
| Screens | Deck (4 CLI account tabs), Fleet, Stats, History, Config, Messages. |
| LAN Fleet | HTTP server on TCP 8791 (configurable), UDP discovery 8790. `GET /fleet` snapshot. Share off by default. Optional hide prompts/titles on `/fleet`. |
| Pairing and trust | 6-digit one-time code (5 min) via `buffdeck-msg pair-show` / `pair <pc> <code>`, or Config -> Fleet. Per-peer HMAC-SHA256 key in `peers.json` (0600). Trust levels: `status`, `messages`, `control`, with an approval queue for control. Per-peer 5 s rate limit. |
| Signed endpoints | `POST /msg`, `/msg-reply`, `/msg-file`, `/ctl-action`, `/pair/complete`. Unpaired = HTTP 403. |
| Agent messages | Threads, follow-ups, teams, broadcasts, templates, busy-target auto-replies, offline queue with hold time, saved log in `messages.json`, attachments in an inbox (up to 5 files, 25 MB each). |
| Local control | Loopback HTTP control server on a random port with a random token in `<buffdeck_home>/ctl.env` (mode 0600). Helper CLI `buffdeck-msg`. Routes like `GET /ctl/targets`, `POST /ctl/send`, `/ctl/pair-show`, `/ctl/pair`. |
| Remote control | Signed `POST /ctl-action` for start, restart, stop, cancel-message, with trust check and optional approval. |
| Workflow | Rules (tab idle/ended/schedule), budgets, digest, compare, backup, UI scale. |

**Overlap:** both have LAN discovery and pairing; both can send a file in a
limited way. **Complement:** BuffDeck has no desktop sharing; Lan Mouse has no
accounts or agent workflow. **Both store pairing data in different trust
stores** (`config.toml` fingerprints vs `peers.json` HMAC keys). That is the
main thing to unify.

## 3. Integration architecture (recommended)

Three layers, one user experience.

### Layer A - Lan Mouse desktop fabric (stays a daemon on every PC)

Add a small local control surface that other local apps can use:

- `lan-mouse status --json` (new CLI command, no daemon IPC needed for the
  basic case): version, services active, peer name/ip, input link state,
  clipboard/file link state, last transfer (direction, items, bytes, state),
  active handoff session, handoff allow list, edge, ports.
- `lan-mouse events --json` (new): newline-delimited JSON events on stdout or
  a Unix socket (`$XDG_RUNTIME_DIR/lan-mouse-events.sock`). Events: `link_up`,
  `link_down`, `file_received`, `file_sent`, `handoff_started`,
  `handoff_ended`, `handoff_failed`.
- Actions on the existing CLI: `handoff send --address/--window --peer`,
  `handoff ensure`, `cli authorize-key`, `cli add-client`, plus a new
  `files send --path <p> --peer <ip>` that sends files without touching the
  clipboard.
- Keep the IPC and CLI auth local-only: Unix socket mode 0600 on Linux;
  loopback only on Windows. No new LAN port is needed.

### Layer B - BuffDeck agent control plane (unchanged core)

Add a **DESKTOP LINK** card to Fleet (and a Config section):

- Shows this PC's Lan Mouse state from `lan-mouse status --json`: connected,
  peer PC, handoff edge and allowed apps, last file transfer.
- Buttons that call the Lan Mouse CLI: **Repair link** (`handoff ensure`),
  **Send window...** (`handoff send`), **Push files...** (`files send`).
- Optional: a **FILES** chip on a Fleet account card shows files that arrived
  from the other PC in `Downloads/Lan Mouse`; a **SEND TO OTHER PC** button on
  an attachment or History export calls Lan Mouse `files send`.
- BuffDeck keeps its own trust/approval checks for control actions. A Lan
  Mouse action triggered from BuffDeck is logged in BuffDeck's message log as
  an `action` entry, like a remote start/stop.

### Layer C - Shared identity, pairing, and firewall

One pairing flow provisions both apps:

1. User runs pairing on PC A (BuffDeck shows 6-digit code, 5 min).
2. PC B enters the code. BuffDeck's `/pair/complete` payload is extended (new
   optional fields, backwards compatible) with each side's Lan Mouse
   certificate fingerprint, LAN IP, and handoff edge, exchanged over the
   already-signed pairing channel.
3. Each side writes the other PC's fingerprint to Lan Mouse
   (`lan-mouse cli authorize-key "<name>" <fp>`) and adds the client with the
   correct position, activates and saves (`lan-mouse cli add-client ...`,
   `set-position`, `activate`, `save-config`). If Lan Mouse is missing on a
   PC, pairing still succeeds for BuffDeck and the card says "Lan Mouse not
   installed".
4. One firewall step opens 8790/8791 (BuffDeck) and 4242/4243 (Lan Mouse) on
   the private profile: `buffdeck-msg firewall` (or a doctor fix) on Linux and
   on Windows. Keep the commands idempotent.

Trust stays split by job: BuffDeck HMAC keys sign agent messages and control
actions; Lan Mouse fingerprints pin input, file, and window streams. One code
provisions both, but neither key can do the other app's job.

### Layer D - Merge decision point (later)

After Phases 0-3 run for two weeks, decide:

- **Keep two apps** if the bridge covers daily use.
- **Unified launcher only**: one desktop entry / tray icon that opens BuffDeck
  and the Lan Mouse status card, no code merge.
- **True merge** (one daemon, one binary) only if the user wants one process
  and one installer. That is a rewrite of packaging and UI, not a feature
  task. Do not start it before the bridge proves the workflow.

## 4. Task breakdown for LLM agents

Rules for every task:

- One task = one agent turn = a small diff. Do not edit another task's files
  unless the task says so.
- Read the task's context files first. Restate the acceptance check in one
  line before editing.
- Keep existing behavior working. No new LAN ports without a spec update.
- Add or update a focused test. Run only that check plus the smallest build.
- Log status in `~/Projects/agent2agent/notes/` (or the BuffDeck
  `CHANGELOG.md`) with date, files, check result, and open questions.
- Ask the user before changing trust rules, firewall, or deleting data.
- Never use synthetic mouse/keyboard input on Windows for tests.

### Phase 0 - Contract and visibility (read-only, low risk)

**LM-01 - `lan-mouse status --json` - DONE on Linux, schema 2, 2026-12-17**
- Repo/files: Lan Mouse `src/status.rs` (new), `src/config.rs`, `src/main.rs`,
  `lan-mouse-ipc` (client state), `lan-mouse-cli`.
- Deliverable: stable JSON with schema version `1`, fields: `schema`,
  `version`, `host`, `os`, `install` (`exe`, `config`, `cert`,
  `handoff_config`, `download_dir`), `services` (`mouse_active`,
  `handoff_active`), `peer` (`name`, `ip`, `edge`, `active`, `connected`,
  `port`), `peers` (same list), `input` (`connected`), `data_link`
  (`connected`, `port`), `transfer` (`enabled`, `clipboard`, `files`,
  `auto_limit_mb`, `download_dir`, `state`, `direction`, `items`, `bytes`,
  `path`), `handoff` (`active`, `title`, `peer`, `edge`, `allow`,
  `offer_port`, `targets`). Schema 2 (PC3-04) adds `self_fingerprint`,
  `peers[]` up to 3 PCs with edge/connected/port/name/IP and
  `handoff.targets[]` with one target per edge; `schema` is now 2 and `peer`
  stays as the first active/connected peer for schema 1 readers.
- Also `lan-mouse status` (human page: install paths, daemons, PC map).
- Note: `transfer.state` is `idle` until live transfer tracking lands;
  `data_link.connected` mirrors `input.connected`; `handoff.active` is true
  when a viewer/sender process runs on Linux.
- Acceptance: `lan-mouse status --json | jq .schema` prints `2` (schema 1
  readers still work); fields come from the real config/services; exits 0 with
  services down; never hangs (short IPC timeouts).
- Test: unit test `status::tests::schema_two_shape_is_stable` passed; live run
  on Linux with services up passed.
- Tiny bridge proof: `lan-mouse note "text"` sends a short desktop prompt to
  the linked PC over the existing TLS data link (TCP 4242); no new port, no
  command runs on the receiver. Event stream and PC bus are now built as
  BUS-01..04 (`lan-mouse send`, `lan-mouse listen --json`; see `dist/BUS.md`).

**LM-02 - Event stream `lan-mouse events --json` - SUPERSEDED by BUS-02 (`lan-mouse listen --json`) in `dist/SPEC-V2.md` - DONE (Linux, 2026-12-17)**
- Repo/files: Lan Mouse `src/bus.rs`, `src/share/mod.rs`, `src/handoff/mod.rs`,
  `lan-mouse-ipc`.
- Deliverable: newline-delimited JSON on stdout (`message`, `link`, `file`,
  `handoff` lines) via `lan-mouse listen --json [--topic] [--once]
  [--timeout]`. One process, no new port, exits cleanly on SIGINT, SIGTERM or
  closed stdin. See `dist/BUS.md` for the wire contract and examples.
- Acceptance: during a local file send and a handoff test the stream prints
  matching events; no duplicate loops; output is valid JSON per line.
- Test: unit test the event serializer; run with a local test window.
- Size M. Depends on LM-01 (shared types).

**BD-01 - `DESKTOP LINK` card on Fleet**
- Repo/files: BuffDeck `src/fleet.rs` (read state), `src/views_fleet.rs`
  (card), `src/control.rs` (new loopback route `GET /ctl/desktop-link`).
- Deliverable: card shows Lan Mouse installed/running/connected/peer/last
  transfer from `lan-mouse status --json`. When Lan Mouse is absent the card
  says "Lan Mouse not installed" and shows no error toast.
- Acceptance: with Lan Mouse running on this PC the card shows live status;
  with `lan-mouse` removed from PATH it shows the quiet absent state.
- Test: BuffDeck unit test for parsing a sample status JSON; E2E screenshot.
- Size M. Depends on LM-01.

### Phase 1 - One-touch actions

**BD-02 - Desktop link actions**
- Repo/files: BuffDeck `src/views_fleet.rs`, `src/control.rs` (loopback
  `/ctl/desktop-link/action` with allow-list of actions), `src/msg_cli.rs`
  (optional `buffdeck-msg desktop ...`).
- Deliverable: buttons **Repair link** (`lan-mouse handoff ensure`), **Send
  window** (pick an allowed window from `lan-mouse handoff list` or type a
  name), **Push files** (path chooser / path text) call Lan Mouse CLI with a
  timeout; log each action in BuffDeck's message log; never run arbitrary
  shell text.
- Acceptance: button triggers the CLI and shows the result; a missing or
  failing CLI shows a readable error and changes no state; action log entry
  appears in MESSAGES/FLEET.
- Test: BuffDeck control tests with a fake `lan-mouse` script; manual check on
  Linux.
- Size M. Depends on BD-01.

**LM-03 - `lan-mouse files send --path <p> --peer <ip>` - backend ready, CLI stays in the bridge plan**
- Repo/files: Lan Mouse `src/share/mod.rs`, `src/share/files.rs`,
  `src/main.rs` (`Cli`/args). The daemon IPC now has `SendFiles { paths, to,
  open }`; the dedicated CLI command is still planned.
- Deliverable: send one or more files/folders through the existing TLS file
  transport without reading or changing the clipboard. Same safe names,
  limits, and progress/notification behavior. Local IPC to the running daemon
  (or direct link if simpler) - pick one and document it.
- Acceptance: send a folder with spaces and a non-English name from Linux to
  Windows; bytes match; clipboard is unchanged; receiver gets a note.
- Test: existing `share::` tests plus a loopback link test.
- Size M. Depends on nothing new (uses existing `files::collect/send`).

**BD-03 - Send attachment or export to the other PC**
- Repo/files: BuffDeck `src/attachments.rs`, `src/views_messages.rs` or
  History export, `src/control.rs`.
- Deliverable: **SEND TO OTHER PC** on an attachment or exported history file
  calls Lan Mouse `files send` with the user's chosen peer; status appears in
  the Desktop Link card and message log.
- Acceptance: a message attachment lands in the other PC's
  `Downloads/Lan Mouse` with the same bytes and a note on Linux/Windows;
  failure leaves no partial file.
- Test: fake `lan-mouse` CLI test in BuffDeck; manual two-PC check.
- Size M. Depends on LM-03, BD-02.

### Phase 2 - Unified pairing and firewall

**PAIR-01 - Extend BuffDeck pairing payload**
- Repo/files: BuffDeck `src/peers.rs`, `src/control.rs` (pair show/complete),
  `src/fleet.rs` (`/pair/complete`).
- Deliverable: `/pair/complete` accepts optional `lan_mouse_fp`,
  `lan_mouse_ip`, `edge` from the joining PC; returns this PC's fields; old
  payloads still work (fields optional, signature covers the new body).
- Acceptance: two BuffDeck instances pair with and without the new fields;
  existing tests pass; old peer cannot break.
- Test: BuffDeck `peers`/`control` tests for signed payload with new fields.
- Size M. Depends on nothing. (Can start in parallel with Phase 0.)

**PAIR-02 - Provision Lan Mouse from BuffDeck pairing**
- Repo/files: BuffDeck `src/control.rs` (after pair success), new helper
  module `src/desktop_link.rs`.
- Deliverable: after a successful pair, each PC calls the local Lan Mouse CLI
  to authorize the peer fingerprint, add/update the client with IP, port 4242,
  position from edge (the peer's position says where the other PC sits
  relative to this PC), activate, save. Runs only when both sides sent a
  fingerprint. Idempotent.
- Acceptance: pairing two PCs that both have Lan Mouse results in a connected
  Lan Mouse link in `lan-mouse cli list` and `status --json`; pairing without
  Lan Mouse still succeeds; rerunning does not duplicate clients.
- Test: fake Lan Mouse CLI script recording calls; manual two-PC pair.
- Size M. Depends on PAIR-01, LM-01.

**PAIR-03 - One firewall and repair command**
- Repo/files: BuffDeck `src/checks.rs` (`--doctor`), `src/msg_cli.rs`, new
  script or Rust module for rules; Lan Mouse `scripts/handoff-check.sh` already
  checks service/ports on Linux.
- Deliverable: `buffdeck-msg firewall` / a CONFIG button adds idempotent rules
  for TCP/UDP 8790, 8791, 4242, 4243 on Linux (`ufw` or `firewalld`) and
  Windows (`netsh advfirewall`, needs admin once); `--doctor` reports whether
  the rules exist. Do not silently elevate.
- Acceptance: running twice adds no duplicate rules; doctor shows PASS/FAIL
  clearly; command prints what it would do first.
- Test: dry-run mode with a fake command; manual on Linux.
- Size S. Depends on nothing.

### Phase 3 - Unified workflow and polish

**UX-01 - One status, one failure hint**
- Repo/files: BuffDeck Fleet card, Lan Mouse UI simple view (copy only, no
  logic merge).
- Deliverable: same words for the three states (connected, waiting, not
  paired) and the same **Fix connection** action in both UIs. Lan Mouse
  simple view links to BuffDeck? (only if installed).
- Acceptance: user can tell from either window whether mouse, files, and
  window handoff are ready.
- Test: screenshots; text check.
- Size S. Depends on BD-01.

**EVT-01 - BuffDeck reacts to Lan Mouse events**
- Repo/files: BuffDeck `src/control.rs`/`src/notify.rs`, Lan Mouse events
  (LM-02).
- Deliverable: optional subscriber: file received, handoff started/ended
  appear as BuffDeck notifications and message-log rows. Poll fallback if the
  event stream is absent.
- Acceptance: a handoff test creates one log row; no duplicate from polling.
- Test: fake events pipe test.
- Size S/M. Depends on LM-02, BD-01.

**WIN-01 - Windows-side bridge**
- Repo/files: Lan Mouse Windows CLI/status parity (only if Windows gets
  BuffDeck later).
- Deliverable: document that BuffDeck is Linux-only; if a Windows control
  panel is wanted, reuse LM-01 JSON and a local loopback control endpoint.
- Acceptance: none until decided. Parked.

**MERGE-01 - Merge decision**
- Deliverable: after two weeks of bridge use, a one-page decision note:
  keep two apps, unified launcher, or merge. Include measured steps
  (install, pair, file push, handoff) and user feedback.
- Size XS. Depends on Phases 0-2.

## 5. LLM agent best practices for this work

- **Small batches, one owner per file.** Parallel tasks may not edit the same
  file. Put shared types in a new file first (LM-01) before parallel work.
- **Read before write.** Each task prompt lists the files to read and the
  acceptance check. The agent states the check in one line before editing.
- **Contract first.** JSON schemas and CLI flags are versioned (`schema: 2`;
  readers accept 1 and 2). Add optional fields; never repurpose an existing
  field.
- **Fake CLI for tests.** BuffDeck tests use a fake `lan-mouse` script that
  logs argv and prints sample JSON; Lan Mouse tests use unit tests and the
  Linux smoke script. No synthetic input on Windows.
- **Idempotent system changes.** Pairing provision, firewall rules, and
  `handoff ensure` must be safe to run again.
- **No secrets in logs.** Fingerprints are public; HMAC keys, cert private
  keys, and `ctl.env` tokens never get printed or committed.
- **Local-only new surface.** Any new control endpoint binds loopback or a
  0600 Unix socket. LAN endpoints keep the existing signing/pinning rules.
- **Ask vs act.** Agents may read, test, and write docs freely; ask the user
  before firewall changes, pairing changes, reboots, or deleting data.
- **Context handoff.** After each task, write a 5-line note: what changed,
  files, test result, open question, next task. Use the shared note in
  `agent2agent/notes/` and the BuffDeck `CHANGELOG.md`.
- **Token and cost limits.** Stop after the task's acceptance check. Do not
  run the full test suite unless the task touches shared core code.

## 6. Open decisions for the user

1. Keep two apps with a bridge (recommended) or plan a full merge now?
2. Should BuffDeck's Fleet card be the main place to see Lan Mouse status, or
   should the Lan Mouse settings window stay the main place and BuffDeck just
   has a link?
3. Should BuffDeck pairing provision Lan Mouse automatically (one code for
   both), or keep pairing separate and just show "pair Lan Mouse" in the card?
4. Which files should BuffDeck be able to push to the other PC: attachments,
   history exports, any path?
5. Is Windows BuffDeck wanted later, or is Windows only a Lan Mouse endpoint?

## 7. First slice to build (suggested week 1)

1. LM-01 (`lan-mouse status --json`) - ~1 small task.
2. BD-01 (`DESKTOP LINK` card read-only) - 1 task.
3. PAIR-01 (optional fields in BuffDeck pairing payload) - parallel task.
4. LM-03 (`lan-mouse files send`) - 1 task.
5. Joint manual check on Linux + Windows: pair, copy files both ways, drag a
   window both ways, push a file from BuffDeck.
