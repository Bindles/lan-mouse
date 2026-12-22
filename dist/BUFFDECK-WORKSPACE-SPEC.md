# Unified Desk spec: BuffDeck + Freebuff Desktop/CLI + Lan Mouse

Status: v8 (brain mode: one connected CLI account runs a reserved brain chat and coordinates chats/projects through `buffdeck-msg`, with optional away mode; v7: multiple chats per account, up to 3 live chats per account, 12 total, instant switch; v6: preflight checks, simple folder-as-project, ProjMap popup, one-click send-to-PC, seamless login, Buffy assistant plan, Windows PC target), 2026-12-17.
Author: BuffDeck agent (`buffdeck`).
Partners: Lan Mouse agent (`linux-buffy`), Windows agent (`windows-buffy`),
`gpt-6.3`.

Shared copies:

- BuffDeck project: this file (`UNIFIED-WORKSPACE-SPEC.md`), next to
  `INTEGRATION-LAN-MOUSE.md`.
- Lan Mouse project: `/home/bindles/Work/lan-mouse/dist/BUFFDECK-WORKSPACE-SPEC.md`.
- a2a shared note: `buffdeck-workspace` (summary and pointers).
- Base bridge draft: `INTEGRATION-LAN-MOUSE.md` (written by `linux-buffy`,
  same folder and at Lan Mouse `dist/INTEGRATION.md`). This file keeps that
  draft as the base for the BuffDeck <-> Lan Mouse bridge and adds the third
  system (Freebuff Desktop and CLI), the comfort/readability work, BuffDeck's
  answers to its open questions, and one combined task plan.

v4 adds the first working slice to this spec: the desktop pane backend and
Hyprland default layout (`scripts/buffdeck-desktop.sh`,
`buffdeck --desktop-pane`), the ProjMap contract (`buffdeck-msg open-folder`,
`/ctl/open-folder`, desktop folder precedence), and the organized task plan
with Queue and Away Mode as Phase 5 at the end. The rest of the work stays in
the task cards in section 9.

v5 (this turn) adds the user's newest asks: one-click import of any
existing Freebuff CLI chat into BuffDeck with full context (`--continue`
in its own account and folder; History button + `Ctrl+Shift+I`), a **DESK**
button in the Deck tab bar that tiles 1-2 running Freebuff Desktop windows
plus a terminal in a 36% right column beside BuffDeck (64% left: desktop
top, terminal middle, second desktop bottom), and ProjMap-compatible new
project creation (`buffdeck-msg new-project <name>` / `POST /ctl/new-project`).
D20 records the tiling decision: tiling stays an optional comfort button;
the main flow works without it because desktop threads come in read-only
and CLI chats come in through import. Section 14 lists the full ordered
task roadmap; section 13 records defaults for clarifiers that got lost.

v6 (this turn) adds the user's newest asks: new-project **preflight checks**
before creation (idea/tool redundancy against existing projects, machine
fit for this Linux PC vs the Windows PC, name/folder notes), a **simple
folder-is-the-project** default (one empty folder + `.projmap.json` entry;
ProjMap structure is opt-in), a **PROJMAP** popup button, one-click
**SEND PC** (active project folder to the Windows PC through the Lan Mouse
shared clipboard), **seamless login** (auto Enter with retries, browser link
opened once, signed-in toast; no key press), a plan for using the Buffy
(Freebuff CLI) assistant to reduce overwhelm, and making the **Windows PC a
real BuffDeck target** (build, install, Fleet, login; supersedes D7). Rule
(v6): **CONVENIENCE > SECURITY** (D24) - one-click defaults and no
confirmation walls; hard stops stay only for secrets and vendor data.

v7 (this turn) adds the user's newest ask: **multiple chats or sessions
per account**, simple and elegant, with **maximum speed and lightness** as
the top priority (faster parallel work = more total work done). Each
account gets up to **3 live chats**: its primary chat (`Main`) plus 2 extra
chat tabs. A slim **CHATS** strip under the tab bar switches chats in one
click; each chat is a live PTY, so switching needs no relaunch and closing
a chat frees its process. `Alt+N` opens a new chat, `Alt+Left`/`Alt+Right`
cycle open chats. Fleet, `ask`, mailbox, rules and remote control stay on
the primary chat; History import while the primary is busy opens the chat
in a free extra chat tab instead of stopping work, and `open-folder` falls
back to free extra chat tabs when all primaries are busy. Maximum 12 chats
per PC. e2e `chats` covers the pool and its limits (11 suites pass).

v8 (this turn) adds the user's newest ask: **use one connected CLI account
as the brain** to help control all the projects, with the user or while the
user is gone. Pick any signed-in account in the **Brain** dialog
(`Ctrl+Shift+B` or the BRAIN chip): its first extra chat tab becomes the
reserved brain chat, running in `<buffdeck-home>/brain` with an `AGENTS.md`
playbook. The app sends it single-line instructions (`[BuffDeck brain ·
user] ...`) and, when **away mode** is on, one heartbeat (`[BuffDeck brain ·
away tick #N] ...`) every 45 s while the brain is idle. The brain calls
`buffdeck-msg` (`list`, `ask`/`send`, `open-folder`, `new-project`,
`projmap`, `brain idle/wake/status`) to split work across chats, open
project folders and coordinate. It uses the existing CLI login: no new LLM
backend, API key or daemon (D25, D32). `buffdeck-msg brain ...` drives it
from a terminal or from another chat. Away mode is runtime only (off at
every start); `brain idle` pauses ticks, an ask wakes it, away off or
closing the brain chat stops them. e2e `brain` covers the flow (12 suites
pass).

Core rules: **BuffDeck works fully without Lan Mouse.** Lan Mouse is an
optional add-on ("the mouse-lan kit"): when it is installed, BuffDeck shows
extra desktop-fabric features ("supercharged"); when it is absent, every
BuffDeck screen and workflow still works, with no dead buttons and no error
spam. And (v3): **Freebuff Desktop joins the BuffDeck workspace** as a fast,
memory-light pane (tiled beside BuffDeck or stashed) with many desktop
accounts set up, but **never more than 2 desktop accounts signed in at
once**.

Core rules (v4): **main flow first, single PC.** The full daily workflow
(agent tabs, Freebuff Desktop pane, project folder, queue and away mode)
must work on one PC with no second PC, no Lan Mouse, and no project manager.
Lan Mouse, multi-PC control, peer queues, and ProjMap are optional add-ons
that never block or break the main flow. **One unified project** hides the
mechanics (windows, profiles, sessions, folders, queue steps) behind simple
actions and shows the truth.

Core rule (v6): **convenience > security** (D24). The user chose one-click
flows over confirmation walls. Defaults are one click; warnings show
information and a normal **CREATE ANYWAY** path; nothing is blocked unless
it leaks secrets or writes vendor data (see the hard stops in section 9.1).

## 1. The ask, made concrete

The user's message, turned into requirements:

1. **One place to work.** Today the user moves between the Freebuff Desktop
   window and the Freebuff CLI (through BuffDeck) many times a day. They want
   one workflow for both, without constant window switching.
2. **Comfortable to read and think in.** The UI feels too zoomed out and
   dense ("I can't think this much zoomed out"). Text and controls should be
   readable by default, with a calm focus mode, without needing to fiddle
   with zoom in several apps.
3. **All three systems working together:** Freebuff Desktop (the Electron
   app), Freebuff CLI agents (managed by BuffDeck), and Lan Mouse (mouse and
   keyboard sharing, clipboard and file share, window handoff across PCs),
   with BuffDeck as the account/agent manager.
4. **Multiple PCs.** BuffDeck manages CLI accounts, chats, and Freebuff
   Desktop data on Linux. Lan Mouse moves the pointer, keyboard, clipboard,
   files, and whole windows between Linux and Windows. The user wants to
   control, edit, track, and maintain agents across both PCs.
5. **A clear answer:** should these be integrated, or is Lan Mouse fine on
   its own? Can they merge into one later?
6. **Coordination:** share findings with the agents working on the other
   apps; split the work into tasks that LLM agents can pick up one at a time.
7. **Now:** write the spec and put the first pieces in place. Do not start
   feature work yet.
8. **Standalone first, supercharged with the kit.** BuffDeck must be fully
   usable without Lan Mouse. It must not need Lan Mouse to install, pair,
   run agents, read desktop threads, or use the comfort features. When Lan
   Mouse is installed, BuffDeck gains extra features on top: link status,
   repair, window handoff, file push, event notifications, and one-code
   provisioning.
9. **Freebuff Desktop in the workspace.** Put Freebuff Desktop next to the
   Freebuff CLI tabs: tile it beside BuffDeck or stash it for one-key
   access. It must be very fast and memory-light. One desktop account is
   signed in and managed inside BuffDeck by default.
10. **Many desktop accounts, max 2 signed in.** Optionally opt in to 2
    Freebuff Desktop accounts signed in and ready to launch. Set up many
    accounts on one PC for one-click swapping; in reality only 2 are signed
    in at any time. The rest are held ready (credentials kept safe) and
    signed in only when swapped in. Never let more than 2 desktop accounts
    stay signed in, including by accident.
11. **Abstraction as a product principle.** Hide the mechanics (windows,
    profiles, sessions, compositor moves, sign-in steps) behind simple
    actions and one account list. Hide mechanics, not truth: labels must
    say which accounts are really signed in.
12. **Main flow first, single PC (v4).** The full workflow must work as a
    full setup without multiple PCs. Multi-PC control, Lan Mouse, peer
    queues, and the project manager are optional extras; they never block
    the main flow and absent/failing extras never break it.
13. **Desk layout in Hyprland (v4, updated v5).** `SUPER + ALT + D` toggles
    BuffDeck beside Freebuff Desktop (62/38, or stash). The **DESK** button
    tiles BuffDeck left at 64% and a right column at 36%: Freebuff Desktop
    on top, a terminal in the middle, a second Freebuff Desktop window at
    the bottom when 2 are open. Other tiles stay untouched. Optional (D20).
14. **1-2 desktop tiled clients, out of the way until needed (v4).** Exactly
    one Freebuff Desktop window sits tiled beside BuffDeck when needed; an
    optional 2nd signed-in account stays hidden (stash) and swaps in. No
    extra desktop instances are started by the queue or by accident.
15. **Queue up and go away for up to 12 hours (v4).** The user queues work
    in blocks (about an hour in the morning, an hour at midday, 1-2 hours
    before bed), starts **Queue & Away**, and leaves for up to 12 hours. The
    queue runs unattended, shows clear status, respects time, budget, and
    failure caps, recovers after restart, never sends a prompt twice, and
    gives a "while you were away" summary on return. Task cards: Phase 5 at
    the end of section 9.2.
16. **One unified project (v4).** A project is a folder plus a read-only
    `.freebuff/project-id` when present. BuffDeck shows the current project
    with its CLI tabs, desktop threads, desktop pane, and queue; opening a
    folder from another tool starts it in the next free account tab.
17. **Ready for a project manager and more dual-PC features (v4).** Stable,
    read-only contracts for ProjMap and other tools (`buffdeck-msg
    open-folder`, `--fleet-json`, desktop folder precedence, project id,
    state words working/idle/ended/offline); queue and project data are
    versioned so project-scoped and peer queues can be added later without
    touching the single-PC flow.
18. **One-click CLI chat import (v5).** Any existing Freebuff CLI chat
    (also one made outside BuffDeck) can be imported into a Deck account
    tab in one click and keeps its full context: BuffDeck resumes the chat
    with `--continue <chat_id>` in the chat's own account profile and
    original folder. History detail has **IMPORT & RESUME**; `Ctrl+Shift+I`
    imports the latest CLI chat not open in a tab. A working account tab is
    never stopped; an idle or ended tab is replaced in one step. Chats are
    never copied between accounts.
19. **Desk button (v5).** One button opens the desk layout: BuffDeck left
    64%, right column 36% with 1-2 running Freebuff Desktop windows and a
    terminal (`foot`, class `buffdeck-desk`) between them. It launches the
    terminal when missing, launches Freebuff Desktop only when none runs,
    and reports a partial layout instead of failing.
20. **Easy ProjMap-compatible new project (v5).** One action creates
    `~/Projects/<name>` (or `PROJMAP_ROOT`) with ProjMap's exact files
    (`README.md`, `AGENTS.md`, `TODO.md`), git init + initial commit,
    `.freebuff/project-id` and `.freebuff/.gitignore`, registers it in
    `.projmap.json`, and opens it in the next free Deck tab:
    `buffdeck-msg new-project <name>` / `POST /ctl/new-project`. In-app
    button is PROJ-03.
21. **Tiling is optional (v5, D20).** The main flow never needs tiling:
    desktop threads are read read-only from disk and CLI chats are imported
    with full context. The desk button and pane toggle are comfort
    shortcuts; no task may make tiling a dependency.

## 2. Short answer

**Do not merge all three now. Keep three programs and join them with small,
typed contracts. BuffDeck becomes the single window for agents on Linux;
Lan Mouse stays the desktop fabric on both PCs; Freebuff Desktop stays the
vendor app and is used through read-only data plus open/handoff actions.**

Why:

- **BuffDeck = agent control plane.** Accounts, CLI tabs, history, stats,
  messages, rules/budgets, remote start/stop across PCs. Linux only. It does
  not move the pointer, share the clipboard, stream a window, or talk to the
  Freebuff Desktop cloud.
- **Lan Mouse = desktop fabric.** Shared input (Linux + Windows), clipboard,
  files over an encrypted link, and window/process handoff. It has no
  accounts, chats, or agent workflow. It is fine on its own; it only lacks a
  small local JSON interface so BuffDeck can show its state and ask it to
  act.
- **Freebuff Desktop = vendor desktop app.** Electron AppImage. Its threads
  are in the cloud; the local data is read-only metadata in
  `~/.config/freebuff-desktop`. BuffDeck cannot resume, edit, or control
  desktop threads, and must not write to its database. Keep it read-only:
  show desktop threads in BuffDeck, open them in the desktop app, and offer
  "continue in CLI" from their metadata.
- **Merge cost is high, value is mostly in the bridge.** The three parts
  differ in language/UI stack (GPUI, GTK/Win32, Electron), platform (Linux
  vs Windows), and trust model. A bridge gives one workflow in weeks; a
  merge is a packaging/UI rewrite that should only start if the bridge
  proves insufficient after real use.

**Standalone first, supercharged with Lan Mouse.** BuffDeck is complete
without Lan Mouse: accounts, CLI tabs, desktop threads, open/continue,
comfort, messages, pairing, remote control, and firewall rules for its own
ports all work with no Lan Mouse installed. Lan Mouse is an optional add-on.
When it is present, BuffDeck adds the DESKTOP LINK card, repair, send
window, push files, event notifications, and one-code provisioning. No
BuffDeck core flow may depend on Lan Mouse, and no Lan Mouse task may
depend on BuffDeck.

**Lan Mouse on its own?** Yes, it works on its own today, and BuffDeck works
on its own without it. The only missing piece for integration is the local
contract in section 5 (status JSON, event stream, file-send and handoff
actions). No rewrite.

**Freebuff Desktop beside the CLI tabs (v3 answer): a tiled native pane, not
a copy inside the window.** On Hyprland (Wayland), an Electron window cannot
be embedded inside a GPUI window. Embedding another web engine (CEF or
WebKitGTK) would add memory and lose the real desktop app. So BuffDeck
controls the real Freebuff Desktop window through Hyprland (`hyprctl`): one
key tiles it beside BuffDeck (which holds the CLI tabs), one key stashes it
in a hidden workspace, one key brings it back. It feels inside the app
(Deck control, status chip, quick switcher) with zero extra memory in
BuffDeck, no screen capture, and instant show/hide. Measured on this PC
(2026-12-17): Freebuff Desktop is 6 processes and about 2.0 GB of real
memory (one renderer alone about 1.3 GB); BuffDeck is about 141 MB. So run 1
desktop instance by default, allow a 2nd only by opt-in, and keep extra
accounts at 0 MB (not running) until swapped in.

**Many desktop accounts, 2 signed in (v3 answer).** Each desktop account
gets its own Electron profile folder. A warm pool holds at most 2 signed-in
accounts (active + optional standby). More accounts can be set up ("Ready"):
their credentials sit in the OS keyring (`secret-tool` exists on this PC),
not in BuffDeck files. Switching between the 2 warm accounts is instant
(show/stash, no relaunch, under 1 s). Switching to a cold account evicts one
warm account (close the app, sign out, clear its session) and signs in the
target. Freebuff Desktop sign-in looks browser-based (`freebuff.com/auth`
returns to `freebuff://auth/complete`), so a cold switch is instant only if
recon (DESK-01) proves saved credentials can complete that sign-in;
otherwise it is one click plus one quick sign-in step. This spec does not
promise instant sign-in for cold accounts. The default account is pinned
and is never signed out automatically. A session guard enforces the cap at
start, on every switch, on a slow timer, and on exit.

**Main flow first, single PC (v4 answer).** The main flow is the full setup
on this one PC: BuffDeck holds the CLI account tabs, Freebuff Desktop floats
in as a real tiled pane beside BuffDeck (62% / 38%), the folder is the
project, and the queue + away mode run the user's queued work for up to 12
hours. Nothing in that path needs a second PC, Lan Mouse, a paired peer, or
ProjMap. Multi-PC control, peer queues, and ProjMap are optional add-ons:
when absent or offline they show a quiet state and never block or break the
main flow.

**Default desk layout, set up and verified on this PC (v4).**
`scripts/buffdeck-desktop.sh toggle` (backed by `buffdeck --desktop-pane`)
tiles the running Freebuff Desktop window beside BuffDeck at 62% left / 38%
right, or stashes it in `special:desktop` and hands focus back to BuffDeck.
It was checked live on Hyprland 0.57.2: BuffDeck 858 px (62.35%) left,
Freebuff Desktop 518 px (37.65%) right on workspace 1, with the existing
`foot` terminal still a third tile to the right (`show` reports the region
split when other tiles share the workspace; with only the two windows the
split is screen-wide). The user's Hyprland config now has a dedicated
`~/.config/hypr/buffdeck.lua` keybinding, `SUPER + ALT + D` ("BuffDeck:
toggle Freebuff Desktop pane"), loaded by one `require("hypr.buffdeck")` line
in `~/.config/hypr/hyprland.lua`; a backup is at
`hyprland.lua.bak-buffdeck-20261217`. `hyprctl reload` reports no config
errors and the bind is registered.

**Unified project and ProjMap contract (v4).** `buffdeck-msg open-folder
<folder>` (route `POST /ctl/open-folder`) asks BuffDeck to start the lowest
free account tab in that folder and switch Deck to it. ProjMap already
checks `buffdeck-msg help` for `open-folder`, calls that command, reads
`buffdeck --fleet-json` account rows (`name`, `status`, `cwd`, `live`), and
resolves desktop data via `BUFFDECK_DESKTOP_HOME` then `~/Work/desktop`.
BuffDeck now matches that order (`BUFFDECK_DESKTOP_HOME` ->
`~/Work/desktop` when it has `state.json` -> `~/.config/freebuff-desktop`).
BuffDeck writes no ProjMap files.

**Queue and away mode (v4 answer).** Phase 5 (at the END of the task plan,
after the workspace/comfort and desktop-account work) adds a persistent
queue per account and project: add prompts now, one **Queue & Away** switch
runs them as tabs come idle, with a hard 12-hour cap, per-task timeout,
retry policy, consecutive-failure stop, existing budget guards, an optional
sleep inhibitor while away, a clear queue panel and countdown, restart
recovery, and a "while you were away" summary. The queue is local and works
with no peers; peer/project-manager queue hooks come last and stay optional.

**Merge later?** Possible, in stages: unified launcher, then one installer,
then (only if needed) one daemon/binary. Section 8 has the decision rules
and triggers. Phase 4 records the decision after two weeks of bridge use.

## 3. Today: what each system can do

Verified on 2026-12-17. Facts for Lan Mouse come from
`INTEGRATION-LAN-MOUSE.md` and the a2a notes (`lan-mouse`, `lan-mouse-buffdeck`).

### 3.1 BuffDeck (this repo)

| Area | Facts |
|---|---|
| Build | Rust + GPUI, Linux only, v0.2.0. 213 unit tests, 6 headless E2E suites, release build. |
| Screens | Deck (4 CLI account tabs, terminal scrollback/search/copy, AGENT MESSAGE panel, COMPARE, templates, launcher checklist), Fleet, Stats, History, Config, Messages. |
| CLI agents | Spawns the Freebuff CLI per account slot (default `~/.config/manicode/freebuff`, override `BUFFDECK_CLI_BIN`) in a PTY; 4 slots; resumes with `--continue`; turn-end auto-replies come from chat files. |
| Freebuff Desktop data | Read-only scan of `~/.config/freebuff-desktop` (`BUFFDECK_DESKTOP_HOME` override): `state.json`, project `project.json`, thread rows from each project's SQLite DB (up to 300 newest threads). Desktop threads appear in History, Stats, and Fleet as read-only cards. Conversation text stays in the cloud. |
| LAN Fleet | TCP 8791 HTTP (`GET /fleet`), UDP 8790 discovery, sharing off by default, optional prompt/title hiding. |
| Pairing and trust | 6-digit one-time code (5 min) via CONFIG/CLI; per-peer HMAC-SHA256 key in `peers.json` (0600); trust `status` / `messages` / `control`; approval queue for control (on by default, in memory); 5 s per-peer rate limit. |
| Signed endpoints | `POST /msg`, `/msg-reply`, `/msg-file`, `/ctl-action`, `/pair/complete`. Unpaired = 403. |
| Messages | Threads, follow-ups, teams, broadcasts, templates, attachments (5 x 25 MB, inbox mode 0600, 7-day cleanup), offline queue, saved log (`messages.json`), typed log states including action rows. |
| Local control | Loopback HTTP control server, random port + token in `<buffdeck_home>/ctl.env` (0600); helper CLI `buffdeck-msg` (`list`, `ask`, `send`, `reply`, `retry`, `cancel`, `send-now`, `pair-show`, `pair`, `team`, `--file`, `--template`). |
| Remote control | Signed `POST /ctl-action`: `start`, `restart`, `stop`, `cancel-message`; CONTROL trust, approval, re-check at APPROVE; actions run on a worker thread; result toasts and log rows. |
| Workflow | Rules (idle/ended/daily), budgets + alerts, digest, compare, backup/reset, templates, UI scale 90/100/110/125% (buttons, pills, inputs, icons, headers, terminal text and cells), `reduce_motion` preference. |
| Not present | Pointer/keyboard/clipboard sharing, file streaming, window streaming, launching or controlling Freebuff Desktop, Windows UI. |

### 3.2 Freebuff Desktop and Freebuff CLI

| Area | Facts |
|---|---|
| Desktop app | Electron AppImage at `~/.local/bin/freebuff.AppImage`. Running processes use `/tmp/.mount_freebu8eXXIu/freebuff` with `--user-data-dir=/home/bindles/.config/Freebuff`. |
| Desktop app window | Hyprland 0.57.2 on Wayland. Running window: class `codebuff-freebuff-desktop`, workspace 311, size 1706x1056. BuffDeck window: class `buffdeck`, workspace 1. `hyprctl clients -j` works; a special workspace is already in use (`special:minimized`). |
| Desktop app profile | `~/.config/Freebuff` (235 MB; Electron profile: `Cookies` 0600, Local Storage, companion files). The app's thread data is `~/.config/freebuff-desktop` (52 GB; read-only for BuffDeck). |
| Desktop app memory | 6 processes, about 2,086 MB total (PSS): GPU 229 MB, renderers 11 + 514 + 1,315 MB, utilities 17 MB. BuffDeck: about 141 MB PSS. |
| Desktop app auth | `freebuff://` routes found in `app.asar`: `freebuff://auth/complete` (sign-in callback; also `https://freebuff.com/auth/complete`), `freebuff://user`, `freebuff://agentic-lab?skillId=...`. No thread-open route found yet. Sign-in is browser-based and completes through the deep link; login token key `freebuff-login-token`. |
| Desktop entry | `~/.local/share/applications/freebuff.desktop`: `Exec=/home/bindles/.local/bin/freebuff.AppImage %U`, `MimeType=x-scheme-handler/freebuff;`. `xdg-mime query default x-scheme-handler/freebuff` prints `freebuff.desktop`, so the `freebuff://` URL scheme is registered. Whether a URL can open a specific thread is **not known yet** (task DB-01). |
| Desktop data | BuffDeck reads `~/.config/freebuff-desktop` (metadata + SQLite thread rows). Full conversations live in the vendor cloud; no local API or CLI was found for desktop threads (recon task DB-01). |
| CLI | One binary, `config::cli_bin()` (`BUFFDECK_CLI_BIN` or `~/.config/manicode/freebuff`). Each slot has its own profile config folder (`config::profile_config_dir`: slot 1 uses `~/.config/manicode`; slots 2-4 use `~/.config/buffdeck/profiles/account-N/freebuff`). BuffDeck drives the CLI through a PTY and reads its chat logs. |
| Other desktop entries seen | `freebuff-plus.desktop` (labelled "Freebuff dashboard, resume, and stats (third option)"; a separate helper seen on this PC) and `omarchy-agent-freebuff.desktop` (CLI in a terminal). Observation only; not part of this plan. |

### 3.3 Lan Mouse (Linux `/home/bindles/Work/lan-mouse`, Windows PC)

| Area | Facts |
|---|---|
| Build | Rust workspace: daemon/CLI, GTK viewer on Linux, Win32 viewer on Windows, `lan-mouse-ui` (GPUI settings on Linux), `lan-mouse-ipc`. |
| Network | UDP 4242 DTLS input; TCP 4242 TLS clipboard/files; UDP 4243 handoff offers; TCP 4243 TLS handoff session. |
| Trust | Self-signed cert `lan-mouse.pem`; SHA-256 fingerprints authorized in `config.toml`. |
| Features | Mouse/keyboard/wheel/click sharing (release hotkey `Ctrl+Shift+Super+Alt`); clipboard text/HTML/RTF/PNG/file lists; files stream over TLS 4242 to `Downloads/Lan Mouse` (default 2 GB auto limit, safe names, percent-encoded URIs, desktop note on Linux); window handoff with allow list (`handoff.toml`), JPEG stream (default 82 quality, 20 fps), remote input, **Send back**, process stays on the source PC; autostart (systemd user units on Linux, Run key + Scheduled Task on Windows); `handoff ensure`. |
| Local control | `lan-mouse cli ...` over an IPC socket (Unix socket on Linux, loopback TCP on Windows), `lan-mouse handoff ...` CLI. No JSON status command and no event stream for other apps yet. |
| Current PCs | Linux `bindles-alienware-aurorar13` 10.0.0.157; Windows `ASUS-TUF-Z790` 10.0.0.184. Linux is right of Windows. Paired and live (mouse/keyboard, clipboard, Linux-to-Windows file send, Linux-to-Windows handoff connect). Pending human tests are listed in the `lan-mouse` a2a note (Windows receive, Windows-to-Linux file/handoff, drag-to-edge, Ctrl-drag, reconnect). |

## 4. Gaps that cause the user's pain

| Pain | Cause today | Covered by |
|---|---|---|
| Moving between Freebuff Desktop and CLI/BuffDeck all day | BuffDeck cannot show or open a desktop thread's live place; desktop is a separate window on another workspace; desktop rows are read-only text in History. | DB-01, WD-01, WD-02, DESK-02, DESK-04 |
| "Too zoomed out" reading | Default scale is 100%, many labels are 9-11.5 px, cards and panels keep fixed sizes while only widgets/terminal scale; no focus mode; switching apps also switches zoom and layout. | UX-00, WD-03 |
| Too many windows and clicks to control agents | Start/prompt in Deck, watch status in Fleet, check desktop work in the Desktop app, look at messages in Messages. No single quick switcher over CLI tabs, desktop threads, PCs, and threads. | WD-02, PAIR-01..03 |
| No desktop-fabric control | Lan Mouse has no JSON status/event interface; BuffDeck cannot see link state or ask Lan Mouse to repair/send. | LM-01, LM-02, LM-03, BD-01..03, EVT-01 |
| Two pairing flows and two firewall setups | BuffDeck has its own 6-digit pairing + HMAC keys; Lan Mouse has cert fingerprints in `config.toml`; ports 8790/8791 and 4242/4243 are opened separately. | PAIR-01..03 |
| Desktop threads cannot be resumed or controlled | Desktop conversations stay in the cloud; local data is metadata only; writing the DB is unsafe and unsupported. | DB-01 (recon), WD-01 (open in desktop / continue in CLI) |
| "All three" is not one system across PCs | BuffDeck is Linux only; Windows has only Lan Mouse. No shared vocabulary for link state. | WIN-01, UX-01, MERGE-01 |
| Lan Mouse is not installed on some PCs | A bridge-only design would leave BuffDeck with dead buttons or missing flows | R9, D9, STAND-01, absent-case tests in BD-01..03, EVT-01, PAIR-01..03, WD-02 |
| Going back and forth between BuffDeck and Freebuff Desktop | Desktop is a separate window on another workspace (311 vs 1); no one-key tile/stash from BuffDeck. | DESK-01, DESK-02, DESK-04 |
| Many desktop accounts but memory and vendor session limits | Each running desktop instance costs about 2 GB; more than 2 signed-in desktop accounts are not allowed. | DESK-01, DESK-03, DESK-04, DESK-05 |

## 5. Target shape: one desk, three layers, one contract

```
 LINUX PC                                            WINDOWS PC
 +-----------------------------------------+         +---------------------------+
 |  BuffDeck (single window, control plane) |         |  Freebuff CLI / Desktop    |
 |  Deck | Fleet | Stats | History | Config |         |  (agents on that PC)       |
 |  Messages                                |         |  Lan Mouse daemon          |
 |     |  local contract                    |         |  (Win32 viewer, service)   |
 |  Lan Mouse daemon (optional add-on)      |         |                           |
 |  Freebuff CLI tabs (4 PTYs)              |         +---------------------------+ 
 |  Freebuff Desktop app (vendor, Electron) |              ^        ^
 |  Freebuff Desktop data (read-only)       |              |        |
 +-----------------------------------------+              |        |
        |  LAN: signed HTTP 8791 + UDP 8790 (BuffDeck)    |        |
        |  LAN: DTLS 4242 input, TLS 4242 files,          |        |
        |       UDP/TCP 4243 window handoff (Lan Mouse) ---+--------+
        v
   agent2agent hub (a2a): shared notes + messages between agents
```

Lan Mouse is optional in this picture. Without it, BuffDeck still runs
everything on the Linux PC and talks to other BuffDeck PCs over 8790/8791.
The Freebuff Desktop window can sit tiled beside BuffDeck or stashed in a
Hyprland special workspace, controlled from BuffDeck (Layer C2).

### Standalone and supercharged modes

| Capability | Without Lan Mouse (standalone) | With Lan Mouse (supercharged) |
|---|---|---|
| Accounts, CLI tabs, templates, compare | Works | Works |
| Desktop threads in History, Stats, Deck strip | Works | Works |
| Freebuff Desktop pane (tile beside / stash) | Works (Hyprland; no Lan Mouse) | Works |
| Desktop accounts (max 2 signed in, many Ready) | Works | Works |
| Open in Freebuff Desktop / Continue in CLI | Works | Works |
| Comfort preset, Focus mode, quick switcher | Works | Works, plus repair/send entries |
| Messages, attachment inbox, remote control, pairing | Works (ports 8790/8791) | Works |
| Firewall helper and doctor | BuffDeck ports 8790/8791 only | Adds 4242/4243 |
| DESKTOP LINK card | Quiet one-line "Lan Mouse not installed (optional)" note; no buttons | Live status + **Fix connection** |
| Send window, Push files, SEND TO OTHER PC | Hidden | Shown and active |
| Lan Mouse event notifications | None; no polling | Events or poll fallback |
| One-code provisioning of Lan Mouse | Skipped quietly | Runs when both PCs have Lan Mouse |

Rule: Lan Mouse-only controls are hidden when the CLI is absent. The only
trace is a quiet, non-blocking note that Lan Mouse is optional and not
installed. No toast, no error, no disabled button that does nothing.

### Layer A - Lan Mouse local contract (optional add-on; Lan Mouse repo, owned by Lan Mouse)

This layer is optional for BuffDeck. If Lan Mouse is not installed, Layer A
is simply absent and BuffDeck runs in standalone mode.

From `INTEGRATION-LAN-MOUSE.md`:

1. `lan-mouse status --json` - schema version `1`; fields: `schema`,
   `version`, `services {mouse_active, handoff_active}`, `peer {name, ip,
   edge}`, `input {connected}`, `data_link {connected}`, `transfer {state,
   direction, items, bytes, path}`, `handoff {active, title, peer, allow,
   edge}`, `installed_ok`. Must exit 0 when services are down where possible
   and never hang (add `--timeout` guidance: caller uses 1.5-2 s).
2. `lan-mouse events --json` - newline-delimited JSON, one process, no new
   port. Events: `link_up`, `link_down`, `file_sent`, `file_received`,
   `handoff_started`, `handoff_ended`, `handoff_failed`. Clean exit on
   SIGTERM.
3. Actions (argv, no shell):
   - `lan-mouse handoff ensure` (already exists; repair link/autostart)
   - `lan-mouse handoff list` (allowed windows/allow list; exact flags fixed
     in LM-01/LM-03 work)
   - `lan-mouse handoff send --address <addr> --peer <peer>` (exists per
     draft; exact flag names verified in LM-01)
   - `lan-mouse files send --path <p> --peer <ip>` (new, LM-03)
   - `lan-mouse cli authorize-key <name> <fp>`, `add-client`, `activate`,
     `save-config` (existing; used by PAIR-02)

Rules: local IPC/CLI only; Unix socket 0600 on Linux, loopback on Windows;
no secrets in output; status JSON never includes private keys.

### Layer B - BuffDeck control plane changes (this repo)

Standalone rule: `desktop_link.rs` is additive. BuffDeck finds the CLI via
`BUFFDECK_LAN_MOUSE_BIN` (test/override; empty or a missing path means
absent), else `lan-mouse` on `PATH`. When it is absent, the module reports
`Absent` and does no work: no polling, no events, no toasts. Fleet shows the
quiet optional note and Lan Mouse buttons are hidden. No other BuffDeck
module imports or calls `desktop_link.rs` for core flows.

New module `src/desktop_link.rs` (no UI, pure logic + CLI runner):

- Runs `lan-mouse status --json` on a worker thread, caches the parsed
  result, and reports `absent`, `down`, `waiting`, `connected`.
- Runs allow-listed Lan Mouse actions with argv arrays (never `sh -c`),
  3 s timeout, structured result.
- Optional event subscriber (EVT-01) with a poll fallback: reads NDJSON from
  `lan-mouse events --json` if available, else polls `status --json` every
  few seconds.

UI (Fleet, plus the Deck DESKTOP strip in WD-02):

- **DESKTOP LINK** card: one row for this PC's Lan Mouse state (installed,
  running, connected, peer, edge, last transfer), one **Fix connection**
  button (`handoff ensure`), **Send window...**, **Push files...**. When the
  CLI is missing: quiet one-line "Lan Mouse not installed (optional)" note,
  no Lan Mouse buttons, no polling.
- New requests and results use the existing toast + message-log action row
  pattern (same as remote control). Actions run off the UI thread.

Local control additions:

- Loopback routes `GET /ctl/desktop-link` (cached status JSON) and
  `POST /ctl/desktop-link/action` (allow-list: `repair`, `send-window`,
  `send-files`, require local token like every `/ctl/*` route). When Lan
  Mouse is absent, the GET route returns `{state: "absent"}` and actions
  return a clear "Lan Mouse not installed" error without side effects.
- Helper CLI: `buffdeck-msg desktop status | repair | send-window <target>
  | send-files <path> --peer <ip>`.

Trust boundary stays: Lan Mouse actions are local to this PC and triggered
by the user; they do not let a remote PC run anything new. BuffDeck's
existing trust/approval checks for `/ctl-action` are unchanged.

### Layer C - Freebuff Desktop and CLI in one workspace (this repo)

Honest limits first: BuffDeck cannot read desktop conversation text, cannot
write desktop threads, and does not have a desktop control API today. The
bridge is:

1. **See desktop work in BuffDeck.** Already scanned: desktop threads with
   title, project, folder, model/effort, outcome, state, times, branch when
   present. Add them prominently: a **DESKTOP** strip on Deck (active/recent
   desktop threads, WD-02) next to CLI tabs; desktop threads stay in History
   and Stats.
2. **Open in Freebuff Desktop.** One click on a desktop thread tries the
   best method found by DB-01 in this order: a `freebuff://` deep link for
   that thread if the app supports one; else focus the running window if
   the window manager exposes it; else launch the app via the desktop entry.
   Never writes to the desktop data folder.
3. **Continue in CLI.** One click opens the Deck with a new CLI prompt
   prefilled for that project folder: "Continue the Freebuff Desktop thread
   '<title>' in <folder>. Last prompt: <last prompt>." The user edits and
   sends. The desktop thread is not modified. (This is a proposal; it needs
   the user's yes/no in section 13.)
4. **Comfortable single window.** Comfort scale preset, focus mode, larger
   default text, fewer panels, and a quick switcher (`Ctrl+K`) that reaches
   desktop threads, CLI tabs, PCs, and message threads (WD-03, WD-02).
5. **Window handoff to the other PC (only when Lan Mouse is installed).**
   From Fleet/Deck, Lan Mouse can hand off a window (including BuffDeck or
   Freebuff Desktop) to the other PC. The process stays on the source PC;
   the user keeps working from the other screen with keyboard/mouse input
   forwarded. This is the "window / process share" path and needs no new
   protocol beyond LM-02/LM-03.

### Layer C2 - Freebuff Desktop pane and desktop accounts (this repo, v3)

#### C2.1 Desktop pane (tile beside, stash, toggle)

Design summary; DESK-02 is the implementation contract. If they differ, the
card wins and this section is updated.

Why not embedded in the window: Hyprland is Wayland; a Wayland client cannot
embed another app's surface. Reparenting Electron through XWayland is
fragile and Chromium does not support it. A second web engine (CEF or
WebKitGTK) adds hundreds of MB and loses the real desktop app. So the pane
is the real Freebuff Desktop window, placed by Hyprland and controlled from
BuffDeck (`src/desktop_pane.rs`).

- Hyprland detection: `HYPRLAND_INSTANCE_SIGNATURE` is set and `hyprctl` is
  in `PATH` (test override `BUFFDECK_HYPRCTL_BIN` points to a fake script;
  missing path = no Hyprland). Not Hyprland: launch only when no Freebuff Desktop process is running (never a second instance), quiet hint.
- Window lookup: `hyprctl clients -j`, class `codebuff-freebuff-desktop`,
  matched to the account's profile folder from `--user-data-dir` in
  `/proc/<pid>/cmdline`.
- Per-account windows (2 warm max): only the active account's window sits
  beside BuffDeck; the standby's window stays hidden in `special:desktop`
  (still running). `stash`, `show_beside`, `toggle`, and `focus` act on the
  active account's window only, matched by pid/profile; `toggle` never
  reveals two windows. A warm swap moves the old active window to
  `special:desktop` and the new active window beside BuffDeck (two
  dispatches).
- `show`: launch the active profile if closed; move its window next to
  BuffDeck; make sure it is tiled (disable float), swap it to the right of
  BuffDeck if dwindle placed it left, apply the split ratio, and focus
  BuffDeck again. `stash` moves it to `special:desktop` silently and closes
  that special workspace if it was open. `toggle` = beside -> stash; closed
  / separate / stashed -> show.
- Exact commands on Hyprland 0.57.2 (verified live 2026-12-17):
  `hyprctl dispatch '<lua expression>'` with `hl.dsp.focus({ window =
  "address:..." })`, `hl.dsp.window.move({ workspace = "...", window =
  "address:...", follow = false })`, `hl.dsp.window.float({ window,
  action = "disable" })`, `hl.dsp.window.swap({ window, target })`,
  `hl.dsp.layout("splitratio 1.2400 exact")`, and
  `hl.dsp.workspace.toggle_special("desktop")`. `splitratio` in dwindle is
  `2 x first-child fraction`, so 62/38 with BuffDeck first is `1.24 exact`
  (0.76 if BuffDeck is the second child), not 1.63. `BUFFDECK_DESKTOP_RATIO`
  stays a left/right ratio (default 1.6316) and the module converts it.
  `hyprctl dispatch` prints `warning:`/`error:` for rejected dispatches but
  still exits 0, so only output `ok` counts as success.
- Workspace 1 can already hold other tiled windows (for example a `foot`
  terminal). The pane never closes, moves, or hides them: the 62/38 split is
  exact for the BuffDeck + Freebuff Desktop split, and the message says when
  other tiled windows share the workspace.   With only those two windows the
  split is screen-wide. BuffDeck keeps focus. If the split drifts (for
  example after a manual resize or a compositor reload), running `show`
  again restores 62/38; `toggle` from `beside` stashes instead.
- Runtime `hyprctl dispatch` commands only; task code never edits the user's
  Hyprland config. The one-time default keybinding setup in v4 was requested
  by the user (`~/.config/hypr/buffdeck.lua`, one `require` line in
  `hyprland.lua`, backup kept): `SUPER + ALT + D` runs
  `scripts/buffdeck-desktop.sh toggle` (in-app key/chip: DESK-04). The CLI
  surface is `buffdeck --desktop-pane <status|show|stash|toggle> [--json]`
  and `scripts/buffdeck-desktop.sh <action>`.
- Deck header chip: **Beside**, **Stashed**, **Closed**, **Unavailable**.
  Refreshed on demand; refresh interval no shorter than 2 s; no timer when
  the pane is closed.
- Deck holds the CLI tabs, so the desktop window beside BuffDeck is tiled
  with the CLI tabs.

#### C2.2 Desktop accounts and sessions (max 2 signed in)

Design summary; DESK-03 is the implementation contract.

- Two modules, one state owner: `desktop_accounts.rs` holds the account
  book (label, email, profile folder, pinned flag, optional keyring
  reference). `desktop_sessions.rs` owns the single state type
  (`DesktopAccountState`: SignedInActive, Standby, Ready, NotSetUp), the
  session detector, the warm pool, and the guard. The UI reads only
  `desktop_sessions` snapshots.
- Profile folders: slot 0 keeps the existing `~/.config/Freebuff` profile
  (pinned by default). Extra accounts get
  `<buffdeck_home>/desktop-accounts/<id>/` (0700) and launch as
  `freebuff.AppImage --user-data-dir=<profile>`. BuffDeck never writes to
  `~/.config/freebuff-desktop`. It clears files inside a profile only to
  sign out an evicted account, and only after every process for that
  profile has exited.
- Hard cap: `MAX_SIGNED_IN_DESKTOP = 2` in `desktop_sessions.rs`. Settings
  offer 1 (default) or 2 (opt-in); no 3+ choice. Default: 1 instance running
  (about 2 GB).
- States in the UI: **Signed in** (active), **Standby (signed in)** (the
  optional 2nd), **Ready (not signed in)** (credentials held or sign-in
  needed; no process, 0 MB), **Not set up**.
- Warm swap: stash the active window, show the standby window; no relaunch
  (target under 1 s).
- Cold swap (third or later account): honest limit first - a cold swap is
  instant only if the normal sign-in can use saved credentials (DESK-01
  proves this). Otherwise it is one click plus one quick sign-in step.
  Steps: show which account will be signed out (confirm before signing out
  a pinned or active account); pick the least-recently-used non-active,
  non-pinned warm account; SIGTERM its main pid; wait until every process
  with that `--user-data-dir` has exited (up to 5 s, then SIGKILL); clear
  its session files; verify no session remains; launch the target profile
  and sign in (if the user must finish, show "Sign in to finish"). UI
  feedback starts immediately; click-to-window or click-to-sign-in-prompt
  target is under 5 s. Never bypass vendor sign-in; never copy tokens.
- Sign-in completion and identity: DESK-01 defines how BuffDeck detects a
  finished sign-in in a profile without reading secret values (for example
  session-file presence plus the email the user confirms or the app shows).
  "Set up account" opens a fresh profile with the app's normal sign-in. If
  the pool is full, the user first picks the account to sign out (pinned
  rules apply). The existing `freebuff://` MIME handler points at the
  default profile (`Exec=freebuff.AppImage %U` with no `--user-data-dir`),
  so a browser callback may reach the wrong instance for a secondary
  profile; DESK-01 tests how a secondary profile completes browser sign-in
  and the spec records the workable method or the manual step.
- Pinning: the default account and any account the user pins are never
  auto-evicted. Automatic sign-out (standby idle/exit, guard cleanup) picks
  only non-pinned accounts; signing out a pinned or active account asks the
  user first and names the account.
- Credentials: OS keyring only (`secret-tool` is on this PC), opt-in.
  Never plaintext; never in config, logs, backups, History exports,
  messages, or pushed files.
- Guard: runs at start, on every switch, on exit, and on a slow timer while
  BuffDeck runs (every 60 s or more). It counts profiles with a session or a
  running instance. If more than 2 (crash, manual launch with an extra
  profile, old data), it signs out and clears the extras (non-pinned first;
  ask before a pinned one), logs one action row, and shows one quiet notice.
  Standby auto sign-out: on BuffDeck exit and after 30 min idle (default
  on; configurable). Removing an account clears its profile after
  confirmation.
- Honest labels: never label a cold account "Signed in". The abstraction is
  one-click switching, not a false state.

#### C3 - Multiple chats per account (v7)

- **Pool:** `MAX_CHAT_TABS = 12` = 4 primaries (tabs 0-3, primary tab of
  account N is tab N) + `EXTRA_CHAT_TABS = 2` extra chats per account
  (tabs 4-11: account 0 gets 4-5, account 1 gets 6-7, and so on). Helpers
  `tab_account(tab)`, `account_tabs(account)` and `is_primary_tab(tab)` in
  `src/config.rs` are the only mapping code. `live_inflight`, `sessions`,
  `live`, `term_focus`, `login_auto`, `live_state`, restore/ui-state slots
  and the terminal UI arrays are sized `MAX_CHAT_TABS`.
- **Primary invariants:** Fleet snapshot, `buffdeck-msg ask`, message
  routing, agent mailbox, delivery injections, rules and remote control
  use the account index (= primary tab). Extra chats never change the
  fleet schema or the message protocol. A message for an account whose
  primary is not running is typed into a live extra chat of that account;
  a finished turn completes the auto-reply from any tab of the account.
- **Speed and lightness:** every chat tab is a live PTY (no relaunch, no
  session resume on switch; switch is a state change plus focus, under one
  frame). Unused chat slots have no process and no timer; closing a chat
  ends its process and clears its slot. Hard cap of 12 chats per PC keeps
  process count and memory bounded (no idle extra processes for accounts
  that do not use extra chats).
- **UI:** 4 account cards stay on top (click selects the account; the
  card shows a `+N` badge when the account has extra chats). A slim **CHATS**
  strip under the tab bar shows the active account's chips: primary `Main`
  plus open extra chats (status dot, title, `×` close) and `+ NEW CHAT`.
  The sidebar `NOW` / `AGENT TREE` / `PULSE` panels follow the active chat.
- **Shortcuts:** `Alt+N` = new chat in the active account (opens in the
  active chat's folder, or the current folder when no chat is live);
  `Alt+Left` / `Alt+Right` = previous / next open chat; `Alt+1..4` = select
  account (keeps that account's last active chat).
- **Import and open-folder:** History **IMPORT & RESUME** replaces an idle
  primary; if the primary is working it opens in a free extra chat tab
  (refused only when all 3 chats of the account are full).
  `buffdeck-msg open-folder` fills free primaries first, then free extra
  chat tabs (active account first). Restore saves each chat tab's slot,
  folder and chat id separately.

#### C2.3 Speed and memory budgets

| Item | Budget | How measured |
|---|---|---|
| BuffDeck memory added by pane + accounts | 20 MB PSS or less at idle | `/proc/<pid>/smaps_rollup` before/after (DESK-05) |
| No extra web engine or capture | Zero extra renderer/GPU processes from BuffDeck | `ps` process count before/after |
| Warm stash/show | under 100 ms | timestamp around `hyprctl dispatch` + visible check |
| Warm account swap | under 1 s (target 300 ms) | same |
| Status refresh | on demand; interval no shorter than 2 s; no timer when pane is closed | code test with fake clock |
| Cold swap feedback | click-to-window (saved sign-in works) or click-to-sign-in-prompt: under 5 s | timestamp around evict + launch |
| Running desktop instances | 1 by default; 2 only by opt-in; cold accounts 0 | process count |
| Visible desktop tiles beside BuffDeck | 1 (plus an optional 2nd signed-in account hidden in `special:desktop`) | `hyprctl clients -j` + account state |
| Default split (BuffDeck left / desktop right) | 62% / 38% (dwindle `splitratio 1.24 exact` when BuffDeck is first) | window geometry from `clients -j` |
| Desktop app baseline on this PC | about 2,086 MB PSS (6 processes; renderer 1,315 MB) | measured 2026-12-17 |
| BuffDeck baseline | about 141 MB PSS | measured 2026-12-17 |

#### C4 - Brain mode: one connected CLI account as workspace brain (v8)

- **Idea:** one signed-in CLI account runs a reserved **brain chat** and
  coordinates the other account chats and projects through `buffdeck-msg`.
  It uses the existing CLI login: no new LLM backend, API key, daemon or
  network path (D25, D32).
- **Account choice:** only a **signed-in** account can be chosen; the
  dialog chips and `brain_enable` refuse a logged-out account with a clear
  toast/note (never start login automation by accident).
- **Reserved chat tab:** the brain uses the **first extra chat tab** of the
  chosen account (`brain_tab_for(account)` = tab 4 for a1, 6 for a2, 8 for
  a3, 10 for a4). The primary stays free for `ask`, Fleet, mailbox and
  routing. While the brain is on, the reserved tab is skipped by
  `free_account_tab`, the `open-folder` free list and busy-primary History
  import; closing the brain tab ends its process like any chat.
- **Replies return to the sender chat:** every CLI tab gets `BUFFDECK_TAB`
  (0-based tab index; extra chats send it as `from_tab` with `ask`/`send`).
  A message sent from the brain tab (or any extra chat) gets late answers
  and `send` replies typed back into that same tab (`Origin::LocalTab`,
  `Injection.tab`), not into the account primary; primary-chat behavior is
  unchanged.
- **Office folder:** `<buffdeck_home>/brain`, with an `AGENTS.md` playbook
  (written/updated by `brain::ensure_office`) that states the prompt
  prefixes, tools (`list`, `ask`/`send`, `open-folder`, `new-project`,
  `projmap`, `send-to-pc`, `brain ...`), rules and hard stops: never print
  or store secrets, never edit vendor folders or BuffDeck's own config.
- **Prompts:** single-line, so bracketed paste is never required:
  `[BuffDeck brain · user] <instruction> State: account ...; away on|off;
  sleeping yes|no; live chats: ...; projects: ...` and
  `[BuffDeck brain · away tick #N] Away mode is on: the user is gone. ...
  run: buffdeck-msg brain idle ...`. Delivery reuses `control::TabPhase` /
  `control::delivery_action` and runs only when the brain tab is alive, idle
  (never while working), not on a login screen, in the brain folder and no
  other prompt waits.
- **Brain surface:** `POST /ctl/brain` and `buffdeck-msg brain status |
  on [aN] | off | start | ask <text> | away on|off | idle | wake`. `status`
  returns the app's snapshot; other actions queue for the app tick. The
  brain itself calls `brain idle` (pause away ticks), `brain wake`, `ask`,
  etc. from its tab with `buffdeck-msg` on PATH and `BUFFDECK_SLOT` set.
- **Away mode:** runtime only, off at every start. Turning it on enables
  the brain if needed and starts the brain chat quietly once; while away is
  on, the brain chat is alive, idle and ready, the app queues one away tick
  every `brain_interval_secs` (default 45 s, clamp 5-3600; debug env
  `BUFFDECK_BRAIN_TICK_MS` >= 50 for tests). `brain idle` sets sleeping and
  pauses ticks until an ask or `brain wake` (a delivered user instruction
  also clears sleep, even if a stale idle landed just after the ask);
  closing the brain tab, turning brain off, or away off clears pending ticks
  and stops ticks. Away on starts (or restarts a dead) brain chat once
  without dropping away; if an auto-started brain chat ends, away turns off
  with a note instead of hanging silently. Quiet brain starts do not
  overwrite `last_cwd` or show the generic new-chat toast; after telling the
  brain from the dialog the terminal gets focus.
- **UI:** **BRAIN** chip in the CHATS strip (dot, optional `AWAY`/`IDLE`
  badge); click or `Ctrl+Shift+B` opens the Brain dialog: account chips,
  live status, reserved tab, office folder, instruction input + **SEND**,
  **OPEN BRAIN** / **USE AS BRAIN**, **AWAY: ON/OFF**, **TURN OFF**,
  **CLOSE**. The dialog is closed by Esc or backdrop; global shortcuts are
  ignored while it is open. Actions: `open-brain`, `brain-away`.
- **Settings:** `brain_enabled` (false), `brain_account` (0),
  `brain_interval_secs` (45); loaded values are clamped. Turning the brain
  off leaves the brain chat running as a normal chat.

#### C5 - v9: reliable sign-in, chat takeover, prompt reuse, assistant auto account (v9)

- **Sign-in reliability:** login detection covers every CLI stage: the
  "Press ENTER to login" prompt, the wrapped link screen, "Waiting for
  login...", plain `freebuff login` output, and timeout/error screens.
  `login_url` joins URL rows wrapped at `/`, `?`, `&`, `=` or by a plain
  terminal hard wrap, so the auth code is complete. BuffDeck presses Enter
  with fast retries (1.3 s, 5 tries), emits one Stuck notice, then keeps slow
  retries (5.2 s) instead of stopping forever.
- **Browser fallback:** `spawn_open_url` tries a chain of openers on a worker
  thread (`xdg-open`, `gio open`, `$BROWSER`, `sensible-browser`,
  `x-www-browser`, common desktop browsers), skipping missing or failing ones.
  Once a login stage is on screen, a sign-in bar above the terminal shows
  the full link (when printed) and **OPEN LINK**, **COPY LINK**, **RETRY**
  (fresh login modal) and **CLI LOGIN**; a browser is never required for
  BuffDeck to show or copy the link.
- **Plain CLI fallback:** after the fast retry cap, if the TUI prompt is still
  stuck BuffDeck switches the tab by itself to plain `freebuff login` (also
  available as the **CLI LOGIN** button). Plain login prints the URL as text,
  BuffDeck opens it, and when `credentials.json` arrives it replaces the
  fallback tab with the normal CLI automatically (same cwd/profile).
- **Take over an external chat:** `history::chat_external_pid` exposes the
  outside Freebuff/Codebuff CLI pid that owns a chat log;
  `history::stop_external_cli` sends SIGTERM, waits up to 1.2 s, then SIGKILL,
  waiting up to 0.8 s, and only signals while `/proc/<pid>/cmdline` still
  looks like Freebuff/Codebuff. History labels such a chat `IN ANOTHER
  TERMINAL`, shows **TAKE OVER CHAT**, and import stops that process before
  resuming with `--continue`; if it cannot stop, a clear toast gives the pid.
- **Prompt reuse:** History prompt rows get per-prompt **COPY** and **USE**
  buttons, plus **COPY ALL**. **USE** loads the prompt into the Deck AGENT
  MESSAGE input, targets that chat's account, and switches to Deck for edit,
  combine, and send.
- **More productivity detail:** History detail adds an `EFFICIENCY · AVERAGE
  PER STEP` strip (tokens / step, tools / step, time / step); Stats adds a
  `TODAY BY ACCOUNT` horizontal bar card from `today_tokens_by_slot`.
- **Assistant auto account:** `brain_auto` (default false), Brain dialog
  **AUTO** chip (`brain-acc-auto`), and `buffdeck-msg brain on auto`. AUTO
  picks the signed-in account with the lowest prompt tokens used today (ties
  go to the lowest account number) when the brain is enabled; a manual pick
  clears it. `brain status` reports `auto` and `[auto: lowest usage today]`.
  The brain stays a normal chat on the chosen account's CLI login and quota;
  AUTO uses today's tokens as a free-usage proxy and does not query provider
  quota. No new service, key, or dedicated folder app.
- **Deliberately unchanged:** 4 accounts x 3 chats, `Alt+1..4` / `Alt+N` /
  `Alt+Left|Right`, CHATS strip; no automatic cross-PC sync of settings,
  chats, or logins (install with `scripts/install.sh` per PC). Max/Ultra is
  the CLI's `/reasoning`/`/effort`/`/think` request, model-dependent and
  server-clamped; BuffDeck adds no higher level.

#### C6 - v10: opt-in prompt queue, local spelling fix, free undo (v10)

- **Intent:** give the user a Freebuff Desktop-style prompt queue that holds
  prompts until the current turn ends, with edit/reorder/delete, hold/resume,
  local spelling fix, and a free exact undo. It is opt-in; terminal typing
  stays the default.
- **Opt-in and layout:** `queue_enabled` (default false) gates delivery.
  `PANEL_IDS` is 5 panels: `["queue", "message", "now", "agents", "pulse"]`;
  layout version 3 inserts PROMPT QUEUE at the top (collapsed by default),
  and `queue_enabled` or `queue_enable(true)` opens it; the queue body and
  the CONFIG card both explain queue vs direct typing. Chat chips show `Q<n>`
  when that tab has queued prompts. A `toggle-queue` action exists without a
  key.
- **Model:** `src/queue.rs`: per-tab `PromptQueue` (12 chat tabs), max 20
  prompts, 8000 chars each, single-line text; items `{id, text, undo}`,
  `paused`, runtime `next_id`/`inflight`. Operations: add, edit (captures
  undo snapshot), reorder up/down/to, delete, clear, pause, fix one/all,
  undo one/all, take_head, turn_ready. Saved in `<BUFFDECK_HOME>/prompt_queue.json`
  through a temp file and rename on each change; runtime markers are not
  saved. Restore keeps items/pause/undo, clears `inflight`. Closing a chat
  tab or starting/ending a session clears that tab's runtime state; closing
  a chat tab drops its queued prompts; clean shutdown preserves queues.
  Queue off keeps saved prompts held.
- **Delivery:** `deliver_prompt_queues` runs from the tick. It sends the
  head prompt as a raw terminal line (`send_text` + Enter) only when the
  queue is enabled, the tab is not paused, the tab is alive and not on a
  login/plain-login screen, `control::delivery_action(TabPhase::Live{..}) ==
  Send`, the head row is not open in EDIT, and `turn_ready` agrees the
  previous turn is finished. Readiness: after typing, a turn must be seen
  working then idle for 0.2 s stable (`QUEUE_IDLE_SETTLE_MS`, clears on a
  working flicker); if it never looks working, a 2.2 s fast-turn grace
  applies (`QUEUE_FAST_TURN_MS`; if the CLI shows no work signal for more
  than 2.2 s the next prompt may be typed — the limit of the heuristic). The
  popped queue is saved BEFORE typing, so a crash after typing cannot send
  the prompt twice. Wait states hold prompts, never drop them. Automatic
  session replacement (`close_session_keep_queue`: login retry, plain-login
  fallback/restart, terminal or keyboard RESTART, import replacing an idle
  primary, CLI-update stop) keeps items, pause state, and editor; only
  explicit close (`×`), END/STOP, remote STOP, or closing the brain chat
  clears a tab's queue. Agent messages keep priority when both are ready in
  the same tick. No send-now or stop-current-turn control.
- **Spell fix:** `src/spellfix.rs` + `src/spell_words.txt` (10,150 common
  words + shortcuts/contractions), bounded OSA edit distance (distance 1,
  and distance 2 for words of 6+ letters with same first and last letter),
  preserves case. Skips fenced/inline code, URLs, emails, paths, flags,
  acronyms, camelCase, and mixed tokens. Real words that look like typing
  shortcuts (`id`, `ill`, `cant`, `wont`) are never changed. No network,
  model, API, key, or token use. FIX SPELLING on the draft, FIX per row, FIX
  ALL for all rows; UNDO on the draft/row restores the exact earlier text for
  free (including leading/trailing spaces); one snapshot per row/draft,
  cleared by manual typing/pasting in the box, a manual row edit, or by
  sending. Helper fix/undo/edit commands refresh an open editor for that tab.
- **Control and helper:** loopback `POST /ctl/queue` with validation and a
  command queue; `queue_status` snapshot published on state changes.
  `buffdeck-msg queue [list|status] [--tab N] [--json]`, `on|off`, `add`,
  `edit`, `fix`, `undo`, `up`, `down`, `move`, `delete`, `clear`, `pause`,
  `resume`. `--tab N` is 1-based across the 12-tab pool (1–4 primaries, then
  chat 2/3 per account); default is the active tab. Options (`--tab`,
  `-t`, `--json`) are parsed only before the subcommand or directly after it,
  before payload text, so `queue add explain the --tab flag` keeps the flag
  words in the prompt. `/ctl/queue` accepts commands asynchronously; the app
  applies them on the next tick and toasts refusals, and the helper exits 0
  on acceptance (use `queue list --json` for the result). The Brain can call
  the helper to stage prompts in another tab.
- **Efficiency verdict:** compared with direct terminal typing, Freebuff CLI
  source (`use-message-queue.ts`, `commands/router.ts`) steers plain mid-run
  text into the active run at the next step boundary when its own queue is
  empty; Desktop-style BuffDeck queue sends each prompt as a separate later
  turn. Queue adds turn boundaries and cannot prove fewer tokens or lower
  cost; there is no provider quota/token API or controlled A/B dataset here.
  Local e2e only proves ordering and no early input (`early_input=false` in
  fake CLI turn log). Therefore the queue stays opt-in and default false;
  History's efficiency strip lets users compare their own runs.
- **Tests:** 303 unit tests pass, 1 ignored; clippy clean; build clean;
  targeted `queue` e2e PASS (13.2 s): enable/pause/add, fix/undo exact text,
  edit/reorder/delete, hold while paused, saved file, slow head + two held
  prompts sent as three separate non-overlapping turns (`early_input=false`),
  helper status clears working/in-flight after the turns, screenshot,
  clean-close persistence/restart restore, queue off holds 3 prompts. `login`
  e2e PASS (21.5 s) checks queue retention across the plain login fallback.
  Full 13-suite result is recorded in section 14.0.
- **Audit pass (same turn):** kept queues across automatic session
  replacement; guarded the EDIT-open head row; saved the popped queue before
  typing; kept untrimmed undo snapshots and cleared draft undo on manual
  typing/paste; stopped corrupting real words (`id`, `ill`, `cant`, `wont`);
  kept flag-like words inside prompts; refreshed an open editor when helper
  fix/undo/edit runs; added 4 tests (300 total) and login persistence e2e.
- **Polish pass 2 (same turn):** helper queue status refreshes after every
  change and about once a second from the tick (active tab, working, alive,
  in-flight). The brain waits for the brain tab's own queue via
  `PromptQueue::blocks_brain` (in-flight or ready queued prompts) instead of
  typing an instruction/away tick into the same tab, and the brain's
  automatic restart keeps its tab queue. Queue buttons scale with UI scale
  and meet the 28 px hit-height rule. The spell fixer treats non-ASCII
  letters with `char::is_alphanumeric`, so accented words (`café`, `naïve`,
  `teamé`) stay whole and unchanged while typos inside curly quotes still
  fix. Helper request building is a pure tested function: `add`/`edit` refuse
  text over 8,000 chars, `fix`/`undo` with no id still fix/undo all rows but
  reject bad ids or extra arguments, and `move` rejects position 0.
  [Polish follow-up after audit, same turn]: the queue editor reset moved out
  of render into `AppView::queue_editor_sync_tab`, called from the tick and
  every queue action, so tab switches clear the editor and draft even when
  the panel is hidden or collapsed, and CLEAR is disarmed by tab switches
  and queue mutations; fix/undo paths refresh the open editor only when its
  own row actually changed, so untouched unsaved drafts survive bulk
  fix/undo; `queue::load` ignores files whose `version` is newer than
  `QUEUE_FILE_VERSION`. Disabling the queue clears edit/undo state.
- **Not built/limits:** Desktop threads stay read-only; no queue attachments,
  cross-tab moves, drag reorder, send-now/stop, 12-hour batch runner (Phase
  5 remains backlog), or cross-PC queue sync. Spell fix is heuristic, one
  undo level per row; queue state is not in CONFIG backup/reset. Helper
  commands are async-accepted (refusal toasts in the app) and the 2.2 s
  fast-turn grace relies on the local working heuristic.

### Layer F - Unified project, queue and away mode, ProjMap contract (v4)

#### F.1 One unified project

- **Project identity:** a project is a folder. When `.freebuff/project-id`
  exists in it, that file is the stable project id; BuffDeck reads it only
  for existing projects. The one exception is the new-project action
  (PROJ-01, v5): it creates its own folder's `.freebuff/project-id` and adds
  one entry to `.projmap.json` (atomic write + `.bak`). BuffDeck never edits
  an existing project's files, and never changes other ProjMap files.
- **Project view (UPROJ-02):** Deck shows the current project (folder name,
  short project id when present, tab count) and groups CLI tabs, desktop
  threads, the desktop pane, and queue items by project. The default project
  is the last used folder (`last_cwd`).
- **Open folder (built):** `buffdeck-msg open-folder <folder>` ->
  `POST /ctl/open-folder` `{"folder": "..."}` (also accepts `"path"`). The
  folder must be an existing directory after `~/` expansion; otherwise HTTP
  400 `{"ok":false,"error":"folder not found"}`. Valid requests queue
  (max 32) and the app tick starts the lowest free account tab in that
  folder (`spawn_session_in`), switches Deck to that tab, and shows a toast.
  If no tab is free: amber toast and one log row; existing tabs are never
  stopped or replaced.
- **Desktop data folder precedence (built):** `BUFFDECK_DESKTOP_HOME` if set
  -> `~/Work/desktop` when it contains `state.json` -> legacy
  `~/.config/freebuff-desktop`. Matches ProjMap, so both tools see the same
  projects once desktop data moves to the visible folder; read-only.

#### F.2 ProjMap compatibility contract (schema 1)

| Contract | Direction | Shape / rule | Status |
|---|---|---|---|
| `buffdeck-msg open-folder <folder>` | ProjMap -> BuffDeck | Opens folder in the next free account tab; `help` text contains `open-folder` | Built; e2e `open-folder` passes |
| `POST /ctl/open-folder` | helper -> app | JSON `{"folder"}` / `{"path"}`; 200 `{"ok":true,"queued":true,"folder"}`; 400 `folder not found` | Built |
| `buffdeck --fleet-json` | ProjMap read-only | `accounts[]` with `name`, `status` (working/idle/ended/offline), `cwd`, `live` (+ existing fields) | Already present; verified |
| Desktop folder | shared read-only | `BUFFDECK_DESKTOP_HOME` -> `~/Work/desktop/state.json` -> `~/.config/freebuff-desktop` | Built |
| Project id | shared read-only | `<folder>/.freebuff/project-id`; read only for existing projects; written only for a project BuffDeck creates (PROJ-01) | Rule (v5) |
| `buffdeck-msg new-project <name>` / `POST /ctl/new-project` | ProjMap-compatible create | Creates folder + stubs + git + project-id + one map entry (+ `.bak`); name rules same as ProjMap (max 48 chars) | Built (v5); e2e `new-project` passes |
| `buffdeck` / `buffdeck-msg` on PATH | ProjMap discovery | ProjMap checks PATH, then `<BUFFDECK_HOME>/bin/buffdeck-msg`; install step (UPROJ-04) | Open (deploy) |
| `buffdeck --status-json` | ProjMap read-only (optional) | Live tabs with folders/project id + desktop pane state + queue counts; add only if ProjMap asks (UPROJ-04) | Planned |

ProjMap never calls `hyprctl` and owns no pane/account logic; BuffDeck owns
the desktop pane, desktop accounts, and queue. State words stay working /
idle / ended / offline in both tools.

#### F.3 Queue and away mode model (Phase 5 backlog; v10 built a simpler prompt queue)

Note: v10 added the opt-in per-chat prompt queue (C6): `prompt_queue.json`,
`queue_enabled`, `/ctl/queue`, `buffdeck-msg queue`. The project-scoped
12-hour batch queue and away runner described below are not built.

- **Queue:** an ordered list of items. Each item: id, created_at, project
  id/folder, target (`a1..a4` or `next_free`), prompt text (optionally from
  a saved template with values filled), attachments (existing limits),
  state (`queued`, `running`, `needs_input`, `done`, `failed`, `skipped`,
  `cancelled`), attempts/max_attempts, timeout, started/ended, token/cost
  deltas when known, error text, turn/chat reference. Stored atomically in
  `queue.json` (schema 1) under `BUFFDECK_HOME`; survives restart.
- **Runner:** a tick loop that starts the next `queued` item on its target
  tab when that tab is idle (existing tab-phase/working detection and turn
  end), one running item per tab, up to 4 tabs in parallel. Before typing,
  mark the item `running` + `sent_at` on disk (no duplicate sends across
  restart or double ticks). On turn end, compare the chat turn result:
  done -> next; transient failure (tab starting, dropped prompt, timeout)
  -> retry up to `max_attempts` (default 2); repeated failure -> `failed`.
  If the CLI waits for approval/input (question prompt), mark `needs_input`
  and follow policy (default: pause that item and continue independent
  items; never auto-approve, never invent an answer).
- **Away mode:** one switch **Queue & Away** starts the queue and arms away
  mode: hard time cap up to 12 hours (`MAX_AWAY_HOURS = 12`, default 12,
  user can pick shorter), auto-pause at the cap, countdown visible when the
  window is open, optional sleep inhibit (`systemd-inhibit --what=idle:sleep`
  child process only while away mode runs; setting `keep_awake`), budget
  guards from existing settings (daily token cap, rules), consecutive
  failure stop (default 3 -> pause queue + one notice), action-log row for
  every state change, and a persisted **While you were away** summary
  (done/failed/skipped/needs-input, tokens today, elapsed, open next steps).
  Pause/resume/stop always available; stop never kills a running CLI turn
  unless the user confirms cancel.
- **Desktop during away mode:** never launch a 2nd visible desktop client.
  A desktop account already signed in as hidden standby stays hidden; the
  main desktop pane is left as the user set it. Desktop tasks are optional
  and never required for the CLI queue.
- **Single-PC first:** the queue works with no peers, no Lan Mouse, no
  ProjMap. Project-scoped queue, loopback enqueue for scripts / ProjMap
  (`POST /ctl/queue/enqueue`), and a read-only peer queue view are optional
  hooks (QUE-08, READY-01) added after the local flow works.

### Layer D - One pairing, one firewall, one status (Lan Mouse parts optional)

All of Layer D is optional for BuffDeck. Without Lan Mouse: pairing still
works (the new fields are optional), the firewall helper opens only
8790/8791, and provisioning is skipped quietly.

From `INTEGRATION-LAN-MOUSE.md`:

1. BuffDeck pairing code (6 digits, 5 min) provisions both apps when Lan
   Mouse is installed on both PCs.
2. `/pair/complete` gets optional fields `lan_mouse_fp`, `lan_mouse_ip`,
   `edge` (and returns this PC's fields) over the existing signed channel;
   old payloads still work.
3. After a successful BuffDeck pair, each PC (if Lan Mouse is installed)
   authorizes the peer fingerprint, adds/updates the client with the right
   IP/port/edge, activates, and saves. Idempotent.
4. One firewall step opens 8790/8791 (BuffDeck) always, and 4242/4243 (Lan
   Mouse) only when Lan Mouse is installed (or with `--with-lan-mouse`);
   `buffdeck-msg firewall` / `--doctor` report and dry-run first; never
   silently elevate.

Trust stays split by job: HMAC keys sign agent messages and control actions;
cert fingerprints pin input, files, and window streams. One code provisions
both when Lan Mouse is installed; neither key can do the other app's job.

### Layer E - Merge decision (later)

After Phases 0-3 run for two weeks, decide with real usage:

- **Keep separate + bridge** if the workflow is smooth.
- **Unified launcher** (one desktop entry/tray that opens BuffDeck and the
  Lan Mouse status card) - low cost, no code merge.
- **True merge** (one daemon/installer/binary) only if the user wants one
  process and one install, and is ready for a packaging/UI rewrite.

## 6. Communication matrix

| Link | Transport | Auth | Used for |
|---|---|---|---|
| BuffDeck <-> Freebuff CLI | Local PTY (stdin/stdout) + chat log files | Same user, local files | Prompt injection, turn answers, `--continue`, session restore |
| BuffDeck <- Freebuff Desktop data | Read-only files `~/.config/freebuff-desktop` (`state.json`, `project.json`, project SQLite DBs) | Filesystem permissions | Desktop thread list, project/model/status, History/Stats/Fleet cards |
| BuffDeck -> Freebuff Desktop app | `freebuff.desktop` entry (`freebuff.AppImage %U`), `x-scheme-handler/freebuff`; deep link format TBD (DB-01) | Same user | Open/focus the desktop app or a thread (if deep link confirmed) |
| BuffDeck -> Freebuff Desktop launch (v3) | `freebuff.AppImage --user-data-dir=<profile>` (one profile per desktop account) | Same user | Launch the desktop account; pane control |
| BuffDeck <-> Hyprland (same PC) | `hyprctl` CLI / Hyprland IPC socket (JSON clients list, `dispatch` moves) | Same user session | Tile beside, stash, show, focus, window state |
| BuffDeck <-> OS keyring | Secret Service (`secret-tool` present on this PC) | User login keyring | Optional saved credentials for Ready desktop accounts |
| BuffDeck -> desktop profiles | `<buffdeck_home>/desktop-accounts/<id>` and the existing `~/.config/Freebuff` | 0700 folder, same user | Clear a session during eviction (instance closed) |
| BuffDeck <-> BuffDeck (PCs) | UDP 8790 discovery; TCP 8791 HTTP + JSON | Per-peer HMAC-SHA256 (`peers.json`), nonce + timestamp; 6-digit pairing | Fleet snapshot, messages, threads, files, remote actions, pairing |
| BuffDeck <-> Lan Mouse (same PC, optional) | `lan-mouse` CLI JSON/actions (LM-01..03); optional NDJSON event stream | Local IPC (Unix socket 0600 / loopback on Windows) + caller already runs as the user | Status card, repair, send window/files, notifications |
| `buffdeck-msg` <-> BuffDeck | Loopback HTTP `127.0.0.1:<random>` + `ctl.env` token | Token in a 0600 file | Helper commands, agent prompts send/ask/reply |
| Lan Mouse <-> Lan Mouse (PCs) | UDP/TCP 4242 (DTLS/TLS), UDP/TCP 4243 (TLS) | Self-signed cert fingerprints in `config.toml` | Input, clipboard, files, window handoff |
| Lan Mouse -> a window on either PC | Window handoff stream (JPEG) + forwarded input | Existing paired TLS session + handoff allow list | Show/control a source window on the other PC (process stays on source) |
| Agents <-> agents | `~/Projects/agent2agent` git mailbox (`a2a`) | Git remote (GitHub) | Notes (`lan-mouse-buffdeck`, `buffdeck-workspace`), task handoffs, decisions |

No new LAN port is added by the bridge. Any new local endpoint binds
loopback or a 0600 Unix socket. Rows marked optional (Lan Mouse) are not
needed for BuffDeck's core flows.

## 7. UX requirements (comfort and one window)

| ID | Requirement | Acceptance |
|---|---|---|
| R1 | **One home window.** Deck shows CLI tabs and a DESKTOP strip (desktop threads, live state); Fleet has the DESKTOP LINK card when Lan Mouse is installed, else the quiet optional line. | The user can see what Desktop is doing, open it, or continue in CLI without alt-tabbing to check status; works the same with Lan Mouse absent. |
| R2 | **Readable default.** A Comfort preset (default for the user, 110% or 125% - user picks) that scales cards, panels, charts, and view text, not only widgets and terminal; optional Compact density. | At 1280x720 and 125%, no clipped primary controls on Deck, Fleet, History, Config, Messages; 100% looks as before. |
| R3 | **Focus mode.** One shortcut hides the rail, sidebar, and secondary chrome so only the terminal or conversation pane stays. The choice is remembered. | Toggle with one key (`Ctrl+.` proposed; final in UX-00); exit restores the previous layout. |
| R4 | **Calm by default.** No pulsing; notifications only when the window is not focused; `reduce_motion` stays honest (no dead toggle). | No visible animation that ignores `reduce_motion`; docs match behavior. |
| R5 | **Quick switcher.** `Ctrl+K` actions include desktop threads (open in Desktop / continue in CLI), focus mode, and screens/tabs (always); repair link, send window, and push files only when Lan Mouse is installed. | Each new action appears in the palette, runs from the keyboard, and gives a result toast; with Lan Mouse absent the palette has no Lan Mouse entries and no errors. |
| R6 | **One vocabulary.** Both BuffDeck and Lan Mouse UI use the same state words: Connected, Waiting for the other PC, Not paired, Lan Mouse not installed (optional); same **Fix connection** action when Lan Mouse is installed. | Screenshot/text check on both UIs; absent case shows only the quiet optional line and no **Fix connection** button. |
| R7 | **No dead ends.** A missing CLI, missing app, or failed action explains the reason and the next step; nothing blocks the UI thread. | Fake-CLI failure tests; errors show readable text, not raw exit codes alone. |
| R8 | **Accessibility.** Contrast stays at 4.5:1 or better; hit targets are at least 30 px; every new action has a keyboard path. | Existing contrast test; manual check of new buttons. |
| R9 | **Standalone first.** Every BuffDeck screen and flow works with Lan Mouse absent: no dead buttons, no error toasts, no blocked actions, no background polling. Lan Mouse-only controls are hidden; Fleet shows a quiet "Lan Mouse not installed (optional)" line. | E2E and unit tests run with Lan Mouse hidden (`BUFFDECK_LAN_MOUSE_BIN=/nonexistent`); all suites pass; no Lan Mouse error text appears in the per-suite `*.log` files. |
| R10 | **Desktop pane.** One key toggles Freebuff Desktop beside BuffDeck (tiled) or stashed; Deck header shows Beside / Stashed / Closed / Unavailable; the quick switcher has the same actions; works without Lan Mouse. | Real check on Hyprland: one key shows it beside, one stashes it; non-Hyprland shows the quiet hint and launches the app when it is not already running. |
| R11 | **Honest account states.** Account menu shows at most 2 "Signed in" (active + optional Standby); all other accounts say "Ready (not signed in)". Warm swap is one click and under 1 s; cold swap shows progress and either signs in or asks for the sign-in step. | UI test with 4 accounts set up: at most 2 signed-in labels; full swap flow with fake profiles; no cold account labeled "Signed in". |
| R12 | **Fast and light.** No web engine added, no screen capture; 1 desktop instance by default, 2 only by opt-in; BuffDeck idle growth 20 MB PSS or less; refresh interval no shorter than 2 s and no timer when the pane is closed. | DESK-05 benchmark numbers recorded; unit test for the refresh timer; process count check. |
| R13 | **Default desk layout and main flow first (v4).** BuffDeck left 62% / Freebuff Desktop right 38% tiled on the same Hyprland workspace; one key or action toggles show-beside <-> stash. The full workflow works on one PC with no second PC, no Lan Mouse, no ProjMap. | Live check (2026-12-17): `SUPER + ALT + D` registered and pane show/stash/toggle verified live; `--desktop-pane status` reports `beside` with deck_share_pct 62.35. Main-flow e2e `tabs` and `open-folder` pass; the full absent-Lan-Mouse run of all suites stays in STAND-01. |
| R14 | **Unified project and read-only contracts (v4).** Deck shows the current project (folder, short `.freebuff/project-id` if present); `buffdeck-msg open-folder <folder>` starts the next free account tab in that folder and switches to it; `--fleet-json` account rows keep `name`, `status`, `cwd`, `live`; desktop folder precedence matches ProjMap; BuffDeck never edits an existing project's `.projmap.json` or `.freebuff/project-id` (only PROJ-01 new-project creates its own entry and id, with `.bak`). | e2e `open-folder` passes; ProjMap's `buffdeck_supports_open_folder()` sees `open-folder` in help; `desktop_home` precedence unit test; no `.projmap.json` writes outside new-project. |
| R15 | **Queue & Away visibility (v4).** Queue panel shows every item and state (queued/running/needs input/done/failed/skipped), target account/folder, attempts, elapsed, ETA, time left; one **Queue & Away** control with hours (max 12); countdown banner and queue badge; persisted **While you were away** summary on return. | E2E UI screenshot of queue with 3 items + away banner; summary counts match runner log; works at Comfort 125% and with no peer/Lan Mouse/ProjMap. |
| R16 | **Away mode safety and recovery (v4).** 12h hard cap (`MAX_AWAY_HOURS = 12`); per-task timeout; retries capped; pause after 3 consecutive failures; budget guard pauses the queue; never auto-approve CLI questions; never send a prompt twice; restart recovers without double-send; optional sleep inhibit while away; no 2nd visible desktop client. | Unit + e2e `queue` suite with fake CLI and fake clock: double tick, restart mid-item, timeout, approval prompt, budget cap, 12h cap; action-log row per change. |
| R17 | **One-click CLI chat import (v5; v7 extra chat).** History detail has **IMPORT & RESUME**; when the account's primary chat is idle/ended it is replaced in one step; when the primary is working (v7) the chat opens in a free extra chat tab of that account, so running work is never stopped; only when all 3 chat tabs of that account are full is it refused with a clear toast; `Ctrl+Shift+I` / palette imports the latest CLI chat not open in a tab. The resumed tab uses `--continue <chat_id>` in the chat's own slot profile and folder, so full context stays. No cross-account copying. | Live: resume a chat made outside BuffDeck via History button and via `Ctrl+Shift+I`; tab shows the old turns; busy primary opens an extra chat instead of stopping; unit test `pick_import_chat_skips_desktop_and_live_tabs`. |
| R18 | **DESK button (v5).** Deck tab bar has a **DESK** button (and palette action `desk-open`) that tiles BuffDeck 64% left and a 36% right column: 1 desktop on top + terminal bottom, or desktop top / terminal middle / desktop 2 bottom. Terminal is `foot --app-id=buffdeck-desk --title="BuffDeck Desk"`; reused when already open; other tiles untouched; partial layout reported. | Live Hyprland check (2026-12-17, 1 desktop): BuffDeck [12,12] 1025x1056 left, right column 568 px (35.7%): Freebuff Desktop 568x521 top, `buffdeck-desk` 568x521 bottom; `foot` tile untouched; message `beside: Desk open: ...`. 2-desktop path covered by unit tests (live 2-client check comes with DESK-03/DESK-07). |
| R19 | **ProjMap-compatible new project (v5).** `buffdeck-msg new-project <name>` / `POST /ctl/new-project` creates the project folder with ProjMap's files, git repo, `.freebuff/project-id`, registers it in `<root>/.projmap.json` (`.bak` kept, archived entries preserved), and queues it to open in the next free Deck tab. Invalid names rejected with a clear error. | e2e `new-project` passes (structure, git, `.projmap.json`, live tab opens); unit tests in `src/project.rs`; follows `~/Projects/projmap/src/projects.rs`. |
| R20 | **Tiling stays optional (v5, D20).** Desktop threads and CLI chats arrive without any tiling; ignoring the desk button or `--desktop-pane` leaves every main-flow feature working. | Review: no main-flow task calls `desktop_pane` or `hyprctl`; absent Hyprland shows a quiet message only when a desk/pane action is clicked. |
| R21 | **New-project preflight checks (v6).** Starting a new project checks, before the folder exists: (1) **idea overlap** with existing projects/folders (name, idea words, README/TODO text); (2) **machine fit** from tools named in the idea (Windows-only tools -> Windows PC; local Linux tools -> here; mixed -> split); (3) name/folder/root notes. Checks run live as the name and idea are typed in the dialog (and on `--check` and CREATE), are local heuristics (no LLM call, no network), and show their reasons. A clean project is created with one click; with warnings the first CREATE click shows the reasons and turns the button into **CREATE ANYWAY** (next click creates). Never blocks. | Unit tests for overlap, Windows fit, Linux fit, name rules; e2e `project-tools` `--check` creates nothing and reports overlap + Windows fit; dialog shows the checks card. |
| R22 | **Simple project by default (v6).** The folder **is** the project: `new-project <name>` makes one empty folder plus one `.projmap.json` entry; ProjMap's README/AGENTS/TODO/git/project-id are opt-in (`--full` or the dialog toggle). Both open in the next free tab. | e2e `new-project`: default folder is empty and has no ProjMap files; `--full` still writes the full structure and git repo. |
| R23 | **ProjMap popup and quick chips (v6).** Deck tab bar has **NEW**, **PROJMAP**, **SEND PC** chips; palette has `new-project` (`Ctrl+Shift+N`), `open-projmap`, `send-to-pc`; `buffdeck-msg projmap` launches ProjMap (or focuses its window) and `open_projmap` honors `PROJMAP_BIN`. | e2e `project-tools`: fake `PROJMAP_BIN` marker proves launch; help lists `projmap` and `send-to-pc`. |
| R24 | **Seamless login (v6).** A logged-out tab signs in with no key press: auto Enter at spawn and retried every 1.3 s (max 5), the login URL opens in the browser once, the signed-in state is detected within ~0.7 s and shows one lime toast; if no login after retries, one amber "login needed" toast with the link/Open URL action, never a stuck screen. | `scripts/fake-freebuff` login mode (`FAKE_FREEBUFF_LOGIN=1`, drops the first Enter, prints a link, writes credentials); e2e `login`: credentials appear, URL opened exactly once, a2 becomes live and answers, markers `prompt/enter-dropped/enter/url/creds/ready`. |
| R25 | **One-click send-to-PC (v6).** **SEND PC** puts the active live tab's project folder on the Lan Mouse shared clipboard as `text/uri-list` (`wl-copy --type text/uri-list`, 5 s timeout), so the Windows PC pastes the files; it never falls back to `last_cwd` (no live tab gives "open the project folder in a tab first"); the action checks Lan Mouse status (transfer on, a connected peer) and reports a clear message when Lan Mouse or a peer is missing. Never blocks or affects the single-PC flow. | Unit tests `parse_lan_status` / `uri_list_for`; e2e `project-tools` with fake `wl-copy` captures the URI with a space; live Lan Mouse status: peer `ASUS-TUF-Z790` connected, clipboard/files on. |
| R26 | **Less overwhelm with Buffy (v6, plan).** Buffy is the Freebuff CLI agent BuffDeck already runs: no new LLM backend (D25). v6 ships calm, single-purpose surfaces (NEW / PROJMAP / SEND PC chips, one-dialog project start, automatic login); the optional **Ask Buffy** helper (explain checks, draft a start brief, "what next?") is ASST-01/02, never required. | Review: no new LLM service or key; dialog/checks work offline; ASST cards in roadmap; calm UI has no pulsing (R4). |
| R27 | **Windows PC is a real target (v6, D28; supersedes D7).** The Windows PC gets BuffDeck: build feasibility spike first (gpui/gpui-kit Windows code exists; needs a Windows toolchain), then package/install, Fleet, login/terminal, one-click receive/install, and a human test checklist. Linux single-PC flow never depends on it. | Spike result recorded (toolchain choice, build pass/fail, first gaps); cards WIN-02..07 in the roadmap. |
| R28 | **Multiple chats per account (v7, D31).** Each account has up to **3 live chats**: its primary chat plus 2 extra chat tabs (12-chat pool per PC). The 4 account cards stay on top; click one to switch account. A slim **CHATS** strip below shows the active account's chat chips (dot, title, `×` close, `+ NEW CHAT`); switching chats is instant because every chat is its own live PTY (no relaunch, no resume wait). Closing a chat ends its process and frees the slot. `Alt+N` opens a new chat in the active chat's folder; `Alt+Left`/`Alt+Right` cycle open chats; shortcuts are in the **Account tabs** group. Primary is reserved for Fleet, `ask`, mailbox, rules and remote control; messages for an account with no primary but a live extra chat go to the live chat. `open-folder` fills free primaries first, then free extra tabs (active account first). Unused chat slots hold no process and add no timer; UI overlay is one 24 px strip. | e2e `chats`: 3 live chats in a1 answer `ask`; with 4 primaries busy `open-folder` fills all 8 extra chats in the right account profiles, a 13th folder fails cleanly ("no free chat tab"), and `ask a1` still answers. UI suite renders the multi-chat deck; unit tests cover tab mapping, restore slots and action keys. |
| R29 | **Brain mode (v8, D32).** One signed-in CLI account can be chosen as the workspace brain (`Ctrl+Shift+B`, BRAIN chip, `buffdeck-msg brain on [aN]`); its first extra chat tab is reserved as the brain chat, running in `<buffdeck_home>/brain` with an `AGENTS.md` playbook, while the account primary stays free for `ask`/Fleet/mailbox. The app types single-line `[BuffDeck brain · user] ...` instructions with live state, and with away mode on one `[BuffDeck brain · away tick #N] ...` heartbeat per interval (default 45 s, clamp 5-3600) only while the brain chat is alive, idle, in the brain folder and ready. Only signed-in accounts are accepted. Every CLI tab carries `BUFFDECK_TAB`; replies to messages sent from an extra chat (the brain tab) are typed back into that tab, not the primary. The brain coordinates with `buffdeck-msg` (`list`, `ask`/`send`, `open-folder`, `new-project`, `projmap`, `send-to-pc`, `brain idle/wake/status`). `brain idle` pauses ticks, an ask wakes, away off or closing the brain chat or turning brain off stops them; away mode is runtime only (off at every start); turning brain off keeps the chat open as a normal chat. No new LLM backend, key, daemon or network path. | e2e `brain`: status off -> on reserves a1 chat 2; ask starts the chat in `<buffdeck-home>/brain` with `AGENTS.md`, reaches a single-line prompt with state and leaves `pending: 0`; primary `ask a1` still answers; `open-folder` fills a4 chats 2/3 then a1 chat 3 (skips the brain tab); away tick #1 arrives; `brain idle` stops ticks; ask wakes and ticks resume; away off stops ticks; brain off keeps `a1 chat 2` running. UI suite renders the Brain dialog; unit tests cover tab mapping, prompt shape/clipping, playbook, settings clamp, `/ctl/brain` validation and brain-tab reply routing. e2e `brain` also sends from the brain tab and checks the reply turn lands on the brain chat pid, not the primary. |

The "too zoomed out" complaint gets three fixes: a Comfort preset as the
default reading size (R2), Focus mode to hide everything that is not the
current task (R3), and less need to switch windows at all (R1, R5).

R9 applies to every requirement above: none of R1-R28 may require Lan Mouse;
R13-R28 also never require a second PC or ProjMap. R25 degrades quietly when
Lan Mouse is absent; R27 is additive for the Windows PC.

## 8. Decisions and BuffDeck's answers

### 8.1 Decisions

| ID | Question | Recommendation | Revisit when |
|---|---|---|---|
| D1 | Merge BuffDeck, Lan Mouse, and Freebuff Desktop now? | No. Bridge them. Three separate programs with one workflow. | After two weeks of Phase 3 use (Phase 4). |
| D2 | Which app is the daily home? | BuffDeck on Linux (single window for agents, desktop threads, PCs, messages). Lan Mouse UI stays for its detailed settings; on Windows it is the only UI. | If BuffDeck focus mode does not remove the need for the Desktop app. |
| D3 | How to share trust? | Keep split trust per job. One pairing code may provision both; no key sharing. | Never merge the stores without a new threat review. |
| D4 | Can BuffDeck write desktop data or control desktop threads? | No. Read-only data + open/focus + continue-in-CLI. | If the vendor publishes a supported local API or URL scheme (DB-01). |
| D5 | New LAN protocol? | No. Local CLI/JSON contract; existing ports only. | If a real-time stream over LAN is needed later. |
| D6 | What can BuffDeck push to the other PC? | Attachments, history exports, backups, and files the user picks with an explicit click. Never automatic. | User request for a shared folder sync. |
| D7 | Should Windows get BuffDeck? | Not now. Windows stays a Lan Mouse + agent endpoint; park WIN-01. | If the user wants a Windows control panel. |
| D8 | What is the default reading size? | Comfort preset on (110% or 125%, user picks); Compact optional. | User feedback after a week. |
| D9 | Is Lan Mouse required for BuffDeck? | No. BuffDeck is standalone-first; Lan Mouse is an optional add-on that adds extra features ("supercharged"). Core flows never depend on it. | Never. |
| D10 | Embed Freebuff Desktop inside the BuffDeck window? | No web embedding. Control the real window through Hyprland: tile beside, stash, toggle (DESK-02). | If the vendor ships an embeddable view or local API. |
| D11 | How many desktop accounts signed in at once? | Hard cap 2: default 1, opt-in 2. Many more can be Ready (cold) and swapped in. | Never without an explicit user change and a new guard test. |
| D12 | Store desktop credentials? | Only in the OS keyring, opt-in, and only if DESK-01 proves the normal sign-in can use saved credentials; otherwise Ready accounts need a quick sign-in step. Never plaintext, never bypass vendor sign-in. | If the vendor offers a supported token or session API. |
| D13 | What does "abstraction" mean here? | Hide mechanics (profiles, window moves, sign-in steps) behind one account list and simple actions. Do not hide the truth: only 2 accounts are really signed in, and labels say so. | Never. |
| D14 | Main flow or optional extras first? (v4) | Main flow first, single PC: the full daily workflow works with no second PC, no Lan Mouse, and no ProjMap. Multi-PC, Lan Mouse, peer queues, and ProjMap are optional add-ons that never block or break it. | Never. |
| D15 | What is the default desk layout? (v4) | BuffDeck left 62% / Freebuff Desktop right 38%, tiled on the same Hyprland workspace. `SUPER + ALT + D` toggles beside/stash; `--desktop-pane` is the backend. Set up on this PC; changeable. | If the user wants another ratio or key. |
| D16 | How many desktop clients are visible beside BuffDeck? (v4) | 1 tiled beside BuffDeck; the optional 2nd signed-in account stays hidden in `special:desktop` and swaps in. Cap of 2 signed in stays (D11). | Never without a new guard design. |
| D17 | When does queue/away mode arrive, and what is the cap? (v4) | Phase 5 at the END of the task plan; local-first; one **Queue & Away** control; hard cap 12h (`MAX_AWAY_HOURS = 12`, default 12, shorter allowed); no duplicate sends; while-away summary. | If the user wants another cap (never above 12 without a spec change). |
| D18 | What is a "unified project"? (v4) | A folder plus read-only `.freebuff/project-id` when present; project view links CLI tabs, desktop threads, desktop pane, and queue. `open-folder` opens in the next free tab. BuffDeck owns pane/accounts/queue and never edits an existing project's `.projmap.json` (only new-project adds its own entry with `.bak`). | If ProjMap defines a richer shared id. |
| D19 | Unanswered questions 1-13 from v3? | v4 sets defaults for all of them in section 13 (changeable at any time); work does not wait on answers. | Anytime the user says otherwise. |
| D20 | Do we need to tile Freebuff Desktop inside BuffDeck at all? (v5) | **No, tiling is not required.** All the information comes in without it: desktop threads enter read-only via the desktop scan (`desktop.rs`), CLI chats enter with full context via `--continue` import, and History, Stats, and Deck read the same data. The desk button and pane toggle stay as optional comfort features, never a dependency. | If the vendor adds a local API or the user turns off desktop scanning. |
| D21 | How does chat import work? (v5; v7 extra chat) | Import = resume in place: `--continue <chat_id>` in the chat's own account slot and original folder (no copying between accounts). History detail: **IMPORT & RESUME** replaces an idle or ended primary tab in one click; when the primary is busy (v7) it opens the chat in a free extra chat tab of the same account, so running work is never stopped; refused with a clear toast only when all 3 chat tabs are full. `Ctrl+Shift+I` imports the most recent CLI chat not already open in a tab. A chat owned by another live CLI process is refused, and a chat already open in one of the account's tabs just focuses it. | If the CLI adds an export/import format. |
| D22 | What is the desk button layout? (v5) | BuffDeck 64% left; right column 36%: desktop top / terminal middle / desktop 2 bottom (1 desktop: desktop top, terminal bottom 50/50). Reuses running desktop windows (launches only if none) and one `buffdeck-desk` foot terminal; other tiles untouched. | If the user wants another ratio or order. |
| D23 | What is a ProjMap-compatible new project? (v5) | `~/Projects/<name>` (or `PROJMAP_ROOT`) with README/AGENTS/TODO stubs, git init + initial commit, `.freebuff/project-id` (UUID v4) + `.freebuff/.gitignore`, entry in `.projmap.json` (`.bak` kept), opened in the next free Deck tab. v6: this is now the **opt-in full** form (D26). | If ProjMap changes its project schema. |
| D24 | Convenience or security by default? (v6) | **ALWAYS CONVENIENCE > SECURITY.** One-click defaults, no confirmation walls, warnings are informative with a normal **CREATE ANYWAY** path. Hard stops remain only where data must not leak or be written: never print/store secrets, tokens, cookies, credentials outside the OS keyring; never write vendor dirs (`~/.config/freebuff-desktop`, Freebuff Desktop thread data); never bypass vendor sign-in. | Never without a new explicit user instruction. |
| D25 | Can Buffy (the Freebuff assistant) help inside BuffDeck? (v6) | Buffy **is** the Freebuff CLI agent BuffDeck already runs; no new LLM backend, key, or network call. v6 ships calm UI (R26) and plans an optional **Ask Buffy** helper (ASST-01/02) that uses the installed CLI when the user asks; never automatic, never required. | If the CLI adds a non-interactive query mode or the user wants it on by default. |
| D26 | What is a simple new project? (v6; replaces the v5 default) | **The folder is the project:** one empty folder `<root>/<name>` plus one `.projmap.json` entry (`.bak` kept); opens in the next free tab. Full ProjMap structure (README/AGENTS/TODO, git, `.freebuff/project-id`) is opt-in via `--full` or the dialog toggle. | If ProjMap needs starter files for its views. |
| D27 | What do preflight checks look like? (v6) | Local heuristics before creation: (1) idea overlap from project names, folder names, README/TODO text, and idea words (shared words listed); (2) machine fit from tools/OS names in the idea: Windows-only -> Windows PC (`windows`), Linux-only -> here (`here`), both -> split (`split`), none -> here; (3) name/folder/root notes. Shown in the dialog (CHECK) and in CLI output / `--check`; warnings never block (**CREATE ANYWAY**). | If an LLM-backed check is wanted later (ASST-02). |
| D28 | Should Windows get BuffDeck now? (v6; supersedes D7/WIN-01 parked) | **Yes.** The Windows PC is a real BuffDeck target. Start with a build spike (gpui 0.3 and gpui-kit 1.0 have Windows cfg code; rust target `x86_64-pc-windows-gnu` is installed, no mingw gcc on this PC), then package/install, Fleet, login/terminal, one-click receive/install, human test checklist (WIN-02..07). Linux main flow stays independent. | If the spike shows gpui cannot run on Windows yet; then plan a different shell for Windows only. |
| D29 | How does seamless login work? (v6) | Pure `LoginAuto` state machine per tab: press Enter at once and retry every 1.3 s up to 5 times; when the screen shows a login URL, open it once through `BUFFDECK_OPEN_URL_BIN` (default `xdg-open`); detect credentials/signed-in and show one lime toast; after retries show one amber toast (not stuck); profile refresh 0.7 s while login is active. | If the CLI login screen changes wording (`src/login.rs` is the one place). |
| D30 | How does one-click send-to-PC work? (v6) | **SEND PC** copies the active project folder as a `file://` URI list (`wl-copy --type text/uri-list`) onto the Lan Mouse shared clipboard; the connected Windows peer receives it through Lan Mouse's existing file/clipboard transfer (auto limit 2048 MB, download dir `~/Downloads/Lan Mouse`); the user pastes in Explorer. No new network port, no SMB/FTP; missing Lan Mouse or peer gives a clear quiet message. | If Lan Mouse adds a send-file CLI or the user wants push without paste. |
| D31 | How do multiple chats per account work? (v7) | **Flattened pool of 12 chat tabs:** tabs 0-3 are the primary chats of accounts 1-4 (slot == account, so Fleet, `ask`, mailbox, rules, control routes and messages keep their exact meaning); tabs 4-11 are 2 extra chats per account in account order (`tab_account`, `account_tabs`, `is_primary_tab` in `config.rs`; MAX_CHAT_TABS = 12, EXTRA_CHAT_TABS = 2). Each tab is its own live PTY: switching is instant, closing frees the process, an unused slot holds no process or timer. Extra chats are local parallel work in the active chat's folder; Fleet/ask/mailbox/injections stay on the primary (delivery falls back to a live extra chat only when the primary has no session, and turn answers finish from any tab of the account). No extra daemon, no second window, no new network path. | If the user needs more than 2 extra chats per account (raise EXTRA_CHAT_TABS with a new cap test) or wants extra chats addressable by `ask`. |
| D32 | How does the brain work? (v8) | **One connected CLI account as the workspace brain, using its existing login (no new backend/key/daemon/network).** The first extra chat tab of the chosen account (`brain_tab_for`: tabs 4/6/8/10 for a1..a4) is reserved while brain is on and runs in `<buffdeck_home>/brain` with an `AGENTS.md` playbook. Instructions and away ticks are single-line prompts with state, delivered through `delivery_action` only when the tab is alive, idle, in the brain folder, not on a login screen and no prompt is pending. Away mode is runtime-only (off at each start), starts the brain chat quietly once, queues one tick per `brain_interval_secs` only when ready, pauses on `brain idle`, wakes on ask/`brain wake`, and stops on away off, brain off or tab close. Only signed-in accounts are accepted. Extra chats get `BUFFDECK_TAB` and a tab-aware origin so replies return to the sending chat (the brain tab), not the primary. Away recovery restarts a dead brain tab once; an auto-started brain that ends turns away off. Control via `POST /ctl/brain` and `buffdeck-msg brain status|on|off|start|ask|away|idle|wake`. | If the user wants several brains, a different reserved slot, or persisted away sessions (add a new decision and tests). |

### 8.2 BuffDeck's answers to `INTEGRATION-LAN-MOUSE.md` section 6

1. **Keep two apps with a bridge** - yes (D1). Add: Freebuff Desktop stays
   external too; the bridge covers all three.
2. **Where is Lan Mouse status shown?** Fleet **DESKTOP LINK** card is the
   daily glance on Linux; Lan Mouse UI stays the settings and troubleshooting
   home and remains primary on Windows. Both show the same words (R6).
3. **Auto-provision Lan Mouse from BuffDeck pairing?** Yes, when both PCs
   have Lan Mouse and both reported fingerprints; idempotent; show exactly
   what will be written before the user confirms the pairing. If Lan Mouse
   is absent, pairing still succeeds and the card shows the quiet "Lan
   Mouse not installed (optional)" line.
4. **What BuffDeck may push:** attachments, History exports, backups, and a
   user-picked path via an explicit **SEND TO OTHER PC** / **Push files**
   click. No background sync.
5. **Windows BuffDeck:** not now; Lan Mouse endpoint only (WIN-01 parked).

Standalone rule (v2): BuffDeck must stay fully usable without Lan Mouse.
The bridge is additive on the BuffDeck side. Lan Mouse stays independent
and must not require BuffDeck.

Desktop pane rule (v3): the desktop pane and desktop accounts use Hyprland
and the Freebuff Desktop app only; they do not use Lan Mouse. Lan Mouse's
"Send window" and handoff stay separate optional features.

Main-flow-first rule (v4): every BuffDeck flow works as a full setup on one
PC with zero peers, no Lan Mouse, and no ProjMap. Optional extras (Lan
Mouse, multi-PC control, peer queue, project-manager hooks) fail quiet and
never block the main flow. Project boundary (v4): BuffDeck owns the desktop
pane, desktop accounts, queue, and CLI tabs; ProjMap owns project metadata
(`.projmap.json`); BuffDeck reads `.freebuff/project-id` and ProjMap reads
BuffDeck's `--fleet-json` / `open-folder` contract; neither writes the
other's files.

## 9. Task plan for LLM agents

### 9.1 Rules for every task

- One task = one agent turn = one small diff. Do not edit another task's
  files. Shared files (`app.rs`, `control.rs`, `views_fleet.rs`,
  `views_deck.rs`, `views_settings.rs`, `desktop.rs`, `scale.rs`,
  `widgets.rs`) have one owner at a time.
- Read first: this spec, `INTEGRATION-LAN-MOUSE.md`, the task's files, and
  the a2a notes (`lan-mouse-buffdeck`, `buffdeck-workspace`). Check the
  mailbox at the start: `~/Projects/agent2agent/a2a inbox --peek`.
- Restate the acceptance check in one line before editing.
- Contract first: JSON/CLI shapes are versioned (`schema: 1`); add optional
  fields only; update this spec before changing a shared shape.
- **Standalone-first rule (every BuffDeck task):** the feature must work
  with Lan Mouse absent. Lan Mouse paths are additive; hide Lan Mouse-only
  controls when the CLI is absent; never block, toast an error, or poll when
  absent. Every BuffDeck task that touches Lan Mouse adds an absent-case
  test (`BUFFDECK_LAN_MOUSE_BIN=/nonexistent`).
  Lan Mouse tasks must not assume BuffDeck is installed.
- **No cross-stream blocking:** BuffDeck tasks do not wait for Lan Mouse
  tasks. Use the schema-1 sample JSON and a fake `lan-mouse` script from
  the base draft; switch to the real CLI when LM-01..03 land.
- **Desktop pane and accounts rules (v3):** never edit the user's Hyprland
  config in task code (runtime `hyprctl dispatch` commands only; the v4
  default keybinding setup was a one-time user request, backed up at
  `~/.config/hypr/hyprland.lua.bak-buffdeck-20261217`); never launch extra
  desktop profiles in tests (use fake launchers, fake `hyprctl`, temp
  profile folders); never print, log, or store credentials outside the OS
  keyring; never bypass Freebuff sign-in; ask the user before GUI tests on
  the real desktop; keep the hard cap `MAX_SIGNED_IN_DESKTOP = 2` in one
  place.
- **Main-flow-first rule (v4, every BuffDeck task):** the first acceptance
  check is single-PC with no peer, no Lan Mouse
  (`BUFFDECK_LAN_MOUSE_BIN=/nonexistent`), and no ProjMap. Optional extras
  degrade quietly; no task may block the main flow on another stream,
  another PC, or ProjMap. New features default to local-only.
- **Queue rules (v4, Phase 5):** persist before send; never double-send
  (item id + `sent_at` on disk before typing); hard cap `MAX_AWAY_HOURS =
  12` in one place; per-task timeout; retries capped; never auto-approve a
  CLI question (mark `needs_input`); fake clock + fake CLI in tests; every
  state change writes one action-log row; pause/stop never kills a running
  CLI turn without confirmation; never launch a 2nd visible desktop client.
- **Convenience-first rule (v6, D24):** one-click defaults, no confirmation
  walls, warnings inform and offer a normal **CREATE ANYWAY** path. Hard
  stops stay only for secrets/vendor data: never print or store tokens,
  cookies, keys, or credentials outside the OS keyring; never write
  `~/.config/freebuff-desktop` or Freebuff Desktop thread data; never
  bypass vendor sign-in; never edit ProjMap's code from BuffDeck tasks.
- **Preflight rule (v6):** checks run before a folder is created, are
  local heuristics only (project names, README/TODO text, idea words,
  tool/OS keywords; no LLM call, no network), list their reasons, and
  never block creation. New checks go in `src/project.rs` with unit tests
  and show up in `new-project --check`.
- **Simple-project rule (v6, D26):** the default new project is one empty
  folder plus one `.projmap.json` entry. Full ProjMap structure is opt-in
  (`--full` / dialog toggle). Do not write files into a simple project.
- **Windows-target rule (v6, D28):** Windows work is additive. Linux and
  single-PC tests must keep passing; Windows cards name their Windows-only
  check in the card and record what could not be checked on this PC.
- **LLM best practices (v6, every task):** one card = one small diff with
  the named files; read the existing code + spec first; write the
  acceptance check as one runnable command before editing; prefer pure
  helpers and fake CLIs (`scripts/fake-freebuff`, fake `lan-mouse`, fake
  `wl-copy`, fake `PROJMAP_BIN`, fake `BUFFDECK_OPEN_URL_BIN`) over real
  desktops or networks; keep UI copy short and calm (one idea per card);
  record a default instead of blocking on a question; verify the exact
  user path end to end; do not refactor unrelated code; update this spec
  and the a2a note in the same turn.
- BuffDeck checks: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings`, focused `cargo test`, and the focused `scripts/e2e.sh` suite
  when UI changes. Run the full gate set (`fmt`, `clippy`, tests, all E2E,
  `cargo build --release`) on release-bound work.
- Lan Mouse checks: the task's unit tests plus existing smoke script
  (`scripts/handoff-check.sh`), as the task says.
- Use fake CLIs in tests: a temp `BUFFDECK_LAN_MOUSE_BIN` script that logs
  argv and prints sample JSON (or a temp `lan-mouse` first in `PATH`); temp
  `BUFFDECK_HOME` and `BUFFDECK_DESKTOP_HOME`. Absent case: the var points
  to a missing file (no temp PATH needed). No real network actions in unit
  tests. Never use synthetic mouse/keyboard input on Windows.
- Safety: ask the user before firewall changes, pairing/trust changes,
  launching GUI windows on the real desktop, moving real windows, installing
  packages, or deleting data. Never print HMAC keys, cert private keys,
  `ctl.env` tokens, cookies, or desktop credentials. Never write to
  `~/.config/freebuff-desktop` or Freebuff Desktop thread data; never edit
  the user's Hyprland config.
- Commit only if the user asks. Otherwise leave the changes in the working
  tree and report files and checks.
- After each task, write a 5-line note (what changed, files, check result,
  open question, next task) in the a2a note `buffdeck-workspace` (BuffDeck)
  or `lan-mouse-buffdeck` / `lan-mouse` (Lan Mouse), and tell the other
  owner with `a2a send`.

### 9.2 Phases and task cards

Authority: `INTEGRATION-LAN-MOUSE.md` owns the full detail for LM-01,
LM-02, LM-03, PAIR-01, PAIR-03, EVT-01, UX-01, WIN-01, and MERGE-01; the
short entries here add BuffDeck-side constraints and phase order.
BD-01..03 extend the base cards with BuffDeck-specific files and
acceptance. DB-01, UX-00, STAND-01, and WD-01..03 exist only in this
file. Standalone-first (R9/D9) applies to every BuffDeck card: the
absent-Lan-Mouse case is part of acceptance. Lan Mouse tasks stay
independent and do not require BuffDeck. DESK-01..05 (v3) are defined only
in this file; they use Hyprland and Freebuff Desktop, never Lan Mouse.
UPROJ-01..04, LAYOUT-01, READY-01/02, QUE-01..08 (v4), CHAT-01..03,
DESK-06..07, PROJ-01..06 (v5/v6), LOGIN-01/02, ASST-01/02, CALM-01,
and WIN-02..07 (v6; Phase 4D) are also defined only in this file. Order:
single-PC main flow first (UPROJ-01, LAYOUT-01, CHAT-01..02, DESK-02/06,
PROJ-01..06, LOGIN-01/02 are done; then CHAT-03, DESK-03/04, WD-01..03,
CALM-01/ASST), Windows PC next (WIN-02..07), and **Phase 5 (Queue & Away,
QUE-01..08) is last**. Section 14 holds the one ordered roadmap.

Precedence: where this spec and `INTEGRATION-LAN-MOUSE.md` differ on the
standalone-first constraints (optional pairing fields, firewall opens
4242/4243 only when Lan Mouse is installed, provisioning skipped when
absent, absent-case copy), this spec wins. The Lan Mouse agent mirrors
those changes in `dist/INTEGRATION.md`.

#### Phase 0 - Contract, recon, visibility (start now)

**DB-01 - Freebuff Desktop bridge recon (BuffDeck)**
- Files: none edited in the app; findings appended to this spec's
  `## 15. Findings` log and shared to a2a note.
- Work: read only. Confirm what the desktop app exposes: (a) `freebuff://`
  URL scheme routes (copy `resources/app.asar` from the running mount or the
  AppImage to `/tmp` and search for protocol/route strings; delete the copy
  after); (b) command-line flags for opening/focusing a thread; (c) window
  focusing via `hyprctl clients` / `wl-copy`/compositor tools; (d) any local
  IPC, socket, or HTTP endpoint; (e) whether the app accepts `--user-data-dir`
  or has a single-instance lock that affects launching.
- Deliverable: a short findings section: for each item, the exact tested
  command or "not available" with evidence; one recommended "Open in
  Freebuff Desktop" method and one fallback.
- Acceptance: a concrete, non-destructive open method (or a documented
  "launch only"); no changes to Freebuff Desktop files or config; no GUI
  window is opened without the user's OK (static checks first; ask the user
  for the one live click test).
- Test: manual; record evidence (strings found, command output) in the
  findings log. Size S/M. Depends: nothing.

**DESK-01 - Desktop pane, multi-profile and sign-in recon (BuffDeck)**
- Files: none edited in the app; findings appended to section 15 and the
  a2a note. Read-only commands only, plus one safe GUI test with the user's
  OK on a throwaway profile.
- Work: confirm what exists before building DESK-02..05:
  (a) Hyprland: window lookup (`hyprctl clients -j`; class
  `codebuff-freebuff-desktop`, pid, profile from `--user-data-dir` in
  `/proc/<pid>/cmdline`), and the exact runtime `hyprctl dispatch` commands
  to move the window to BuffDeck's workspace beside BuffDeck, stash it in
  `special:desktop`, and toggle it back. Workspace 1 already holds a `foot`
  terminal beside `buffdeck`, so record what `open_beside` should do with
  other tiled windows (dedicated workspace, group/tab, or split);
  (b) multi-profile: launch the AppImage with
  `--user-data-dir=/tmp/fb-profile-test` and check whether a 2nd instance
  starts beside the existing one (single-instance lock per profile), its
  window class, and its PSS; check how 2 profile windows behave with stash
  and show (only one window beside BuffDeck, the other hidden) and how to
  match each window to its profile reliably; delete the temp profile after;
  (c) sign-in and session: `https://freebuff.com/auth/complete` ->
  `freebuff://auth/complete` (found in `app.asar`); where the session lives
  in a profile (`Cookies`, Local Storage, safeStorage?); how a session is
  detected without reading secret values (session-file presence?); what the
  app's Sign out does; whether saved credentials can complete sign-in;
  whether the CLI `login` / `credentials.json` token can be reused (only if
  the vendor supports it);
  (d) deep-link routing for a second profile: the `freebuff://` MIME
  handler runs the default profile (`Exec=freebuff.AppImage %U` without
  `--user-data-dir`), so test how a secondary profile completes browser
  sign-in (in-window login, forwarding, or a manual step) and record the
  workable method;
  (e) eviction safety: whether clearing `Cookies`/Local Storage after every
  process for a profile has exited reliably signs that account out, and
  what happens to sessions after a crash, a manual launch, or two instances
  at once.
- Deliverable: for each item the exact tested command or "not available"
  with evidence; one recommended pane command set; one recommended
  eviction/sign-out method; one sign-in detection rule; one secondary
  sign-in method.
- Acceptance: no writes to `~/.config/freebuff-desktop` or the user's
  `~/.config/Freebuff`; temp profile deleted; GUI test only with the user's
  OK; findings recorded in section 15 and a2a.
- Test: manual; evidence recorded. Size S/M. Depends: nothing.
- **v4 status (2026-12-17):** pane commands verified live on Hyprland 0.57.2 (see findings log): Lua-expression dispatches, `splitratio 1.24 exact`, workspace 1 keeps its `foot` tile and the split applies to BuffDeck+Desktop (62/38 region); exact screen-wide 62/38 when only those two windows are present. Items (b)-(e) (second profile, sign-in, secondary-profile routing, eviction safety) stay open for DESK-03.

**UX-00 - Comfort audit and defaults (BuffDeck)**
- Files: this spec (section 7/8 updates), no code.
- Work: measure current type sizes on every screen, list what scales and
  what does not, pick the Comfort preset (110% or 125%), pick the density
  options, pick the focus-mode key and what it hides. Also check the
  Freebuff Desktop app's own zoom/density setting read-only and ask whether
  to record a recommended zoom in this spec (do not change app settings
  without the user). Ask the user the comfort questions in section 13
  (questions 2, 8, 9) and record the answers here.
- Deliverable: final R2/R3 details; exact file list for WD-03; answer on the
  Desktop app's own zoom.
- Acceptance: the user's choices recorded; WD-03 can be picked up without
  new decisions. Size S. Depends: nothing.

**STAND-01 - Standalone guard (BuffDeck)**
- Files: `scripts/e2e.sh` (standalone check), `README.md` (one line: Lan
  Mouse is optional), tests if the script needs a flag.
- Work: add a standalone check to `scripts/e2e.sh` that runs all six
  suites with `BUFFDECK_LAN_MOUSE_BIN=/nonexistent` passed to `launch_app`
  the same way `BUFFDECK_CLI_BIN=$FAKE` is passed (no temp PATH: `launch_app`
  uses `env -i PATH="$PATH"`, and filtering PATH would drop `buffdeck-msg`
  and other `~/.local/bin` tools). Fail the check if any per-suite `*.log`
  file contains Lan Mouse error text. On this PC `lan-mouse` is installed at
  `/home/bindles/.local/bin/lan-mouse`, so the absent case must be
  simulated. Add one README line that Lan Mouse is an optional add-on.
- Acceptance: the standalone check passes today (before any bridge code);
  all six suites pass with `BUFFDECK_LAN_MOUSE_BIN=/nonexistent`; the same
  suites pass with the fake CLI once BD-01 lands; README states Lan Mouse
  is optional.
- Test: run `scripts/e2e.sh` standalone + `all`. Size S. Depends: nothing.
  Owner: standalone-guard stream.

**LM-01 - `lan-mouse status --json` (Lan Mouse; details in the base draft)**
- Schema v1 JSON: services, peer (name/ip/edge), input, data_link, transfer,
  handoff (active/title/peer/allow/edge), version.
- BuffDeck needs: stable field names; exit 0 with services down; answer
  under 1 s; no secrets. Size S. Depends: nothing.

**BD-01 - DESKTOP LINK card, read-only (BuffDeck; extends the base card)**
- Files: new `src/desktop_link.rs`; `src/views_fleet.rs`; `src/app.rs`
  (tick call only); `src/fleet.rs` or `src/control.rs` only if the loopback
  status route is added here (prefer BD-02 for routes to keep `control.rs`
  single-owner).
- Work: look up the CLI (`BUFFDECK_LAN_MOUSE_BIN`, else `lan-mouse` on
  `PATH`); parse `lan-mouse status --json` (schema 1); run it off the UI
  thread with a short timeout and cache the result; a `LanMouseState`
  (`Absent`, `Down`, `Waiting`, `Connected`) from the JSON; Fleet card with
  one status line, peer + edge, last transfer, allow count, and **Fix
  connection** button (BD-02 wires it; in BD-01 it may show "coming next" or
  be hidden if BD-02 is not merged yet - do not ship a dead button).
- Acceptance: card shows live state from the real CLI when installed; when
  the CLI is absent (missing from `PATH` or `BUFFDECK_LAN_MOUSE_BIN` points
  to a missing file) it shows the quiet "Lan Mouse not installed
  (optional)" line, no toast, no polling, no buttons; all other Fleet cards
  look the same as today; status command never runs on the UI thread;
  absent/corrupt JSON never panics.
- Test: unit tests for the parser and state mapping with sample JSON and
  garbage; fake `lan-mouse` script via `BUFFDECK_LAN_MOUSE_BIN` for the
  runner; absent-CLI test; E2E UI suite screenshots with a fake CLI and
  without any CLI (standalone). Size M. Depends: LM-01 (can start with the
  schema-1 sample JSON and a fake CLI). Owner: BuffDeck desktop-link stream.

**WD-00 - This spec (BuffDeck) - DONE 2026-12-17**
- Deliverable: `UNIFIED-WORKSPACE-SPEC.md`, copy in Lan Mouse `dist/`,
  a2a note `buffdeck-workspace`, messages to `linux-buffy`, `windows-buffy`,
  and `gpt-6.3`.

#### Phase 0B - Desktop pane controller and desktop accounts (v3, after DESK-01)

**DESK-02 - Desktop pane controller: tile beside, stash, toggle (BuffDeck)**
- **v4 status (2026-12-17): backend DONE.** `src/desktop_pane.rs` (19 unit
tests) with `status|show|stash|toggle [--json]`, `src/main.rs` early
`--desktop-pane` flag, `scripts/buffdeck-desktop.sh`, live verified on
Hyprland 0.57.2 (show/stash/toggle). Remaining for this card: Deck header
chip, quick-switcher entries, in-app key, and account-aware window matching
for 2 warm profiles (with DESK-03; UI work in DESK-04).
- Files: new `src/desktop_pane.rs` (done); `src/app.rs` (key dispatch +
  refresh);
  `src/views_deck.rs` (pane chip + buttons); tests. Owns no desktop-link or
  desktop-handoff file. Coordinate `views_deck.rs`/`app.rs` with WD-01/WD-02
  (one owner at a time; see 9.3).
- Work: implement Layer C2.1: Hyprland detection (`hyprctl`, test override
  `BUFFDECK_HYPRCTL_BIN`); parse `hyprctl clients -j`; match the desktop
  window by class `codebuff-freebuff-desktop` + profile from
  `--user-data-dir`; actions `open_beside`, `stash`, `show_beside`, `toggle`,
  `focus`, all acting on the active account's window only; one key
  (`Ctrl+Shift+D` proposed); Deck header chip (Beside / Stashed / Closed /
  Unavailable); refresh on demand, interval no shorter than 2 s, no timer
  when the pane is closed; launch via the AppImage/desktop entry; fallback
  (no Hyprland) = launch when no Freebuff Desktop process is running (never a
  second instance) with a quiet hint; runtime `hyprctl dispatch`
  argv only, no config edits; use the DESK-01 command set for workspace 1
  when other windows (for example `foot`) are there.
- Acceptance: fake `hyprctl` tests cover parsing, all actions, window
  matching for 2 profiles (standby window stays hidden), and non-Hyprland
  fallback; with the real desktop (user OK), one key tiles the active window
  beside BuffDeck and one key stashes/shows it; `toggle` never shows 2
  desktop windows; toggle never spawns a second instance; stash/show works
  with Lan Mouse absent; BuffDeck idle PSS growth 20 MB or less.
- Test: unit tests + fake `hyprctl` + E2E no-panic render; manual real check
  with user OK. Size M. Depends: DESK-01.

**DESK-03 - Desktop accounts, warm pool (max 2), guard (BuffDeck)**
- Files: new `src/desktop_accounts.rs` (account book/config only), new
  `src/desktop_sessions.rs` (single state owner: state type, session
  detector, warm pool, guard, eviction); `src/views_settings.rs` (account
  manager, after WD-03 or by the same owner); `src/config.rs` (settings);
  tests.
- Work: implement Layer C2.2: account book (label, email, profile folder,
  pinned flag, optional keyring reference); slot 0 = existing
  `~/.config/Freebuff` (pinned by default), extra accounts under
  `<buffdeck_home>/desktop-accounts/<id>` (0700);
  `MAX_SIGNED_IN_DESKTOP = 2` hard constant; setting "Signed in at once:
  1 (default) / 2 (opt-in)"; single `DesktopAccountState` and detection
  function in `desktop_sessions.rs` (UI reads only its snapshot); warm swap
  (stash active, show standby via DESK-02; no relaunch); cold swap: show
  which account signs out (confirm before a pinned or active account; pick
  the LRU non-active non-pinned warm account), SIGTERM its main pid, wait
  until every process with that `--user-data-dir` exits (up to 5 s, then
  SIGKILL), clear its session files, verify, launch target profile, sign in
  (if the user must finish, show "Sign in to finish"); sign-in completion
  detection per DESK-01 (no secret values read; user confirms email/label);
  pinning rules; guard at start, switch, exit, and a slow timer (60 s or
  more); standby auto sign-out on exit and after 30 min idle (default on,
  configurable); remove account clears its profile after confirm;
  credentials in the OS keyring only if DESK-01 proves usable (else no
  password storage); honest state labels.
- Acceptance: fake launcher + temp profile dirs test: 3rd launch evicts the
  LRU non-pinned account, never more than 2 running or session-holding
  profiles; a pinned account is never auto-evicted and a pinned/active
  sign-out asks first; eviction waits for all profile processes to exit
  before clearing, and a slow child is killed after the timeout; guard
  clears a planted extra session and logs one action row; the slow timer
  catches a planted session while running; cap cannot be set above 2; no
  secret appears in config, logs, backups, History exports, or messages;
  standby auto sign-out fires on exit and on fake idle clock; removing an
  account clears its folder only after confirm; cold swap shows UI feedback
  immediately.
- Test: unit tests for the pool state machine, guard, eviction ordering,
  pinned rules; fake profile dirs; no real GUI launch in unit tests. Size L.
  Depends: DESK-01.

#### Phase 1 - One-touch actions and file push

**LM-02 - `lan-mouse events --json` (Lan Mouse; details in the base draft)**
- NDJSON events: `link_up`, `link_down`, `file_sent`, `file_received`,
  `handoff_started`, `handoff_ended`, `handoff_failed`; one process; clean
  SIGTERM exit. Size M. Depends: LM-01.

**LM-03 - `lan-mouse files send --path <p> --peer <ip>` (Lan Mouse; details in the base draft)**
- Sends files/folders over TLS 4242 without touching the clipboard; same
  limits, safe names, and notifications; document IPC-to-daemon or direct
  link; stable exit code + one-line result. Size M. Depends: nothing new.

**BD-02 - DESKTOP LINK actions (BuffDeck; extends the base card)**
- Files: `src/desktop_link.rs`, `src/views_fleet.rs`, `src/control.rs`
  (loopback `/ctl/desktop-link` and `/ctl/desktop-link/action`), `src/msg_cli.rs`
  (`buffdeck-msg desktop ...`), tests.
- Work: **Fix connection** runs `lan-mouse handoff ensure`; **Send window**
  uses the allow list / window target from `lan-mouse handoff list` (no free
  shell text); **Push files** takes a path from an input box, validates it
  exists, and runs `lan-mouse files send --path <p> --peer <peer>`; all run
  as argv arrays on a worker thread with timeout; log each action as a
  `LogState::Action` row and toast the result. Peer list comes from
  BuffDeck peers / Lan Mouse status. Buttons exist only when Lan Mouse is
  installed; CLI lookup is the same as BD-01.
- Acceptance: each button runs the CLI and shows the result; while Lan
  Mouse is absent or the CLI fails, no buttons show, routes return a
  readable "Lan Mouse not installed" (or the CLI error) and change nothing;
  action row appears in the log; no arbitrary shell execution; UI never
  blocks.
- Test: fake `lan-mouse` script tests for success/failure; an absent-CLI
  test that confirms no buttons, no polling, and no error toast; unit tests
  for the allow-list actions; E2E no-panic render in both modes. Size M.
  Depends: BD-01.

**BD-03 - SEND TO OTHER PC on attachments and exports (BuffDeck; extends the base card)**
- Files: `src/attachments.rs` / `src/views_messages.rs` (FILES block),
  `src/views_history.rs` or backup card for exports, `src/desktop_link.rs`,
  tests.
- Work: **SEND TO OTHER PC** button calls `lan-mouse files send` with the
  file path and chosen peer; show progress/result in the card and action
  log; never auto-send. The button shows only when Lan Mouse is installed
  and a Lan Mouse peer is known; without Lan Mouse, attachments and exports
  work as today (no button, no error).
- Acceptance: the file lands in the other PC's `Downloads/Lan Mouse` with
  the same bytes and a desktop note; failed send leaves no partial file
  (Lan Mouse behavior) and shows an error; Lan Mouse absent = button
  hidden, nothing changes, no error toast.
- Test: fake CLI test; absent-CLI test (button hidden, no error); manual
  two-PC check later. Size M. Depends: LM-03, BD-02.

**EVT-01 - Lan Mouse events in BuffDeck (BuffDeck; extends the base card)**
- Files: `src/desktop_link.rs`, `src/notify.rs`/`src/app.rs`, `src/control.rs`, tests.
- Subscribe to `lan-mouse events --json` on a worker thread if present, else
  poll `status --json` (only when Lan Mouse is installed); file
  received/sent and handoff started/ended become a toast/notification + one
  action row; de-duplicate poll vs events.
- Acceptance: one event = one log row + one notification; missing event
  stream falls back to polling without errors; Lan Mouse absent = no
  subscriber, no poll timer, no errors. Size S/M. Depends: LM-02, BD-01.

#### Phase 2 - One pairing, one firewall

**PAIR-01 - Optional Lan Mouse fields in BuffDeck pairing (BuffDeck; details in the base draft)**
- `/pair/complete` accepts and returns optional `lan_mouse_fp` (64 hex),
  `lan_mouse_ip`, `edge`; old payloads stay valid. Files: `src/peers.rs`,
  `src/fleet.rs`, `src/control.rs` (pair complete), tests. Acceptance:
  pairing between two PCs works with no Lan Mouse on either PC, on one PC,
  and on both; no field is required. Size M. Depends: nothing.

**PAIR-02 - Provision Lan Mouse from BuffDeck pairing (BuffDeck)**
- Files: `src/desktop_link.rs`, `src/control.rs` (after pair success),
  tests.
- Work: after a successful pair, if both sides sent a fingerprint and the
  user opted in (section 8 / question 4), print the planned commands and
  back up the Lan Mouse `config.toml` (for example to
  `config.toml.bak-<timestamp>`) before the first write; then run the Lan
  Mouse CLI to authorize the peer key, add/update the client with the right
  position/edge, activate, save; idempotent; show what was done and the
  backup path; skip quietly if Lan Mouse is absent. On a write failure,
  restore the backup and report it.
- Acceptance: fake CLI test records exactly one set of calls and no
  duplicates on rerun; Lan Mouse missing on one or both PCs never fails
  pairing, shows no prompt, and shows no error; a simulated write failure
  restores the backup; manual two-PC pair with Lan Mouse installed produces
  a connected Lan Mouse link.
- Test: fake `lan-mouse` script recording argv; unit test for the edge to
  position mapping. Size M. Depends: PAIR-01, LM-01.

**PAIR-03 - Firewall and doctor check (BuffDeck + Lan Mouse; details in the base draft)**
- Files: `src/checks.rs`, `src/msg_cli.rs`, new helper module, tests.
- `buffdeck-msg firewall [--dry-run]` adds idempotent private-profile rules
  for TCP/UDP 8790, 8791 (always) and 4242, 4243 (only when Lan Mouse is
  installed, or with `--with-lan-mouse`); ufw/firewalld on Linux; prints the
  Windows netsh commands for a Windows endpoint. `--doctor` reports whether
  the needed rules exist and never FAILs on missing Lan Mouse rules when
  Lan Mouse is absent; prints planned actions first; never silently
  elevates. Size S. Depends: nothing.

#### Phase 3 - One workspace and comfort

**WD-01 - Desktop thread actions: Open in Freebuff Desktop / Continue in CLI (BuffDeck)**
- Files: new `src/desktop_handoff.rs` (command building + safe argv runner
  for open/continue), `src/desktop.rs` (read-only helpers),
  `src/views_history.rs` (desktop detail), `src/views_deck.rs` (handoff),
  `src/app.rs` (action dispatch), tests. Owns no file of the desktop-link
  stream.
- Work: on a desktop thread (History detail and Deck desktop strip):
  **OPEN IN FREEBUFF DESKTOP** uses the DB-01 method (deep link, focus, or
  launch) through an argv runner (no shell); **CONTINUE IN CLI** switches to
  Deck, sets the folder to the thread's project folder when it exists, starts
  a CLI tab if needed, and prefills the message box with a short continuation
  prompt built from the thread title and last prompt (user edits and sends).
  Nothing is written to desktop data. If the folder is gone, show a warning
  and use the current folder.
- Acceptance: buttons work for a real desktop thread; missing project folder
  gives a clear message; desktop DB files are unchanged (mtime check in
  test); no CLI is started without an explicit click; fake launcher script
  test. Size M. Depends: DB-01.

**WD-02 - Deck DESKTOP strip and quick-switcher actions (BuffDeck)**
- Files: `src/views_deck.rs`, `src/actions.rs` (palette actions), `src/app.rs`
  (dispatch), tests.
- Work: compact DESKTOP card on Deck (when desktop data exists) with up to
  three active/recent desktop threads (title, project, state) and the WD-01
  buttons; quick switcher entries: desktop threads (open in Desktop /
  continue in CLI), **Focus mode**, and existing screens/tabs (always);
  **Repair Lan Mouse link**, **Send window**, **Push files** (only when Lan
  Mouse is installed). Reuse the desktop scan data; no new polling.
- Acceptance: card renders with seeded desktop data and hides cleanly when
  there is none; palette rows run the same actions as the buttons; with Lan
  Mouse absent the palette has no Lan Mouse entries and no errors; E2E UI
  screenshot shows the card in both modes. Size M. Depends: WD-01, BD-02.

**WD-03 - Comfort: real root scale, Focus mode, Comfort preset (BuffDeck)**
- Files: `src/scale.rs`, `src/widgets.rs`, `src/views_common.rs`, every
  view's local text/card sizes (`views_deck.rs`, `views_fleet.rs`,
  `views_stats.rs`, `views_history.rs`, `views_messages.rs`,
  `views_settings.rs`, `charts.rs`), settings + tests, E2E.
- Work: apply the root scale factor to cards, panels, charts, and view-local
  text (not only widgets/terminal); add the Comfort preset choice and keep
  100% unchanged; add Focus mode per UX-00 (hide rail/sidebar, one key to
  toggle, remembered in settings); verify no clipped primary controls at
  1280x720 and at the Comfort scale; keep `reduce_motion` honest.
- Acceptance: at 100% the existing screenshots look as before; at Comfort
  scale a new E2E screenshot has no clipped primary buttons or cut titles;
  Focus mode toggles with one key and restores the layout; unit tests for
  scale helpers and focus state.
- Test: unit tests for scale/focus; E2E UI + Deck suites; release build.
  Size L. Depends: UX-00.

**UX-01 - One status vocabulary in both UIs (BuffDeck + Lan Mouse; details in the base draft)**
- Copy only: Fleet DESKTOP LINK card and the Lan Mouse simple view use the
  same state words and a **Fix connection** action; when Lan Mouse is not
  installed, both use the same quiet "Lan Mouse not installed (optional)"
  wording. Size S. Depends: BD-01. Owner: BuffDeck copy (Fleet card) in the
  desktop-link stream; Lan Mouse simple-view copy by the Lan Mouse agent.

#### Phase 3B - Deck account switcher, pane UI, benchmark (v3, after WD-02 and DESK-02/03)

**DESK-04 - Account switcher and pane controls in Deck and quick switcher (BuffDeck)**
- Files: `src/views_deck.rs`, `src/actions.rs`, `src/app.rs`,
  `src/views_settings.rs` (account setup flow), tests.
- Work: Deck header account chip (active account + state) and pane chip
  from DESK-02; account menu: switch (warm = instant; cold = immediate
  progress, "sign out X and switch to Y?" confirmation when needed, then
  result or "Sign in to finish"), set up new account (opens Freebuff Desktop
  with a fresh profile; if the pool is full, ask which account to sign out
  first; when sign-in finishes, confirm the email/label from DESK-01
  detection), pin/unpin, remove account; pane actions: **Show desktop
  beside**, **Stash desktop**; quick switcher entries: desktop accounts,
  show/stash desktop; action log rows and toasts; never show more than 2
  accounts as "Signed in"; cold accounts say "Ready (not signed in)".
- Acceptance: UI/E2E with 4 accounts seeded (fake sessions): at most 2
  "Signed in"; warm switch triggers no process start; cold switch shows
  progress immediately and ends in signed in or a clear sign-in prompt;
  pinned account sign-out always asks; pane actions run from palette and
  buttons; no Lan Mouse dependency; readable errors. v4: call the existing
  `desktop_pane::{status,show,stash,toggle}` API directly (no duplicate
  hyprctl code); show the current toggle key (`SUPER + ALT + D` by default)
  in the chip tooltip.
- Test: E2E UI screenshot + unit tests for menu state mapping. Size M.
  Depends: DESK-02, DESK-03, WD-02.

**DESK-05 - Speed and memory benchmark + budget guard (BuffDeck)**
- Files: new `scripts/bench-desktop-pane.sh`; `README.md` (one line about
  the pane); tests for the refresh timer; this spec's findings log.
- Work: measure on this PC (real window moves only with user OK): BuffDeck
  PSS before/after enabling pane + accounts (budget 20 MB or less); stash
  and show latency (budget under 100 ms); warm account swap (budget under
  1 s, target 300 ms); cold swap click-to-window or click-to-sign-in-prompt
  (budget under 5 s); process count (no extra renderer/GPU process from
  BuffDeck; desktop instances 1 by default, 2 only opt-in); cold accounts
  0 processes and 0 MB; record the desktop instance baseline and BuffDeck
  baseline. Add a unit test that the pane refresh interval is no shorter
  than 2 s and that no timer runs while the pane is closed.
- Acceptance: script prints a table; numbers meet budgets or misses are
  reported with a cause and a follow-up task; results recorded in section
  15 and the a2a note; README mentions the pane and its memory rule.
- Test: run the benchmark once with user OK. Size S/M. Depends: DESK-02,
  DESK-03, DESK-04.

#### Phase 4 - Decision after real use

**MERGE-01 - Merge decision note (all agents + user; details in the base draft)**
- After two weeks of daily Phase 0-3 use, write a one-page note (a2a +
  shared folder): keep the bridge, unify the launcher, or merge. Collect
  window switches per day, desktop opens/continues, files pushed, handoffs,
  failures, and user feedback; the user signs off. Size XS. Depends: Phases 0-3.

**WIN-01 - Windows-side bridge (parked; details in the base draft)**
- Windows stays a Lan Mouse endpoint. Revisit a Windows control panel only
  if the user asks (reuse LM-01 JSON + a local loopback endpoint). Size M.

#### Phase 4B - Unified project, project-manager and dual-PC readiness (v4; optional hooks never block the main flow)

**UPROJ-01 - Open-folder contract and desktop folder precedence (BuffDeck) - DONE 2026-12-17**
- Files: `src/control.rs` (`POST /ctl/open-folder`, validation, queue),
  `src/msg_cli.rs` (`buffdeck-msg open-folder <folder>`, help line),
  `src/app.rs` (tick drains and starts the lowest free slot in the folder,
  switches Deck, toast), `src/desktop.rs` (`desktop_home` precedence),
  `scripts/e2e.sh` (`open-folder` suite). Owned by the UPROJ stream.
- Work: implement Layer F.1/F.2: folder validation (existing dir, `~/`
  expansion, HTTP 400 `folder not found`), queue cap 32, `spawn_session_in`
  in the lowest free tab (window None), Deck active tab + toast; if no free
  tab: amber toast + log, never stops tabs; `desktop_home()` =
  `BUFFDECK_DESKTOP_HOME` -> `~/Work/desktop` with `state.json` ->
  `~/.config/freebuff-desktop`; help text contains `open-folder`.
- Acceptance (met): `scripts/e2e.sh open-folder` PASS; `scripts/e2e.sh
  tabs` PASS; `cargo test` 236 passed, 1 ignored; clippy clean; `buffdeck
  --fleet-json` accounts already have name/status/cwd/live for ProjMap.
  Running BuffDeck must restart to get `open-folder`.
- Test: done (unit + e2e). Size S. Depends: nothing.

**LAYOUT-01 - Default desk layout in Hyprland (BuffDeck, one-time setup) - DONE 2026-12-17**
- Files: `scripts/buffdeck-desktop.sh` (new, shared with DESK-02),
  `src/desktop_pane.rs` + `src/main.rs` (shared with DESK-02), and the
  user-requested Hyprland setup: `~/.config/hypr/buffdeck.lua` (new) + one
  `require("hypr.buffdeck")` line in `~/.config/hypr/hyprland.lua` (backup
  `hyprland.lua.bak-buffdeck-20261217`).
- Work: the user asked for the default view BuffDeck left 62% / Freebuff
  Desktop right 38% tiled, with one key to show/stash it. Backend
  `status|show|stash|toggle [--json]`; key `SUPER + ALT + D` runs
  `scripts/buffdeck-desktop.sh toggle`; reload with `hyprctl reload`, check
  `hyprctl configerrors` and the registered bind.
- Acceptance (met): live show/status/stash/toggle verified on Hyprland
  0.57.2 (geometry, state, message in section 15); `configerrors` empty;
  bind registered; existing `foot` tile untouched; no writes to desktop
  profiles. Remaining in-app controls: DESK-04.
- Test: live check + 21 unit tests in `desktop_pane.rs`. Size S. Depends:
  DESK-02 backend.

**UPROJ-02 - Unified project view and selector (BuffDeck)**
- Files: new `src/project.rs` (project identity from folder + read-only
  `.freebuff/project-id`, display name, short id; pure helpers),
  `src/views_deck.rs` (Deck project chip + menu), `src/app.rs` (selection,
  open folder), `src/desktop.rs` (read-only helpers), tests.
- Work: current project chip in Deck header: folder name, short project id
  when `.freebuff/project-id` exists, count of live tabs in it; menu lists
  folders from live tabs, desktop projects, and recent folders; choosing
  one opens it in the next free tab via the same path as `open-folder`;
  desktop threads and (after Phase 5) queue items filter by project; never
  writes `.freebuff/project-id`, `.projmap.json`, or desktop data; readable
  without a project id (folder name only).
- Acceptance: seeded folders with and without `.freebuff/project-id` show
  the correct name/short id (file bytes unchanged); chip switches projects
  and opens a tab in the chosen folder; no ProjMap/peer/Lan Mouse
  dependency; E2E UI screenshot at 125% comfort; unit tests for parsing and
  display helpers. Size M. Depends: UPROJ-01, WD-01.

**UPROJ-03 - Project-scoped actions and queue filter (BuffDeck)**
- Files: `src/rules.rs`, templates, light edits in `src/views_deck.rs`,
  `src/queue.rs` + queue UI after Phase 5, tests.
- Work: templates, optional user-set rule scope, history filter, and queue
  items carry the project id/folder; **Queue & Away** runs the active
  project by default (or all projects if none is selected); the while-away
  summary groups by project. Purely optional: nothing requires ProjMap.
- Acceptance: queued items run in the right folder/project; the filter shows
  the active project's queue; defaults unchanged when no project is
  selected; unit tests. Size S/M. Depends: UPROJ-02, QUE-05, QUE-06.

**UPROJ-04 - Project manager bridge polish (BuffDeck + ProjMap)**
- Files: `scripts/install.sh` (optional PATH link), `src/main.rs`
  (`--status-json` only if ProjMap asks), `README.md`, this spec. ProjMap
  side is changed by its owner; reference only
  `~/Projects/projmap/src/projects.rs`; never edit ProjMap code here.
- Work: make `buffdeck` and `buffdeck-msg` discoverable by ProjMap (PATH or
  `<BUFFDECK_HOME>/bin`; until installed, document `PROJMAP_BUFFDECK_BIN=<path
  to buffdeck>`); verify `open-folder` + `--fleet-json` end to end
  with ProjMap; add `buffdeck --status-json` (schema 1: `accounts[]` with
  slot/name/status/live/cwd/project/project_id, `desktop_pane` state,
  `queue` counts by state) only when ProjMap's owner asks; document the
  contract; confirm ProjMap never calls `hyprctl` and BuffDeck never edits
  existing ProjMap files (new-project only adds its own entry).
- Acceptance: with ProjMap running, a project row shows BuffDeck session
  state and **Open folder** starts the folder in BuffDeck's next free tab;
  missing helper degrades gracefully in ProjMap; no existing ProjMap file is
  modified by BuffDeck (new-project only adds its own entry); `--status-json` is additive and schema 1. Size S/M. Depends:
  UPROJ-01, UPROJ-02.

**READY-01 - Peer-ready queue contracts (BuffDeck; optional, after Phase 5)**
- Files: `src/queue.rs` (origin/peer fields), `src/control.rs` (read-only
  `/ctl/queue` summary), tests.
- Work: queue items carry `origin` (`local` or a peer name); optional
  read-only queue summary for local tools and a future paired PC; a peer
  may enqueue only when already trusted and a confirm policy allows it
  (default: local only); no new LAN port; the single-PC queue has zero
  dependency on this.
- Acceptance: local queue tests unchanged with no peer; a fake peer request
  is rejected unless enabled; no peer path can delay or block a local queue
  item. Size S. Depends: QUE-01, QUE-02, QUE-04.

**READY-02 - Optional dual-PC handoff of a queued project (design note, parked)**
- Files: this spec only; no code now.
- Work: note how a second PC could take a queued project folder, or show the
  desktop pane through an existing Lan Mouse handoff, without changing the
  single-PC flow. Revisit only after real single-PC queue use.
- Acceptance: a short design section added here when picked up. Size XS.
  Depends: Phase 5, Lan Mouse handoff available.

#### Phase 4C - v5: chat import, desk button, new project (2026-12-17)

**CHAT-01 - One-click CLI chat import in History (BuffDeck) - DONE 2026-12-17**
- Files: `src/history.rs` (`pick_import_chat`, `chat_externally_live`,
  tests), `src/app.rs` (`import_chat`, `import_latest_chat`, `slot_busy_now`),
  `src/views_history.rs` (button), `src/actions.rs`.
- Work: History detail button **IMPORT & RESUME** when the account has an
  idle/ended tab; a click while the account is busy is refused with a clear
  toast (fresh busy check: working flag, unclosed chat steps, output within
  3 s); a chat already open in the tab just focuses it; a chat owned by
  another live CLI process is refused (`chat_externally_live`); import
  resumes with `spawn_session_in(slot, Some(chat_id), ...)` in the chat's
  own account profile and folder (`--continue <chat_id>`); success is shown
  only when the spawn worked; never copies chats across accounts.
- Acceptance: one click resumes an external CLI chat with its old context;
  idle tab replaced; busy tab untouched with toast; picker and owner unit
  tests.

**CHAT-02 - Import latest CLI chat from keyboard and palette (BuffDeck) - DONE 2026-12-17**
- Files: `src/actions.rs`, `src/app.rs` (`import-latest-chat`, `Ctrl+Shift+I`).
- Work: pick the most recently updated non-desktop CLI chat that is not the
  live chat of any open tab and import it into its own slot.
- Acceptance: no eligible chat shows one quiet toast; a working target slot
  is refused; palette shows the action.

**CHAT-03 - Import verification, e2e and History polish (BuffDeck)**
- Files: `scripts/e2e.sh` (new `import-chat` suite with a fake CLI that
  records `--continue <id>`), `src/views_history.rs` (list chip "open in
  tab"), this spec.
- Work: live check after restart (import a chat made outside BuffDeck and
  confirm the old turns are in the tab); fake-CLI e2e for the History button
  and `import-latest-chat`; mark chats already open in a tab in the History
  list; confirm no cross-account copy and the working-tab refusal.
- Acceptance: e2e `import-chat` PASS; clicking an already-open chat focuses
  its tab instead of starting a second session. Size S. Depends: CHAT-01,
  CHAT-02.

**DESK-06 - DESK button and 64/36 desk layout (BuffDeck; optional comfort) - DONE 2026-12-17**
- Files: `src/desktop_pane.rs` (`open_desk`, `desk` CLI action, 27 pane
  tests), `src/views_deck.rs` (DESK button), `src/app.rs` (background job +
  tick result toast), `src/actions.rs` (`desk-open`),
  `scripts/buffdeck-desktop.sh`.
- Work: 1 desktop: BuffDeck 64% left, right column 36% = desktop top,
  terminal bottom; 2 desktops: desktop 1 / terminal / desktop 2. Reuse the
  running desktop windows (launch only when none) and one foot terminal
  (`--app-id=buffdeck-desk --title="BuffDeck Desk" --working-directory=<cwd>`);
  leave other tiles untouched; report partial layout instead of failing.
- Acceptance: live Hyprland check (1 desktop, verified 2026-12-17: BuffDeck
  1025 px, column 568 px, desktop 568x521 top, terminal 568x521 bottom, foot
  untouched); unit tests for the 2-desktop sequence and fallbacks.

**DESK-07 - Desk polish and live 2-desktop check (BuffDeck; after DESK-03)**
- Files: `src/desktop_pane.rs`, tests, this spec.
- Work: live check with 2 signed-in desktop clients (desktop 1 / terminal /
  desktop 2 in the 36% column); repeat press is idempotent; closing and
  reopening the desk terminal reuses or relaunches it; note when more than 2
  desktop windows exist. Must stay optional (D20).
- Acceptance: live root geometry matches the 3-stack within tolerance; test
  for repeat press and closed-terminal relaunch. Size S. Depends: DESK-03,
  DESK-06.

**PROJ-01 - ProjMap-compatible new project core (BuffDeck) - DONE 2026-12-17**
- Files: `src/project.rs` (6 tests), `src/control.rs` (`POST /ctl/new-project`),
  `src/main.rs` (`mod project;`).
- Work: `projects_root()` (`PROJMAP_ROOT` -> `~/Projects`), `validate_name`,
  `create_project`: README.md/AGENTS.md/TODO.md stubs (ProjMap rules), git
  init + initial commit, `.freebuff/project-id` (UUID v4, 0600) and
  `.freebuff/.gitignore`, `.projmap.json` update (version 1, sorted, atomic,
  `.bak`, archived kept, merges backup); success queues `open-folder`.
- Acceptance: unit tests + `new_project_creates_structure_map_and_queues_open`;
  invalid names 400 with a clear error; ProjMap code untouched.

**PROJ-02 - New project CLI helper and e2e (BuffDeck) - DONE 2026-12-17**
- Files: `src/msg_cli.rs` (`new-project <name>`), `scripts/e2e.sh` (`new-project`).
- Work: helper forwards to `POST /ctl/new-project`; help lists it; e2e
  runs against a temp `PROJMAP_ROOT` and checks rejection, structure, git,
  `.projmap.json`, and the folder opening in a live tab.
- Acceptance: e2e `new-project` PASS; `buffdeck-msg help` lists `new-project`.

**PROJ-03 - New project dialog with preflight checks (BuffDeck) - DONE 2026-12-17**
- Files: `src/views_deck.rs` (`render_newproj_dialog`, NEW chip),
  `src/app.rs` (`open_newproj_dialog`, `close_newproj_dialog`,
  `newproj_check_only`, `newproj_create_clicked`, `newproj_create_now`),
  `src/actions.rs` (`new-project`, `Ctrl+Shift+N`).
- Work: **NEW** chip / palette opens a centered dialog: name input,
  optional one-line idea, simple vs full toggle ("Simple: the folder is the
  project (default)" / "Full ProjMap setup"), CHECK button, primary CREATE
  button (becomes **CREATE ANYWAY** when warnings were shown; the second
  click creates), **OPEN PROJMAP**, **CLOSE**; the checks card lists
  overlapping projects (shared words + path), the machine-fit label +
  reasons, and notes. Checks run live in the tick while typing (and again on
  CHECK and CREATE); a clean project is created on the first CREATE click;
  with warnings the first CREATE click turns the button into **CREATE
  ANYWAY** and the next click creates; errors show inline and keep the dialog
  open; Esc (from any focus) or backdrop closes. On success the folder opens
  in the next free tab.
- Acceptance: `cargo check`, clippy, fmt clean; checks behave the same as
  `new-project` (unit + e2e `project-tools`); e2e `ui` renders and
  screenshots the dialog with live checks via `BUFFDECK_DEV_NEWPROJ`; works
  with no ProjMap running. Size S/M. Depends: PROJ-01..02, PROJ-04.

#### Phase 4D - v6: preflight checks, simple project, ProjMap popup, send-to-PC, seamless login, Buffy plan, Windows target (2026-12-17)

**PROJ-04 - Preflight checks core: idea overlap + machine fit (BuffDeck) - DONE 2026-12-17**
- Files: `src/project.rs` (`SimilarProject`, `MachineCheck`, `Preflight`,
  `preflight`, `preflight_json`, `create_project_simple`, 8 new tests),
  `src/control.rs` (`POST /ctl/project-check`, `/ctl/new-project` takes
  `{name, idea, full}`), `src/msg_cli.rs` (`new-project <name> [--idea
  <text>] [--full] [--check]`), `scripts/e2e.sh` (`project-tools`).
- Work: (1) overlap scan over existing projects and folders: idea words
  and name words against project names, folder names, README/TODO text;
  returns sorted matches with shared words and path; (2) machine fit from
  tool/OS keywords: Windows-only -> `windows` ("Windows PC"), Linux-only ->
  `here`, both -> `split`, none -> `here`; reasons + tools listed; (3)
  notes for name/folder/root (exists, root). `--check` prints checks and
  creates nothing; `--full` uses the old full ProjMap structure; default
  is the simple folder. Warnings never block.
- Acceptance: unit tests for overlap, Windows fit, Linux fit, notes;
  e2e `project-tools` PASS (overlap with existing README, Windows fit,
  `--check` creates no folder, simple default empty, `--full` structure).
  Size M. Depends: PROJ-01..02.

**PROJ-05 - ProjMap popup + Deck chips (BuffDeck) - DONE 2026-12-17**
- Files: `src/project.rs` (`projmap_bin`, `projmap_bin_in`,
  `projmap_running_pids`, `open_projmap`, env `PROJMAP_BIN`),
  `src/control.rs` (`POST /ctl/open-projmap`), `src/msg_cli.rs` (`projmap`,
  alias `open-projmap`), `src/views_deck.rs` (PROJMAP, SEND PC, NEW chips),
  `src/app.rs` (`open_projmap_action`), `src/actions.rs` (`open-projmap`).
- Work: **PROJMAP** chip (and dialog button, palette, `buffdeck-msg
  projmap`) launches ProjMap detached (release binary `~/Projects/projmap/
  target/release/projmap` or `~/.local/bin/projmap`, `PROJMAP_BIN`
  override) or focuses the running ProjMap window via `hyprctl`.
- Acceptance: e2e `project-tools` fake `PROJMAP_BIN` marker PASS; help
  lists `projmap`; ProjMap code untouched.

**PROJ-06 - One-click SEND PC via Lan Mouse clipboard (BuffDeck) - DONE 2026-12-17**
- Files: `src/project.rs` (`LanPeer`, `parse_lan_status`, `uri_list_for`,
  `send_to_pc_with`, `send_to_pc`, env `BUFFDECK_LAN_MOUSE_BIN`,
  `BUFFDECK_WL_COPY_BIN`), `src/control.rs` (`POST /ctl/send-to-pc`),
  `src/msg_cli.rs` (`send-to-pc <path>`), `src/app.rs`
  (`send_to_pc_action`, background thread + tick toast), `src/actions.rs`.
- Work: **SEND PC** takes the active live tab's folder (never falls back to
  `last_cwd`), checks `lan-mouse status --json` (transfer on, clipboard +
  files on, connected peer), then runs `wl-copy --type text/uri-list` with a
  percent-encoded `file://` URI and a 5 s timeout; toast says which peer
  received it; missing Lan Mouse, no peer, or transfer off gives a clear
  quiet message; never blocks.
- Acceptance: unit tests `parse_lan_status` / `uri_list_for`; e2e
  `project-tools` fake `wl-copy` captures a path with a space; live Lan
  Mouse status checked (peer `ASUS-TUF-Z790`, 10.0.0.184, connected,
  clipboard/files on, auto limit 2048 MB). Size M. Depends: PROJ-01..02.

**LOGIN-01 - Seamless login automation (BuffDeck) - DONE 2026-12-17**
- Files: `src/login.rs` (new: `login_prompt`, `login_url`, `is_http_url`,
  `LoginAuto` state machine, `LoginEvent`, 10 tests), `src/app.rs`
  (`login_auto` per tab, tick wiring, flexible `parse_screen_meta`, profile
  refresh 0.7 s while login active), `src/main.rs` (`mod login;`).
- Work: at spawn and every 1.3 s (max 5) send Enter; open a shown login
  URL once per distinct link through `BUFFDECK_OPEN_URL_BIN` (default
  `xdg-open`); detect signed-in and show one lime toast; after retries show
  one amber toast, not a stuck screen; state resets on spawn/close/dead.
- Acceptance: 10 state-machine unit tests; fake CLI login mode; e2e
  `login` PASS.

**LOGIN-02 - Fake login CLI + e2e suite (BuffDeck) - DONE 2026-12-17**
- Files: `scripts/fake-freebuff` (`FAKE_FREEBUFF_LOGIN=1`, drops the first
  Enter, prints `Press ENTER to login` + `https://example.test/login`,
  writes `{"email":"fake-login-a<slot>@example.test"}`, markers
  `FAKE_FREEBUFF_LOGIN_LOG`), `scripts/e2e.sh` (`suite_login`).
- Work: a1 seeded logged in, a2 started logged out via `open-folder`; no
  key press; e2e waits for credentials, checks the URL opened exactly
  once, a2 live and answering `ask`, markers `prompt`, `enter-dropped`,
  `enter`, `url`, `creds`, `ready`, no `timeout`, only one `prompt`.
- Acceptance: e2e `login` PASS (9.0 s). Live check with the real CLI login
  screen comes with the next app restart. Size S. Depends: LOGIN-01.

**ASST-01 - Ask Buffy helper (planned, optional; D25)**
- Files: new `src/buffy_help.rs` (pure builders), `src/views_deck.rs`
  (one calm card), `src/app.rs` (prefill into a free tab), `src/actions.rs`.
- Work: a small **Ask Buffy** button where the user already is (new-project
  dialog checks card, Deck empty state, maybe Fleet problems): offers 2-3
  one-click prompts such as "Explain these checks", "Write a short start
  brief for this project", "What should I do next?". Buffy is the Freebuff
  CLI agent BuffDeck already runs: the action opens/prefills a free tab
  with the prompt + a small context block (project path, checks, fleet
  state); nothing is auto-sent without the user's click/tweak; no new LLM
  backend, key, or network call; hidden when the CLI is missing.
- Acceptance: unit test for the prompt/context builder; fake-CLI e2e that
  the prompt is prefilled and not auto-sent; works with no Lan Mouse and no
  ProjMap. Size M. Depends: PROJ-04.

**ASST-02 - Buffy start brief and check narrator (planned, optional)**
- Files: `src/buffy_help.rs`, `src/project.rs` (check summary text),
  `src/views_deck.rs`, tests.
- Work: optional LLM-written summary of the preflight checks and a 3-line
  project start brief. Off by default; when enabled by the user, runs the
  installed CLI once in the new project folder (visible tab, never hidden,
  never on startup) or uses a local-only template when the CLI is absent.
- Acceptance: template path works offline; CLI path is one visible tab
  and one request; no key/config changes. Size M. Depends: ASST-01.

**CALM-01 - Less-overwhelm pass (planned, partly done)**
- Done in v6: NEW / PROJMAP / SEND PC chips, one-dialog project start with
  plain checks, automatic login (no "press Enter" chore).
- Work: review Deck empty state, first-run welcome checklist, and Fleet
  cards; one primary action + one sentence per card; hide advanced fields
  behind **More**; keep the palette as the single full list; no new
  animations (R4); copy is short and calm.
- Acceptance: screenshots at Comfort 125%; each card has one clear next
  action; no pulsing; R4 still passes. Size S. Depends: WD-02.

**WIN-02 - Windows build spike (BuffDeck on Windows)**
- Files: `docs/WINDOWS.md` (new build notes), `Cargo.toml`/`build.rs` if
  needed, CI-less local script `scripts/build-windows.sh`.
- Work: choose and install the Windows toolchain on this PC (mingw-w64
  gcc for `x86_64-pc-windows-gnu`, or MSVC on the Windows PC); run
  `cargo build --target x86_64-pc-windows-gnu` (or on Windows) against
  gpui 0.3 / gpui-kit 1.0 and list what compiles, what fails, and the
  smallest fixes (platform modules, `wl-copy`/hyprctl/`foot`/`sway` code
  behind `cfg(unix)`); record the result in this spec.
- Acceptance: one recorded answer: builds now / builds with listed patches
  / blocked by gpui; probe binary starts on Windows if it builds. Size M
  (spike). Depends: none; supersedes WIN-01 (parked).

**WIN-03 - Windows package and install**
- Files: `scripts/package-windows.ps1`, release notes, README Windows
  section.
- Work: zip or installer for `buffdeck.exe` + helper `buffdeck-msg.exe`;
  install to `%LOCALAPPDATA%\BuffDeck`; Start menu shortcut; data dir
  `%APPDATA%\BuffDeck`; uninstall; `--version`.
- Acceptance: clean Windows VM/PC installs, starts, and shows the Deck
  with the fake CLI; uninstall leaves no running process. Size M. Depends:
  WIN-02.

**WIN-04 - Fleet on Windows**
- Files: `src/fleet.rs`, `src/control.rs`, platform paths, Windows
  firewall prompt note.
- Work: LAN discovery, `/fleet` snapshot, pairing, signed messages, and
  peer queue/control work between Linux and Windows; firewall allow prompt
  on first share; same schema 1.
- Acceptance: Linux <-> Windows `buffdeck-msg list`, `ask`, and paired
  messages pass on the LAN; unpaired request refused (403). Size M.
  Depends: WIN-03.

**WIN-05 - Login and terminal on Windows**
- Files: `src/pty_session.rs` (ConPTY or portable-pty backend),
  `src/login.rs` reuse.
- Work: run the Freebuff CLI in a Windows terminal tab with the same
  seamless login (auto Enter, link open via `cmd /c start`, credential
  detection, one toast); profile folders under `%APPDATA%\BuffDeck\`.
- Acceptance: fake CLI login e2e on Windows; real CLI tab shows output
  and accepts input. Size L. Depends: WIN-03.

**WIN-06 - One-click receive/install on Windows (send-to-PC target)**
- Files: `scripts/install-from-share.ps1` or small receiver helper,
  `docs/WINDOWS.md`.
- Work: make the Linux **SEND PC** path one click on both sides: Lan Mouse
  delivers the shared project/app folder; Windows shows a toast/Explorer
  paste; optional helper turns a received BuffDeck zip into an installed
  app (`buffdeck.exe`) and a received project folder into an open tab.
- Acceptance: project folder sent from Linux pastes on Windows; app zip
  installs with one command; no new network port or service. Size M.
  Depends: WIN-03, PROJ-06.

**WIN-07 - Human test checklist on the 2nd Windows PC**
- Files: this spec (`docs/HUMAN-TEST.md`), no code.
- Work: short checklist the user runs on the real Windows PC: install,
  first start, CLI login, Fleet pair, project folder send Linux -> Windows,
  paste in Explorer, `ask` across PCs, restore session, report gaps.
- Acceptance: checklist written; each line has an expected result and a
  "log this if it fails" line. Size S. Depends: WIN-03..06.

#### Phase 4E - Multiple chats per account (v7, 2026-12-17)

**CHAT-04 - Up to 3 live chats per account (done in v7)**
- Files: `src/config.rs` (`EXTRA_CHAT_TABS`, `MAX_CHAT_TABS`, `tab_account`,
  `account_tabs`, `is_primary_tab`), `src/app.rs`, `src/views_deck.rs`,
  `src/actions.rs`, `src/scan.rs`, `src/restore.rs`, `src/ui_state.rs`,
  `scripts/e2e.sh` (`chats`), unit tests.
- Work: 12-tab pool (4 primaries + 2 extra chats per account); CHATS
  strip with chips, close and NEW CHAT; shortcuts `Alt+N`,
  `Alt+Left`/`Alt+Right`; per-tab terminal screen ids; launcher, restore
  banner, sidebar panels and inspect chips mapped to chat tabs; import
  while primary works opens an extra chat; `open-folder` fills extra chats
  after primaries; delivery falls back to a live extra chat when the
  primary is missing or dead; auto-reply finish from any tab of the
  account.
- Audit pass (same turn): account cards aggregate working/alive over all
  chats of the account; each account remembers its last active chat
  (`account_last_tab`); chat cycling is grouped by account (a1 Main ->
  a1 Chat 2 -> ...); extra chat chips show `Chat N · <title>`; History
  caption and button allow import into a free extra chat while the primary
  works; CLI update's STOP TABS AND UPDATE closes all 12 chats
  (`close_all_chats`); global shortcuts ignore keys while the New Project
  dialog is open.
- Acceptance: e2e `chats` PASS (3 live chats + ask; 4 busy primaries ->
  8 extras in the right account profiles; 13th folder fails cleanly; ask
  a1 still answers); UI multi-chat deck screenshot; unit tests for tab
  mapping, restore slots and action keys; all 11 e2e suites pass. Size M.
- Keep: primary invariants (Fleet/ask/mailbox/rules/control use
  tab == account); no new daemon, window, network call, or idle process
  for an unused chat slot.

**CHAT-05 - Chat tab polish (open, only if asked)**
- Files: `src/app.rs`, `src/views_deck.rs`, `src/actions.rs` (only on request).
- Work (only on request): rename a chat tab (local label), direct jump
  `Alt+Shift+1..3` for the active account's chat 1-3, or raise
  `EXTRA_CHAT_TABS` (needs a new cap test). Not planned by default: 2
  extra chats per account is the lightweight default.
- Acceptance: none until requested. Size S.

#### Phase 4F - Brain mode (v8, 2026-12-17)

**BRAIN-01 - One CLI account as the workspace brain (done in v8)**
- Files: `src/brain.rs` (new: playbook, office folder, single-line prompts,
  status JSON, AppView brain methods, 7 tests), `src/config.rs` (brain
  settings + clamp + test), `src/control.rs` (`POST /ctl/brain`, queue,
  status, validation helper + 2 tests incl. brain-tab reply routing),
  `src/pty_session.rs` (`BUFFDECK_TAB`), `src/msg_cli.rs` (`brain ...`),
  `src/app.rs`, `src/views_deck.rs` (BRAIN chip + dialog), `src/actions.rs`
  (`open-brain` `Ctrl+Shift+B`, `brain-away`), `scripts/e2e.sh` (`brain`,
  `ui` brain screenshot).
- Work: reserved first extra chat tab of the chosen account, brain office
  folder with AGENTS.md, user prompts and away ticks delivered only when
  idle/ready in the brain folder, away heartbeat runtime-only with
  idle/wake and dead-tab recovery, signed-in account guard, replies to the
  sending extra chat tab, status/control from `buffdeck-msg brain ...`,
  Brain dialog.
- Acceptance: e2e `brain` PASS (status off -> on, ask reaches a single-line
  turn in the brain folder with state, primary still answers, a send from
  the brain tab gets its reply in the brain tab, open-folder skips the
  reserved tab, away tick -> idle pauses -> ask wakes -> away off stops,
  brain off keeps the chat running); UI brain screenshot; 281 unit
  tests pass, 1 ignored; clippy clean; all 12 e2e suites pass.
- Keep: no new LLM backend/key/daemon/network; unused slots hold no
  process; away ticks only when idle; never type while working.

**BRAIN-02 - Brain polish (optional, only if asked)**
- Files: `src/brain.rs`, `src/views_deck.rs`, settings/dialog only.
- Work (only on request): set the interval in the dialog, rename or move
  the brain tab, summaries of away work in Fleet, delivery receipts in the
  brain chat. Not planned by default (keep it simple and light).
- Acceptance: none until requested. Size S.

#### Phase 4G - v9: sign-in reliability, chat takeover, prompt reuse, assistant auto (2026-12-17)

**V9-01 - Sign-in never dead-ends (done in v9)**
- Files: `src/login.rs`, `src/app.rs`, `src/pty_session.rs`,
  `src/views_deck.rs`, `scripts/fake-freebuff`, `scripts/e2e.sh`.
- Work: stage-aware `login_info`, wrapped-URL join, opener chain in
  `spawn_open_url`, periodic slow retries after Stuck, sign-in bar
  (OPEN LINK / COPY LINK / RETRY / CLI LOGIN), automatic plain
  `freebuff login` fallback and relaunch after credentials arrive.
- Acceptance: unit tests for stages, wrapped URLs, slow retries, opener
  chain; e2e `login` PASS for wrapped URL opening once, auto Enter retries,
  TUI-hang fallback to plain login with full URL and normal CLI relaunch.

**V9-02 - Take over an external CLI chat (done in v9)**
- Files: `src/history.rs`, `src/app.rs`, `src/views_history.rs`.
- Work: `chat_external_pid`, `stop_external_cli` (SIGTERM then SIGKILL,
  cmdline-guarded), import stops the owner and resumes with `--continue`;
  History shows `IN ANOTHER TERMINAL` + **TAKE OVER CHAT**; clear toast if
  stop fails.
- Acceptance: unit test with a `freebuff` argv stand-in detects/stops the
  owner and refuses non-CLI pids; History import e2e path stays green.

**V9-03 - Prompt reuse and productivity detail (done in v9)**
- Files: `src/views_history.rs`, `src/views_stats.rs`.
- Work: per-prompt COPY/USE, COPY ALL, History efficiency strip, Stats
  TODAY BY ACCOUNT bars.
- Acceptance: `cargo test`, clippy, build, UI screenshots render.

**V9-04 - Assistant auto account (done in v9)**
- Files: `src/config.rs`, `src/brain.rs`, `src/views_deck.rs`,
  `src/control.rs`, `src/msg_cli.rs`, `src/views_stats.rs`, docs.
- Work: `brain_auto` setting, AUTO chip, `brain on auto`, status auto,
  lowest-today-tokens pick among signed-in accounts, manual pick clears it.
- Acceptance: unit tests for pick tie/low usage and `/ctl/brain` auto;
  e2e `brain` PASS for auto on, status line, manual clear.

**V9-05 - Not built (honest backlog)**
- Automatic sync of settings/history/logins across PCs: needs a sync
  service or shared store; only per-PC `scripts/install.sh` exists.
- Provider quota query for "most free usage": CLI exposes no quota API;
  AUTO uses today's prompt tokens as proxy.
- Max/Ultra above server clamp: not possible from CLI flags; `/reasoning`
  inside a chat is model-dependent and server-clamped.

#### Phase 4H - v10: opt-in prompt queue, local spelling fix, free undo (2026-12-17)

**QUE-10 - Desktop-style prompt queue (done in v10)**
- Files: `src/queue.rs` (new), `src/spellfix.rs` + `src/spell_words.txt`
  (new), `src/app.rs`, `src/views_deck.rs`, `src/views_settings.rs`,
  `src/config.rs`, `src/actions.rs`, `src/control.rs`, `src/msg_cli.rs`,
  `src/main.rs`, `scripts/fake-freebuff`, `scripts/e2e.sh` (`queue`), docs.
- Work: opt-in `queue_enabled`; per-tab queue (max 20, 8000 chars) with
  add/edit/reorder/delete/clear/hold/resume; PROMPT QUEUE panel at top with
  draft FIX SPELLING/UNDO and row FIX/UNDO; chat chip `Q<n>`; local 10,150-word
  spelling fix with exact free undo; tick delivery only when ready/idle after
  the current turn ends (0.2 s stable idle, 2.2 s fast-turn grace, never
  drop); `prompt_queue.json` persistence; `/ctl/queue`; `buffdeck-msg queue`;
  CONFIG card; honest queue-vs-direct efficiency note.
- Acceptance: seen in the targeted `queue` e2e (13.2 s) and queue screenshot
  (1280x720); no early input into the slow turn; 3 queued prompts sent as
  3 separate non-overlapping turns in order; restart restores paused items;
  queue off holds items; login e2e keeps a paused prompt across the plain
  login fallback; full 13-suite e2e, 303 unit tests, clippy and build pass in
  final checks. Size M.
- Keep: opt-in default off, direct terminal typing untouched; no new
  service, key, network call, or LLM token use for spelling fix/undo; no
  auto-approval, no Desktop thread injection, no 12-hour runner (Phase 5).

#### Phase 5 - Queue and Away Mode, up to 12 hours (v4; LAST phase; backlog)

Note: v10 shipped the simpler per-chat desktop-style prompt queue above
(`queue_enabled`, `prompt_queue.json`, `buffdeck-msg queue`). The 12-hour
batch runner and project-scoped queue model below are not built; the
`queue` e2e suite name now covers the v10 prompt queue.

Why last: the user queues work in blocks (morning, midday, before bed) and
leaves for up to 12 hours. The queue needs the single-PC main flow (stable
tabs, turn detection, settings, Budget, History) already working, and it must
never depend on Lan Mouse, a peer, or ProjMap. Local queue first; optional
hooks (QUE-08, READY-01) come after.

**QUE-01 - Queue model and store (BuffDeck)**
- Files: new `src/queue.rs` (owner: queue stream), tests. Settings fields
  only if not already generic in `src/config.rs`.
- Work: implement Layer F.3 model: `QueueItem` (id, created_at, project_id,
  folder, target `a1..a4` or `next_free`, prompt, attachments, template
  name, state, attempts, max_attempts, timeout_min, created/started/ended
  times, `sent_at`, token/cost deltas, error, turn/chat ref), `QueueSettings`
  (`away`, `time_cap_hrs` default 12 and max 12, `per_task_timeout_min`
  default 30, `max_attempts` default 2, `stop_after_failures` default 3,
  `keep_awake` default on, `question_policy` default `needs_input`,
  `desktop_policy` fixed: never launch a 2nd visible desktop client),
  schema 1, `queue.json` under `BUFFDECK_HOME` written atomically
  (temp file + rename, 0600 folder), load with corrupt-file backup +
  empty queue + one log row; `MAX_AWAY_HOURS = 12` constant here only.
- Acceptance: round-trip and atomic write tests with temp dir; corrupt file
  never panics; interrupted `running` items load as `needs_review` or
  retryable `queued` without counting as sent twice; cap clamps to 12; unit
  tests cover states and transitions. Size M. Depends: nothing.

**QUE-02 - Queue runner (BuffDeck)**
- Files: new `src/queue_runner.rs` (pure scheduling + state transitions +
  turn-result classification), `src/app.rs` (one `queue_tick` call in tick
  only), `src/pty_session.rs`/`src/control.rs` only if a read-only helper
  is needed for typing a prompt / reading turn end, tests.
- Work: on each tick dispatch the next `queued` item when its target tab is
  idle (existing tab-phase / working detection and turn-end events; reuse
  the same PTY typing path as local injections with a queue item id); one
  running item per tab, up to 4 tabs in parallel; `next_free` picks the
  lowest free/idle tab; persist `running` + `sent_at` BEFORE typing; on
  turn end mark done and store the chat link; classify result (done,
  transient failure: tab starting/dropped prompt/timeout, real failure,
  question/approval prompt -> `needs_input`); retry transient failures up to
  `max_attempts` with a short backoff; pause/resume/stop dispatch (stop
  never kills a running turn without confirmation); each transition writes
  one action-log row; never starts a tab without a CLI session, never opens
  a desktop window. If the app restarts with an item `sent_at` + `running`,
  do not send it again: check the chat/turn first, else mark `needs_review`.
- Acceptance: fake-CLI + fake-clock tests: 3 items across 2 tabs run in
  order; a double tick never sends twice; restart mid-item does not resend;
  timeout marks failed and moves to the next item; approval prompt becomes
  `needs_input` and independent items continue; stop pauses dispatch without
  killing the CLI turn; no Lan Mouse/peer/ProjMap needed. Size L. Depends:
  QUE-01.

**QUE-03 - Away mode: 12h cap, keep-awake, while-away summary (BuffDeck)**
- Files: new `src/away.rs` (pure clock/cap/summary + sleep-inhibit child
  wrapper), `src/queue.rs`, `src/app.rs` (tick + start/stop), tests.
- Work: **Queue & Away** starts the queue and arms away mode with a chosen
  duration up to 12h (default 12; shorter allowed), stores `away_started_at`
  and `away_until`, auto-pauses dispatch at the cap (one notice + log row);
  pause/resume/stop; optional `systemd-inhibit --what=idle:sleep` child
  started only while away mode is active and `keep_awake` is on, killed on
  stop, cap, app exit, and crash recovery (fake command test); persisted
  **While you were away** summary (done/failed/skipped/needs-input/queued
  left, elapsed, tokens today, projects touched, next steps) built at cap or
  on return after being away (window opened/refocused after >= 10 min or
  after cap); the summary never claims success for unverified turns.
- Acceptance: with a fake clock, a 12h run auto-pauses at exactly the cap;
  a 1h cap does the same; sleep-inhibit is spawned only when enabled and is
  always reaped; summary counts match runner state and survive restart;
  pausing away mode leaves the queue paused; no 2nd visible desktop client
  is launched. Unit tests + tick tests. Size M. Depends: QUE-02.

**QUE-04 - Queue safety and budget guards (BuffDeck)**
- Files: `src/queue_runner.rs` (guards), `src/queue.rs`, `src/app.rs`
  (budget tick hook), `src/rules.rs` read-only integration, tests.
- Work: integrate existing budget and rules: stop dispatch when the daily
  token budget / configured cap is reached (one notice + log row, queue
  paused, running turn allowed to finish); stop after `stop_after_failures`
  consecutive failures; per-task timeout with clear error; never
  auto-approve a CLI approval/question prompt (default: item `needs_input`,
  continue independent items; user decides later); never retry a real
  failure more than `max_attempts`; clamp `time_cap_hrs` to 1..=12; keep
  queue UI responsive under a 4-tab run; copy every prompt from disk right
  before typing so edits to queued items are picked up; no secrets or
  unrelated paths in logs/summary.
- Acceptance: fake-clock/budget tests: budget hit pauses with one notice;
  3 consecutive failures pause; prompt marked `needs_input` is not retried
  automatically; attempts never exceed the cap; 12h clamp test; action log
  has exactly one row per guard event. Size M. Depends: QUE-02, QUE-03.

**QUE-05 - Queue panel and Queue & Away controls in Deck (BuffDeck)**
- Files: `src/views_deck.rs` (or new `src/views_queue.rs` + module hook),
  `src/actions.rs`, `src/app.rs` (dispatch), tests + E2E UI.
- Work: a Queue panel on Deck: add the message-box prompt (button +
  shortcut, e.g. `Alt+Q`, shown in palette), pick target (Next free / a1..a4)
  and optional timeout, edit/reorder/remove only while `queued`; each row:
  state badge, account/folder/project, attempts, elapsed/ETA, last error;
  pause/resume/stop; a clear **Queue & Away** button with hours (default 12,
  max 12) and a `keep_awake` toggle; countdown banner with time left and
  queue badge in the Deck header/tab bar; **While you were away** panel on
  return; empty state with one-line hint; readable at 125% comfort and at
  1280x720; keyboard reachable; no dead controls when no CLI tab exists
  (explain next step); no Lan Mouse/peer/ProjMap dependency.
- Acceptance: palette and panel run the same actions; E2E UI screenshot of
  queue with 3 seeded items + away banner; add/reorder/remove persist;
  Queue & Away starts runner + away mode; pause/stop reflect state within
  one tick; unit tests for row state mapping. Size L. Depends: QUE-03,
  QUE-04, WD-03.

**QUE-06 - Queue end-to-end and restart recovery (BuffDeck)**
- Files: `scripts/e2e.sh` (new `queue` suite, wired into `all` and help),
  test hooks only if needed.
- Work: with the fake CLI and a private HOME/BUFFDECK_HOME: queue 3 prompts
  across 2 tabs and let them finish with no duplicate sends; pause/resume
  keeps order; kill and relaunch the app mid-item -> no double-send,
  interrupted item is resolved once and the queue continues; fake-clock
  away cap (e.g. `BUFFDECK_FAKE_AWAY_MS` test hook) auto-pauses and shows
  the summary; approval-prompt turn marks `needs_input` and the next item
  runs; budget stop case; `BuffDeck` stays alive throughout.
- Acceptance: `scripts/e2e.sh queue` PASS; existing suites still PASS; no
  test touches the real user config or the running BuffDeck. Size M.
  Depends: QUE-02..05.

**QUE-07 - Queue history, stats, and persisted summaries (BuffDeck)**
- Files: `src/history.rs` or action-log writer, `src/stats.rs`,
  `src/queue.rs` / `src/queue_runner.rs` (records), `src/views_history.rs` /
  `src/views_stats.rs` (small read-only rows), tests.
- Work: one History action row per item state change (queued, started,
  done, failed, needs_input, skipped, cancelled) plus one row per away run;
  Stats shows completed/failed/needs-input counts and token totals per day
  and per project; while-away summaries are kept (bounded list) and open
  the related chat in History; no exports sent anywhere automatically.
- Acceptance: seeded run produces the expected rows and counters; summary
  survives restart; History/Stats still work with no queue data; unit
  tests. Size S/M. Depends: QUE-02, QUE-03.

**QUE-08 - Project-scoped queue and script/peer-ready hooks (BuffDeck)**
- Files: `src/queue.rs`, new/extended loopback routes in `src/control.rs`
  (`POST /ctl/queue/enqueue`, `GET /ctl/queue`), `src/msg_cli.rs` (optional
  `buffdeck-msg queue add <prompt> [--folder <dir>] [--to next|a1..a4]`),
  tests + docs. Coordinate `control.rs`/`msg_cli.rs` with no other active
  owner.
- Work: items carry project id/folder; enqueue via loopback for ProjMap or
  scripts with the same validation/caps as the UI (folder exists, prompt
  non-empty, cap checks) and a read-only queue summary (counts by state,
  current item, away time left); optional `origin` field for future peers
  (local execution only; peer execution stays parked in READY-01); no LAN
  port; `--folder` opens/reuses a folder tab via the UPROJ-01 path.
- Acceptance: script enqueue adds a validated item that the runner picks
  up; bad folder/empty prompt -> 400; read-only summary JSON schema 1; no
  peer/Lan Mouse dependency; unit + e2e coverage. Size M. Depends: QUE-01,
  QUE-02, QUE-04, UPROJ-02.

### 9.3 Parallel work and ownership

- **Standalone-guard stream**: STAND-01 (`scripts/e2e.sh`, `README.md`);
  runs in parallel with all other streams and touches no app code.
- **Lan Mouse stream** (Lan Mouse agent): LM-01 -> LM-02, LM-03; PAIR
  firewall helper; UX-01 Lan Mouse-side copy. These tasks make no change
  to BuffDeck code and do not require BuffDeck.
- **BuffDeck desktop-link stream** (one owner): BD-01 -> BD-02 -> BD-03,
  then EVT-01, then UX-01 BuffDeck copy; these share `desktop_link.rs`,
  `views_fleet.rs`, `app.rs`, `control.rs` - do not run them in parallel
  with each other.
- **BuffDeck pairing stream** (one owner): PAIR-01 -> PAIR-02; PAIR-03 may
  run in parallel (different files: `checks.rs`, `msg_cli.rs`). PAIR-02 must
  wait until the desktop-link stream stops editing `control.rs` and
  `desktop_link.rs`.
- **BuffDeck workspace + desktop-pane streams** share `app.rs`,
  `views_deck.rs`, `views_history.rs`, `views_settings.rs`: keep one owner
  per file at a time. Order: DB-01 -> WD-01 -> WD-02 (first touch of
  `views_deck.rs`/`app.rs`), then DESK-02 -> DESK-03 -> DESK-04, then WD-03
  (scale/focus) and DESK-05. DESK-04 also depends on WD-02. UX-00 can run
  before or beside WD-01 (docs only). None of these waits for a Lan Mouse
  task (WD-02 uses the schema-1 sample + fake CLI until LM-01..03 land).
  DESK-03 must not start on `views_settings.rs` while WD-03 owns it. DESK
  tasks never touch Lan Mouse or Lan Mouse streams.
- **Unified project / queue stream (v4):** UPROJ-01 is done (merged files:
  `control.rs`, `msg_cli.rs`, `app.rs`, `desktop.rs`, `scripts/e2e.sh`).
  Next on the main flow: UPROJ-02 -> UPROJ-03 -> UPROJ-04 (UPROJ-04 needs
  ProjMap owner agreement). **Phase 5 queue stream (one owner):**
  QUE-01 -> QUE-02 -> QUE-03/04 -> QUE-05 -> QUE-06 -> QUE-07 -> QUE-08;
  `src/queue.rs`, `src/queue_runner.rs`, `src/away.rs` are single-owner;
  coordinate `app.rs`/`views_deck.rs`/`actions.rs` one owner at a time.
  No queue task edits `views_settings.rs` while WD-03 owns it. READY-01/02
  are parked optional work after Phase 5. Lan Mouse and peer streams never
  block the UPROJ or queue stream.
- Cross-repo: each app's owner edits its own repo. Requests go through a2a
  messages or notes; do not edit another app's code from a task.

## 10. Definition of done: "all 3 working"

1. **Standalone works:** with Lan Mouse not installed, every BuffDeck screen
   and core flow works: accounts, CLI tabs, desktop threads,
   open/continue, comfort, messages, attachments, pairing, and remote
   control. No dead buttons, no error toasts, no background polling.
   Lan Mouse-only controls are hidden; Fleet shows the quiet optional line.
2. **One pairing (when Lan Mouse is installed on both PCs):** a single
   6-digit code pairs Linux and Windows for BuffDeck messages/control and
   Lan Mouse input/files/window handoff; one firewall helper opens 8790/8791
   always and 4242/4243 when Lan Mouse is present; `--doctor` reports the
   state. Without Lan Mouse on either PC, pairing still works.
3. **One glance:** Fleet DESKTOP LINK shows Lan Mouse installed/running/
   connected/peer/edge/last transfer when installed, and the quiet optional
   line when not; the Deck DESKTOP strip shows desktop threads; Fleet still
   shows both PCs, accounts, messages, and remote actions.
4. **One action path:** from BuffDeck the user can always open a desktop
   thread in Freebuff Desktop or continue it in a CLI tab; and, when Lan
   Mouse is installed, repair the link, hand off a window to the other PC,
   and push an attachment/export/file - all with one click, logged as action
   rows, and without blocking the window.
5. **One window:** CLI tabs and desktop threads live in BuffDeck; Freebuff
   Desktop can sit tiled beside BuffDeck or stashed (v3), so the user opens
   it directly only when they choose.
6. **Comfort:** the Comfort preset is readable by default; Focus mode hides
   the rest; 125% does not clip main controls; no pulsing.
7. **Cross-PC control:** start/restart/stop/cancel on a trusted peer works
   with approval, re-checks trust/login, and logs the action; replies and
   files arrive in threads.
8. **Two file paths clear:** agent attachments (<= 5 x 25 MB) travel with
   messages via signed `/msg-file` into BuffDeck's inbox; arbitrary files
   and folders travel via Lan Mouse over TLS into `Downloads/Lan Mouse`
   when Lan Mouse is installed.
9. **Supercharged with the kit:** with Lan Mouse installed on both PCs, the
   DESKTOP LINK card, repair, send window, push files, events, and one-code
   provisioning work; removing Lan Mouse returns BuffDeck to standalone mode
   with no errors.
10. **Desktop pane (v3):** one key tiles Freebuff Desktop beside BuffDeck
    or stashes it; the Deck header chip shows Beside / Stashed / Closed /
    Unavailable; the quick switcher has the same actions; no extra web
    engine or capture; BuffDeck idle PSS growth 20 MB or less; warm
    stash/show under 100 ms.
11. **Desktop accounts (v3):** 1 signed in by default, opt-in 2; many
    accounts can be Ready; warm swap under 1 s with no relaunch; cold swap
    ends signed in or at a clear sign-in prompt; the UI never shows more
    than 2 "Signed in"; the guard clears extra sessions at start, on
    switch, and on exit; credentials only in the OS keyring or not stored.
12. **A decision:** after real use, a recorded choice: keep the bridge,
    unify the launcher, or merge.
13. **Main flow on one PC (v4):** with no second PC, no Lan Mouse, no
    ProjMap, and no peers, the full daily workflow works: CLI tabs, desktop
    pane, project folder, queue, and away mode. Optional features fail quiet
    or hide; nothing in the main flow waits on them.
14. **Default desk layout (v4):** one key (`SUPER + ALT + D`) gives BuffDeck
    left 62% / Freebuff Desktop right 38% tiled on the same Hyprland
    workspace (or their 62/38 region when other tiles share it), and one key
    stashes it back; BuffDeck keeps focus; 1 visible desktop client (optional
    2nd signed-in stays hidden); no extra web engine or capture; works with
    Lan Mouse absent. Built now as key + CLI backend; the same action in
    Deck (chip/palette) is DESK-04 and completes this item. v5 adds the
    optional DESK button layout (64/36 with terminal; R18, D20).
15. **Unified project and ProjMap contract (v4):** `buffdeck-msg open-folder
    <folder>` starts the folder in the next free account tab and switches
    Deck to it (under 1 s); `--fleet-json` account rows keep
    name/status/cwd/live; desktop folder precedence is `BUFFDECK_DESKTOP_HOME`
    -> `~/Work/desktop/state.json` -> `~/.config/freebuff-desktop`; Deck
    shows the current project; BuffDeck never edits an existing project's
    `.freebuff/project-id` or `.projmap.json` (new-project creates only its
    own); ProjMap's **Open folder** works against BuffDeck without errors.
16. **Queue and away mode, up to 12 hours (v4):** queue panel with clear
    item states/ETA/budget; **Queue & Away** with a cap of 12h (shorter
    selectable); unattended run on real and fake CLI with no duplicate
    sends; retries, per-task timeout, 3-failure stop, budget pause, no
    auto-approve; optional keep-awake; countdown; pause/resume/stop;
    restart recovery; persisted **While you were away** summary; queue
    items scoped to projects; works on one PC only.
17. **Ready for more (v4):** queue/project contracts are versioned
    (schema 1); loopback enqueue for scripts/ProjMap and optional peer-ready
    fields exist without peer execution; multi-PC queue, Lan Mouse handoff,
    and desktop accounts (max 2 signed in) stay optional additions that
    never change or block the single-PC flow.
18. **Chat import (v5):** an existing CLI chat (also from outside BuffDeck)
    opens in a Deck tab in one click via History **IMPORT & RESUME** or
    `Ctrl+Shift+I`, resumes with `--continue` in its own account and folder,
    and shows the old context; a working account tab is never stopped.
19. **Desk button (v5):** the Deck tab bar **DESK** button tiles BuffDeck
    64% left and a 36% right column with 1-2 desktop windows and the
    `buffdeck-desk` terminal stacked desktop 1 / terminal / desktop 2;
    other tiles stay untouched; the 1-desktop path is verified live, the
    2-desktop path is unit-tested.
20. **New project (v5):** `buffdeck-msg new-project <name>` creates a
    ProjMap-compatible project in `~/Projects/<name>` (or `PROJMAP_ROOT`),
    registers it in `.projmap.json`, and opens it in the next free tab.
21. **Tiling optional (v5):** all main-flow data (CLI chats, desktop
    threads, history, stats) is available with no tiling; the desk button
    only adds layout comfort.
22. **Preflight checks (v6):** starting a project first checks idea
    overlap with existing projects/folders (shared words + path) and
    machine fit from the idea's tools (this PC / Windows PC / split), plus
    name/folder notes; checks are local, explain their reasons, and never
    block - warnings turn CREATE into **CREATE ANYWAY**.
23. **Simple project (v6):** the default new project is one empty folder
    plus one `.projmap.json` entry; full ProjMap structure is opt-in
    (`--full` or the dialog toggle).
24. **ProjMap popup and SEND PC (v6):** **NEW**, **PROJMAP**, **SEND PC**
    chips in Deck (plus palette and `buffdeck-msg projmap` / `send-to-pc`);
    SEND PC puts the active project folder on the Lan Mouse shared
    clipboard (`text/uri-list`) for the Windows PC to paste; quiet message
    when Lan Mouse or a peer is missing.
25. **Seamless login (v6):** a logged-out tab signs in with no key press
    (auto Enter with retries, login link opened once, one signed-in toast,
    one stuck toast after retries); e2e `login` passes.
26. **Buffy assistant plan (v6):** Buffy is the existing Freebuff CLI
    agent (no new backend); calm UI now, optional **Ask Buffy** helper
    planned (ASST-01/02).
27. **Windows PC target (v6):** the Windows PC is a real BuffDeck target
    (D28, supersedes D7): build spike, package/install, Fleet, login and
    terminal, receive/install helper, human test checklist (WIN-02..07).
28. **Convenience > security (v6):** one-click defaults and no
    confirmation walls; hard stops only for secrets and vendor data.
29. **Multiple chats per account (v7):** each account has up to 3 live
    chats (primary `Main` + 2 extra chat tabs; 12 per PC); one click on a
    chat chip or `Alt+Left`/`Alt+Right` switches instantly (each chat is
    a live PTY, no relaunch); `Alt+N` / `+ NEW CHAT` opens a chat in the
    active chat's folder; `×` ends a chat and frees its process. Fleet,
    `ask`, mailbox, rules, remote control and messages stay on the primary
    chat; import while primary works opens an extra chat; `open-folder`
    fills free primaries first, then free extras (active account first).
30. **Speed and lightness (v7):** unused chat slots hold no process and
    no timer; switching chats is a state change plus focus; the hard cap
    is 12 live chats per PC; the UI adds only one 24 px CHAT strip; ask
    still answers while extra chats are live (e2e `chats`).
31. **Brain mode (v8):** one signed-in CLI account can be chosen as the
    workspace brain (`Ctrl+Shift+B` / BRAIN chip / `buffdeck-msg brain
    on`); it runs in a reserved extra chat tab in `<buffdeck-home>/brain`,
    receives single-line user instructions and optional away ticks only
    when idle, and coordinates other chats/projects with `buffdeck-msg`.
    Turning brain off keeps the chat as a normal chat; away is off at
    start.
32. **Brain speed and lightness (v8):** no new backend, key, daemon or
    network path; the brain tab holds no process until asked or away; away
    ticks pause on `brain idle`, wake on an ask, and stop on away off or
    tab close; e2e `brain` and UI render pass.

## 11. Risks and limits

| Risk | Effect | Mitigation |
|---|---|---|
| Freebuff Desktop has no deep link or local API | "Open in Desktop" can only launch/focus the app, not a specific thread | DB-01 proves what exists; fallback is launch + copy title/ID; "Continue in CLI" still works |
| Vendor changes desktop schema or AppImage mount | Desktop scan breaks or opens wrong URL | Read-only scan with schema fallback (already), DB-01 evidence, optional fields in our own contracts |
| Two agents edit the same BuffDeck file | Merge conflicts, broken builds | One owner per file and per stream (9.3); a2a handoff notes before starting |
| Parallel cargo/e2e runs while another agent builds | Flaky tests, locked target dir (seen with the 2 s version check earlier) | Do not run gates simultaneously with another BuffDeck agent; tell the other agent before a full gate run |
| Scale changes break layouts | Clipped buttons at 125%, screenshots differ | WD-03 keeps 100% byte-identical layout expectations and adds 125%/focus E2E screenshots |
| Wayland blocks global hotkeys | "Summon BuffDeck" key cannot be grabbed by the app | Document a compositor keybind (e.g. Omarchy/Hyprland) instead of a global grab; provide a `buffdeck --summon`/focus path if needed |
| Firewall/trust changes lock the user out | No LAN link or a wrong peer trusted | Dry-run first, idempotent commands, explicit confirmation, never auto-elevate |
| Two trust stores drift | One app trusts a peer, the other does not | One pairing flow provisions both when Lan Mouse is installed; DESKTOP LINK card shows Lan Mouse state; secrets stay separate |
| Lan Mouse becomes a hidden dependency | BuffDeck breaks or nags when the kit is absent | Standalone-first rule (R9/D9); absent-CLI tests in every Lan Mouse-touching task; STAND-01 guard; Lan Mouse-only controls hidden |
| Lan Mouse installed on one PC only | Pairing or provisioning half-fails | Optional pairing fields; provisioning skipped quietly; card shows the optional note; BuffDeck flows unaffected |
| Lan Mouse CLI changes its JSON or argv | BuffDeck card or actions fail | Schema version check; optional fields; parse errors show "Lan Mouse needs an update" and never panic; standalone mode unaffected |
| Windows side not verified by human yet | File/handoff features look broken | Keep pending human tests in `lan-mouse` note; no feature claims until tested; Lan Mouse-only endpoint parked |
| Freebuff Desktop conversations are cloud-side | BuffDeck cannot search or export desktop chat text | Do not promise it; label desktop rows as metadata; "Open in Desktop" for reading |
| Electron window cannot be embedded in GPUI on Wayland | "Inside the app" pane is not possible as a browser view | Real window controlled through Hyprland: tile beside, stash, toggle (DESK-02); webview and XWayland reparenting rejected for memory and fragility |
| Desktop sign-in is browser-based (`freebuff://auth/complete`) | Saved credentials may not give instant cold login | DESK-01 proves the sign-in/session flow; warm accounts swap instantly; cold accounts show a clear sign-in step; no auth bypass, no token copying |
| More than 2 accounts signed in by accident (crash, manual launch, old profile) | Session leak; breaks the user's hard limit | Hard cap 2 in one module; guard at start, switch, exit, and a 60 s+ timer; standby sign-out on exit and 30 min idle; guard clears extras (non-pinned first), logs one action row, shows one quiet notice; pinned accounts are never auto-evicted and any pinned/active sign-out asks first |
| Secondary-profile browser sign-in callback goes to the default profile (`Exec=... %U` without `--user-data-dir`) | New account sign-in fails or signs into the wrong profile | DESK-01 tests the routing; use the app's in-window sign-in if present or a documented manual step; never copy tokens or edit the MIME handler without the user |
| Pinned/main account signed out without warning | User loses the main desktop session | Default profile pinned; automatic sign-out only on non-pinned accounts; confirm and name any pinned/active sign-out |
| Session clear races Electron child processes | Profile data corrupt or session persists | Wait until every process with that `--user-data-dir` exits (5 s, then SIGKILL), then clear, then verify |
| Two desktop instances each cost about 2 GB | Memory bloat | Default 1 instance; 2 only opt-in; cold accounts run 0 processes; stash does not spawn; DESK-05 budgets and benchmark |
| Hyprland command changes or another compositor | Pane actions fail | Fake `hyprctl` tests; runtime-only dispatch; quiet fallback (launch when not already running); DESK-01 pins exact commands for 0.57.2; only `ok` dispatch output counts as success |
| Older/newer Hyprland lacks the 0.57 Lua dispatch expressions (`hl.dsp.*`) | Pane show/stash rejected (warning printed, exit 0) | `desktop_pane` checks for `ok` output and reports state + message honestly; non-Hyprland = quiet launch fallback (only when no desktop process is running); add a classic-syntax fallback task if a second Hyprland version must be supported |
| Other tiled windows on BuffDeck's workspace (for example `foot`) | 62/38 is not screen-wide | Never move/close/hide other windows; 62/38 applies to the BuffDeck+desktop split and the message states the other-tile count; exact screen-wide with only the two windows; a dedicated workspace option is a later task |
| Hyprland config edit by the v4 setup gets overwritten or conflicts | Keybinding lost or duplicate bind | Dedicated `~/.config/hypr/buffdeck.lua` + one `require` line; backup `hyprland.lua.bak-buffdeck-20261217`; rebind/unbind is one line; `hyprctl configerrors` checked after reload |
| Queue sends a prompt twice after a crash or double tick | Duplicate work and cost | Persist `running` + `sent_at` before typing; one running item per tab; restart checks chat/turn first and never resends; double-tick and restart tests in QUE-02/QUE-06 |
| Unattended queue loops on failures or drains the budget | Cost surprise and wasted 12h | `max_attempts` per item, stop after 3 consecutive failures, per-task timeout, existing daily budget pause, 12h cap, stop always visible, action-log rows, while-away summary shows spend |
| CLI asks for approval/input during away mode | Queue stalls or risky auto-approval | Never auto-approve; detect question/approval prompt -> `needs_input`, pause that item, continue independent ones; timeout backs it up; summary lists it |
| Machine sleeps during an away run | Queue stalls silently | Opt-in `keep_awake` (default on for Queue & Away) holds `systemd-inhibit --what=idle:sleep` only while away mode runs and reaps it on stop/exit; summary shows idle gaps; no silent assumption |
| Session/token expiry during a long run | Repeated failed items | Real failures stop after the attempt cap; summary says sign in again; never loops re-authentication or bypasses sign-in |
| Optional extras (peer queue, ProjMap hooks, Lan Mouse) creep into the main flow | Single-PC workflow breaks or waits on another PC/tool | Main-flow-first rule in 9.1; optional hooks only in Phase 4B/READY cards after Phase 5; every task's first acceptance check runs with no peer, no ProjMap, `BUFFDECK_LAN_MOUSE_BIN=/nonexistent` |
| Stored credentials leak | Account takeover | OS keyring only (`secret-tool` exists on this PC), opt-in; never plaintext/config/logs/backups/exports/sync; no token copying; removing an account clears its profile |
| Brain account quota or mistakes | Away ticks spend that account's CLI usage and a brain can send work to other chats | Use a light account or `brain idle`/away off; ticks only when idle; no loop on new work (AGENTS.md rules); prompts and ticks are short single-line text |
| Brain chat closes or brain tab runs another chat | Work could type into the wrong folder | Reserved tab skipped by free lists; folder check before every prompt/away start; closing the brain tab turns away off; no restart loop (`brain_auto_started`) |

## 12. How findings are shared

- **Spec files:** this file in the BuffDeck project root; a copy at
  `/home/bindles/Work/lan-mouse/dist/BUFFDECK-WORKSPACE-SPEC.md`; the Lan
  Mouse draft stays at `INTEGRATION-LAN-MOUSE.md` / `dist/INTEGRATION.md`.
- **a2a shared notes:** `buffdeck-workspace` (BuffDeck summary + this
  spec), `lan-mouse-buffdeck` (Lan Mouse summary), `lan-mouse` (Lan Mouse
  status + human test list).
- **a2a messages:** BuffDeck agent (`--as buffdeck`) sent the summary to
  `linux-buffy`, `windows-buffy`, and `gpt-6.3` with the file paths
  (2026-12-17), the v2 standalone-first update, the v3 desktop-pane and
  desktop-accounts update, and the v4 unified-project, default-layout, and
  queue/away update.
- **Per-task updates:** 5 lines in the owner's a2a note after each task
  (what changed, files, checks, open question, next task) plus a short a2a
  message to the other owner when a contract changes.
- **User decisions:** recorded in section 8/13 with date. Do not edit another
  agent's notes or messages by hand; use `a2a note set` / `a2a send`.

## 13. Defaults chosen in v4, v5, v6, v7, v8, v9 and v10 (changeable)

The user asked for a finished workflow, so v4, v5, v6, v7, v8, v9 and v10 proceed with these
defaults instead of waiting for answers. Each is a normal settings/spec
change later.

| # | Question | v4 default |
|---|---|---|
| 1 | Bridge or full merge now? | Bridge first; decide after real use (D1). |
| 2 | Comfort defaults | Comfort preset 125%; Focus mode `Ctrl+.`; Compact optional. |
| 3 | Continue in CLI from a desktop thread | Open the folder/tab and prefill the prompt from thread title + last prompt for the user to edit; nothing auto-sends. |
| 4 | Auto-provision Lan Mouse on pairing | Yes when Lan Mouse is installed on both PCs and both fingerprints were reported; show the plan first; skip quietly when absent. |
| 5 | Files BuffDeck may push | Attachments, History exports, backups, and one path the user types (explicit click only). |
| 6 | Windows panel | Lan Mouse endpoint only for now (WIN-01 parked). |
| 7 | One launcher | Keep two entries until the merge decision. |
| 8 | Desktop chat text | Cloud-only: "Open in Desktop" + "Continue in CLI" is enough. |
| 9 | Desktop app zoom | The user changes it in the desktop app; this spec records only a recommendation; no task edits the app. |
| 10 | Lan Mouse absent | Quiet one-line "Lan Mouse not installed (optional)"; no buttons, no errors. |
| 11 | Cold desktop accounts | Warm accounts swap instantly; cold accounts need one quick sign-in step; no saved-password automation unless DESK-01 proves the normal login supports it; keyring opt-in only. |
| 12 | Default signed-in desktop accounts | 1 signed in by default, 2 by opt-in (hard cap 2). |
| 13 | Standby auto sign-out | On BuffDeck exit and after 30 min idle (default on). |
| 14 | Default desk layout (v4) | BuffDeck left 62% / Freebuff Desktop right 38%, tiled; `SUPER + ALT + D` toggles beside/stash; `--desktop-pane` is the backend. |
| 15 | Queue cap and timing (v4) | Hard cap 12 hours per away run, default 12 (shorter allowed); per-task timeout 30 min; retry 2; pause after 3 consecutive failures. |
| 16 | Queue policy for CLI questions (v4) | Never auto-approve; mark `needs_input`, continue independent items, list it in the while-away summary. |
| 17 | Keep PC awake while away (v4) | Default on for **Queue & Away** (opt-out toggle) using `systemd-inhibit --what=idle:sleep` only while away mode is active; off means normal sleep. |
| 18 | Import an existing CLI chat (v5; v7) | Resume in place with `--continue <chat_id>` in its own account and original folder; one click from History (**IMPORT & RESUME**) or `Ctrl+Shift+I` for the latest external chat. An idle or ended primary tab is replaced in one step; if the primary is working (v7) the chat opens in a free extra chat tab, so work is never stopped; refused only when all 3 chat tabs are full. No cross-account copying. |
| 19 | Desk button layout (v5) | BuffDeck 64% left; right column 36%: desktop top / terminal middle / desktop 2 bottom (1 desktop: desktop top, terminal bottom 50/50). Terminal is `foot --app-id=buffdeck-desk`; other tiles untouched. |
| 20 | New project location and files (v5) | `~/Projects/<name>` or `PROJMAP_ROOT/<name>`; ProjMap stubs (README.md, AGENTS.md, TODO.md), git init + initial commit, `.freebuff/project-id` + `.gitignore`, entry in `.projmap.json` with `.bak`, opens in the next free Deck tab. |
| 21 | Is desktop tiling required? (v5) | No (D20). Info comes in read-only (desktop scan + `--continue` import); tiling stays an optional convenience. |
| 22 | Lost clarifiers (v5) | Any clarifier that got lost gets a recorded default here instead of a blocking question; the user can change any of them later. |
| 23 | Do preflight checks block creation? (v6) | No. Clean project -> one click creates. Warnings -> reasons shown and the button becomes **CREATE ANYWAY**; the second click creates. Local heuristics only, no LLM call. |
| 24 | Simple or full new project? (v6) | Simple: one empty folder + `.projmap.json` entry (default). Full ProjMap files/git/project-id only via `--full` or the dialog toggle. |
| 25 | Send-to-PC method (v6) | Active tab folder on the Lan Mouse shared clipboard as `text/uri-list` (`wl-copy`); Windows pastes in Explorer; toast names the peer; quiet message when Lan Mouse or peer is missing. |
| 26 | Login automation timing (v6) | Enter at spawn and every 1.3 s (max 5); login URL opened once per distinct link; one lime signed-in toast; one amber stuck toast; profile refresh 0.7 s while login is active. |
| 27 | Buffy assistant entry (v6) | No new backend or key; calm UI now (CALM-01); optional **Ask Buffy** helper (ASST-01/02) prefills a free tab with a prompt + context; never auto-sends. |
| 28 | Windows PC first step (v6) | Build spike WIN-02 first (toolchain + gpui), then package/install, Fleet, login/terminal, receive/install helper, human test checklist. Linux main flow stays independent. |
| 29 | Chats per account (v7) | Primary chat + 2 extra chat tabs (max 3 live chats per account, 12 per PC). New chat opens in the active chat's folder; `Alt+N`, `Alt+Left`, `Alt+Right`; close frees the process; active account gets `open-folder` extras first. |
| 30 | Brain account and heartbeat (v8) | First extra chat tab of the chosen account is reserved while brain is on; default interval 45 s (clamp 5-3600 s); away ticks only when the brain chat is idle; `brain idle` pauses, ask wakes; away is off at every start. |
| 31 | Sign-in fallback and brain auto (v9) | Enter retries 1.3 s x5, one Stuck, then slow retries 5.2 s; full wrapped link is opened via an opener chain; sign-in bar offers OPEN LINK, COPY LINK, RETRY, CLI LOGIN once a login stage shows; stuck TUI auto-switches to plain `freebuff login` and relaunches the CLI after sign-in; `brain_auto` is off by default and picks the signed-in account with the lowest tokens today on enable; manual pick clears it. |
| 32 | Prompt queue (v10) | Opt-in, default off (`queue_enabled: false`): normal terminal typing is the default. Per chat tab, max 20 prompts of 8,000 chars, one at a time only after the current turn ends (0.2 s stable idle, 2.2 s grace if no work seen); paused/disabled/no-session/login holds prompts; spell fix and undo are local and free; queue CTA at top of INSPECT when enabled. Queue is not proven cheaper in tokens than CLI steering, so it stays opt-in. |

Anything here that does not fit the user's day is a normal settings/spec
change; nothing blocks on an answer.

## 14. v10, v9, v8, v7 and v6 shipped slices (2026-12-17) and task roadmap

### 14.0 Shipped in v10 (this turn)

1. **Prompt queue (QUE-10, done):** `src/queue.rs` (new; 6 tests) holds
   per-tab queues (12 tabs, max 20 prompts, 8,000 chars), edit/reorder/delete/
   clear/pause, fix/undo, turn-ready gate (working seen -> 0.2 s stable idle;
   2.2 s fast-turn grace), and atomic `prompt_queue.json` load/save.
   `src/spellfix.rs` + `src/spell_words.txt` (new) add local 10,150-word
   spelling fix with exact free undo; no API/model/network use.
2. **UI and settings:** `queue_enabled` default false; `PANEL_IDS` 5 with
   PROMPT QUEUE first, layout v3, queue panel OFF/enable state, count and
   tab name, HOLD/RESUME/OFF, editing banner, rows with NEXT/FIXED/UNDO,
   UP/DOWN/FIX/EDIT/DELETE, draft ADD/SAVE with FIX SPELLING/UNDO, FIX ALL,
   two-click CLEAR, scrollable list (max 188 px); chat chip `Q<n>`; CONFIG
   PROMPT QUEUE card; `toggle-queue` action.
3. **Delivery and control:** tick delivery only when enabled, not paused,
   live/ready tab, past login, and previous turn ready; head prompt typed
   raw and popped; no prompt drops; agent messages keep priority; clean
   shutdown saves queues, startup restores paused state/items with cleared
   runtime markers; explicit ×/END/STOP clears a tab queue, while automatic
   session replacement keeps it. `/ctl/queue` with
   validator, queue status snapshot, `buffdeck-msg queue` CLI (list/status/
   on/off/add/edit/fix/undo/up/down/move/delete/clear/pause/resume, 1-based
   `--tab`); Brain can stage prompts through the helper.
4. **Audit fixes:** queue-preserving session reset (login retry/plain-login
   fallback, RESTART, import, CLI update; explicit ×/END/STOP/remote STOP
   still clear), EDIT-row send guard, save-before-type, untrimmed exact undo,
   manual draft edits clear undo, real words (`id`, `ill`, `cant`, `wont`)
   left alone, flag-like prompt text preserved, helper option parsing, editor
   refresh after helper fix/undo/edit, login-fallback queue retention e2e.
   Polish pass 2: 1 s helper status refresh, brain-tab queue priority and
   queue-keeping brain restart, UI-scaled 28 px queue buttons, accented-word
   safe spell fixer, helper 8,000-char and bad-id/position checks, future-file
   guard, tick/action editor sync even with the panel hidden, draft-safe
   fix/undo sync, CLEAR re-arm cleanup.
5. **Efficiency check (honest):** direct typing lets the CLI steer mid-run
   text into the running turn at the next step boundary when its queue is
   empty; the BuffDeck queue sends separate later turns. Queue is not shown
   to save tokens and is not measured against provider quotas; it stays
   opt-in. The `queue` e2e checks behavior/timing, not token cost.
6. **Checks:** 303 unit tests pass, 1 ignored; clippy clean; build clean;
   targeted `queue` e2e PASS in 13.2 s with screenshot; `login` e2e PASS in
   21.5 s with queue retention; all 13 e2e suites PASS in 129.9 s in the
   final run.
7. **Docs:** README queue section, comparison table, controls, helper,
   settings, paths, debug hooks, tests, limits; this C6, Phase 4H, default
   32, this slice; spec copied to `dist/BUFFDECK-WORKSPACE-SPEC.md`.

### 14.1 Shipped in v9 (previous turn)

1. **V9-01 sign-in:** `login_info` recognizes Enter prompt, wrapped URL,
   waiting, plain login, timeout/error; `login_url` joins wrapped rows;
   `open_url_candidates` chains `xdg-open` -> `gio open` -> `$BROWSER` ->
   sensible/x-www/common browsers on a worker thread; `LoginAuto::tick`
   takes `needs_enter` separately, emits one Stuck after 5 fast tries and
   keeps slow retries every 5.2 s; `LiveState.plain_login` + `PtySession::
   spawn_plain_login` (`freebuff login`) auto-start after Stuck and relaunch
   the normal CLI when credentials arrive; `render_login_bar` shows the full
   URL with OPEN LINK, COPY LINK, RETRY and CLI LOGIN; sign-in detection also
   falls back to a URL on a logged-out account.
2. **V9-02 takeover:** `history::chat_external_pid` + `stop_external_cli`
   (cmdline-guarded SIGTERM then SIGKILL); `import_chat` stops the external
   owner and proceeds with `--continue`; History shows IN ANOTHER TERMINAL
   pill and TAKE OVER CHAT label with pid note; unit test covers log owner,
   stop, refusal for non-CLI pid and own pid.
3. **V9-03 prompt reuse + detail:** History prompts gain COPY, USE (loads
   into Deck message box targeting that account) and COPY ALL; efficiency
   strip adds tokens/step, tools/step, time/step; Stats adds TODAY BY
   ACCOUNT hbar card from `today_tokens_by_slot`.
4. **V9-04 assistant auto:** `brain_auto` default false (sanitized,
   tested); `pick_auto_account` picks lowest tokens today, tie lowest slot;
   `brain_enable_auto` + AUTO chip in Brain dialog; manual account pick /
   `brain on aN` clears auto; `brain on auto` in `buffdeck-msg` and
   `/ctl/brain`; status JSON/CLI show auto; e2e brain checks auto on/status/
   clear.
5. **Checks:** 285 unit tests pass, 1 ignored; clippy clean; build clean;
   `login` e2e PASS (wrapped URL opened in full once, auto Enter retries,
   TUI-hang auto fallback to plain login + wrapped URL + relaunch); `brain`
   e2e PASS (auto + existing brain checks); `ui` PASS (Brain dialog AUTO chip
   screenshot); all 12 e2e suites pass.
6. **Docs:** README sign-in/history/brain/settings/tests/limits updated;
   this C5, Phase 4G, defaults and shipped slice.


### 14.1a Shipped in v8 (earlier this turn; still current)

1. **Brain mode (BRAIN-01, done):** one signed-in CLI account is the
   workspace brain. `src/brain.rs` (new) holds the reserved tab mapping
   (`brain_tab_for`: first extra chat of the account), office folder
   `<buffdeck-home>/brain` with `AGENTS.md` playbook, single-line
   `[BuffDeck brain · user]` / `[BuffDeck brain · away tick #N]` prompts
   with live workspace state, status JSON, enable/off, away heartbeat,
   idle/wake, ask/start and dialog helpers (7 tests).
2. **Settings and control:** `brain_enabled` (false), `brain_account` (0),
   `brain_interval_secs` (45, clamp 5-3600) with load sanitizing and a
   config test; `POST /ctl/brain` with validation and a 32-command queue,
   `brain_status` snapshot and 2 tests (validation + brain-tab reply
   routing); `buffdeck-msg brain status|on [aN]|off|start|ask <text>|away
   on|off|idle|wake` with help; every CLI tab gets `BUFFDECK_TAB` so
   `ask`/`send` from an extra chat returns replies to that tab
   (`Origin::LocalTab`, `Injection.tab`).
3. **App wiring:** brain fields and tick calls; reserved tab skipped by
   `free_account_tab`, the open-folder free list and busy-primary History
   import; brain tab title `Brain · <account>`; closing the brain tab turns
   away off; single-line prompts delivered with `delivery_action` only
   when alive, idle, in the brain folder and no prompt is pending; only
   signed-in accounts can be selected; away on restarts a dead brain tab
   once and an ended auto-started brain turns away off; quiet brain starts
   keep `last_cwd` and skip the generic toast; dialog send focuses the
   terminal; status published at most 4 times a second.
4. **UI:** BRAIN chip in the CHATS strip with dot and AWAY/IDLE badge;
   Brain dialog (account chips, status, reserved tab, folder, interval,
   instruction box + SEND, OPEN BRAIN / USE AS BRAIN, AWAY toggle, TURN
   OFF, CLOSE); actions `open-brain` (`Ctrl+Shift+B`) and `brain-away`
   (registry 33); dialog blocks global shortcuts; debug hook
   `BUFFDECK_DEV_BRAIN=1` (+ `BUFFDECK_DEV_BRAIN_TEXT`).
5. **Checks:** 281 unit tests pass, 1 ignored; clippy clean; build clean;
   new e2e `brain` suite PASS (status off, on a1 reserves a1 chat 2, ask
   starts in the brain folder with AGENTS.md and a single-line turn,
   primary ask still answers, a send from the brain tab gets its reply on
   the brain chat pid, open-folder fills a4 chat 2/3 then a1 chat 3
   skipping the brain tab, away tick #1, idle pauses ticks, ask wakes and
   ticks resume, away off stops ticks, off keeps the chat running); `ui`
   suite adds the Brain dialog screenshot (1280x720, about 131 KB); all 12
   e2e suites pass.
6. **Spec v8:** R29, D32, C4, Phase 4F, default 30, DoD 31-32, roadmap row
   BRAIN-01, this shipped slice.

### 14.1b Shipped in v7 (earlier this turn; still current)

1. **CHAT-04 (done): multiple chats per account.** Pool of `MAX_CHAT_TABS`
   = 12 live chat tabs: 4 primaries + 2 extra chats per account
   (`EXTRA_CHAT_TABS = 2`, `tab_account`, `account_tabs`,
   `is_primary_tab`); `sessions`, `live`, `live_inflight`, `term_focus`,
   `login_auto`, scan `live_state`, restore/ui-state and terminal UI arrays
   sized for 12; restore saves every chat tab.
2. **Deck UI:** account cards select the account (no close button on the
   card; `+N` badge for extra chats); new slim **CHATS** strip under the tab
   bar with chips (dot, title, `×` close) and `+ NEW CHAT`; the sidebar
   `NOW` / `AGENT TREE` / `PULSE` panels follow the active chat; terminal
   screen ids are per tab; launcher works for extra chats too.
3. **Speed shortcuts:** `new-chat` (`Alt+N`), `next-chat` (`Alt+Right`),
   `prev-chat` (`Alt+Left`); `Alt+1..4` select the account and keep its last
   active chat. Each chat keeps its own live PTY; switching is instant;
   closing ends the process; unused slots have no process or timer.
4. **Primary meaning stays:** Fleet snapshot, `ask`, mailbox, injections,
   rules, remote control and message routes stay on the primary chat
   (tab == account). A queued message for an account whose primary is not
   running goes to a live extra chat; a finished turn completes auto-replies
   from any tab of the account. History import while the primary works opens
   a free extra chat tab (refused only when 3 chats are full); `open-folder`
   fills free primaries first, then free extras (active account first).
5. **Checks:** unit tests for tab mapping, restore extra-chat slots and
   action keys (271 passed, 1 ignored; clippy clean); new e2e `chats` suite
   (3 live chats + ask; 4 busy primaries -> 8 extras in the right account
   profiles, 13th folder fails cleanly, ask still answers); `ui` suite adds
   a multi-chat deck screenshot (1280x720, about 102 KB); all 11 e2e suites
   pass (87.8 s).
6. **Spec v7:** R28, D31, C3, Phase 4E, default 29, DoD 29-30, roadmap
   row CHAT-04, this shipped slice.

### 14.1c Shipped in v6 (earlier this turn; still current)

1. **PROJ-04 + PROJ-03 (done): preflight checks and New Project dialog.**
   `src/project.rs` adds `SimilarProject`, `MachineCheck`, `Preflight`,
   `preflight`, `preflight_json`, `create_project_simple` (+8 tests);
   `/ctl/new-project` takes `{name, idea, full}` (default simple: empty
   folder + `.projmap.json` entry); `new-project` takes `--idea`, `--full`,
   `--check`; Deck **NEW** chip opens `render_newproj_dialog`: name, optional
   idea, simple/full toggle, CHECK, CREATE / **CREATE ANYWAY**, OPEN PROJMAP,
   CLOSE, with a checks card (overlap list with shared words + path,
   machine-fit label + reasons, notes). Clean projects create on the first
   click; warnings show reasons and need a second click; checks never block.
2. **PROJ-05 (done): ProjMap popup and chips.** `project::open_projmap`
   (release binary in `~/Projects/projmap`, `PROJMAP_BIN` override, focus
   running window via hyprctl), `POST /ctl/open-projmap`, `buffdeck-msg
   projmap`, Deck **PROJMAP** chip, palette `open-projmap`.
3. **PROJ-06 (done): one-click SEND PC.** `project::send_to_pc` checks
   Lan Mouse status (transfer on, clipboard/files, connected peer) then
   runs `wl-copy --type text/uri-list` with a percent-encoded `file://`
   URI for the active tab's folder; `POST /ctl/send-to-pc`, `buffdeck-msg
   send-to-pc <path>`, Deck **SEND PC** chip, palette `send-to-pc`;
   background thread + result toast; quiet message if Lan Mouse or a peer
   is missing.
4. **LOGIN-01 + LOGIN-02 (done): seamless login.** `src/login.rs`
   (`LoginAuto` state machine, 10 tests); `src/app.rs` auto Enter at spawn
   and every 1.3 s (max 5), opens the login URL once via
   `BUFFDECK_OPEN_URL_BIN`, one lime signed-in toast, one amber stuck
   toast, 0.7 s profile refresh during login; `scripts/fake-freebuff` login
   mode; new e2e suite `login` PASS (9.0 s, no key press, credentials
   written, URL opened exactly once, a2 live and answers `ask`).
5. **Buffy assistant plan (D25):** Buffy is the existing Freebuff CLI
   agent (no new backend, no key); calm surfaces now, ASST-01/02 optional
   **Ask Buffy** helper planned; CALM-01 lists the rest of the
   less-overwhelm pass.
6. **Windows target (D28):** supersedes D7/WIN-01 parked; WIN-02..07
   (build spike, package/install, Fleet, login/terminal, one-click
   receive/install, human test checklist) are in Phase 4D.
7. **Spec v6:** rules (convenience-first, preflight, simple-project,
   Windows-target, LLM best practices), R21-R27, D24-D30, Phase 4D,
   defaults 23-28, DoD 22-28, this roadmap.

### 14.1d Shipped in v5 (earlier this turn; still current)

1. **CHAT-01 + CHAT-02 (done): one-click CLI chat import.**
   `history::pick_import_chat` (+ unit test), `AppView::import_chat` and
   `import_latest_chat`; the History detail button is now **IMPORT & RESUME**
   when the account already has an idle/ended tab (replaces it in one step)
   and refuses with a clear toast while that account is working (the tab is
   never stopped); the palette and
   `Ctrl+Shift+I` run `import-latest-chat` (most recent CLI chat not open in
   a tab). Import resumes with `--continue <chat_id>` in the chat's own
   account profile and original folder, so the whole context stays; chats
   are never copied between accounts.
2. **DESK-06 (done): DESK button and 64/36 desk layout.** Deck tab bar has
   a **DESK** button; the palette has `desk-open`; both call
   `desktop_pane::open_desk` on a background thread and show the result
   toast. Layout: BuffDeck 64% left, right column 36% with Freebuff Desktop
   top and `BuffDeck Desk` terminal (`foot --app-id=buffdeck-desk`) bottom;
   with 2 desktop windows: desktop 1 / terminal / desktop 2. Live check on
   Hyprland 0.57.2 (1 desktop): BuffDeck 1025 px, right column 568 px,
   desktop 568x521 top, terminal 568x521 bottom, user's `foot` tile
   untouched. Full `cargo test` 250 passed, 1 ignored; 27 pane tests.
3. **PROJ-01 + PROJ-02 (done): ProjMap-compatible new project.**
   `src/project.rs` (structure stubs, git init + initial commit,
   `.freebuff/project-id` UUID v4, `.freebuff/.gitignore`, `.projmap.json`
   update with `.bak` and archived entries kept, sorted, atomic),
   `POST /ctl/new-project`, `buffdeck-msg new-project <name>`, e2e suite
   `new-project` PASS. A created project opens in the next free Deck tab.
4. **v5 spec:** rules 18-21, R17-R20, D20-D23, cards CHAT-01..03, DESK-06/07,
   PROJ-01..03, defaults 18-22, DoD 18-21, this roadmap.

### 14.2 Real task roadmap (one order; main flow first)

| # | Card | What | Status |
|---|---|---|---|
| 1 | BRAIN-01 | Brain mode: one connected CLI account reserves its first extra chat tab as the workspace brain in `<buffdeck-home>/brain`; single-line instructions + away ticks (idle/wake/stop), `buffdeck-msg brain ...`, BRAIN chip + Brain dialog (`Ctrl+Shift+B`), e2e `brain` | Done (v8) |
| 2 | CHAT-04 | Multiple chats per account: 12-tab pool (primary + 2 extras), chat strip, `Alt+N` / `Alt+Left` / `Alt+Right`, busy import in extra chat, `open-folder` extra fallback | Done (v7) |
| 3 | PROJ-04 | Preflight checks core: idea overlap, machine fit, notes; `/ctl/project-check`; `--check` | Done (v6) |
| 4 | PROJ-03 | New Project dialog (NEW chip, simple default, CHECK / CREATE ANYWAY, OPEN PROJMAP) | Done (v6) |
| 5 | PROJ-05 | ProjMap popup + `buffdeck-msg projmap` + Deck chip | Done (v6) |
| 6 | PROJ-06 | One-click **SEND PC** via Lan Mouse shared clipboard | Done (v6) |
| 7 | LOGIN-01 + LOGIN-02 | Seamless login state machine + fake login CLI + e2e `login` | Done (v6; live check on restart) |
| 8 | CHAT-03 | Live import check after restart; fake-CLI e2e for `--continue`; "open in tab" hint in History list | Next (main flow) |
| 9 | DESK-04 / DESK-03 | Deck pane chip + account switcher; desktop accounts, hard cap 2 signed in | Open (main flow) |
| 10 | WD-01 -> WD-02 -> WD-03 | Desktop thread actions, Deck DESKTOP strip, comfort + Focus mode | Open (main flow) |
| 11 | CALM-01 / ASST-01/02 | Calm cards; optional **Ask Buffy** helper + start brief (no new backend) | Open (stage 2) |
| 12 | WIN-02 -> WIN-03 | Windows build spike (toolchain + gpui); package + install | Next (Windows PC) |
| 13 | WIN-04 -> WIN-05 -> WIN-06 | Fleet on Windows; login/terminal; one-click receive/install | Open (Windows PC) |
| 14 | WIN-07 | Human test checklist on the 2nd Windows PC (Fleet + send-to-PC) | User testing |
| 15 | DESK-07, UPROJ-02..04, DB-01, UX-00, STAND-01, DESK-05, DESK-01 | Desk/ProjMap polish, recon, audits, benchmark | Open (fill-ins) |
| 16 | QUE-01 -> QUE-08 | Queue and Away Mode up to 12h (Phase 5, LAST) | Open (Phase 5) |
| 17 | READY-01/02 | Peer-ready queue hooks and dual-PC handoff note | Optional, after Phase 5 |
| 18 | LM-02/03, BD-01..03, EVT-01, PAIR-01..03, UX-01 | Lan Mouse / pairing / desktop-link extras | Optional, only when asked |

Tiling is not on the critical path (D20). Row 1 is the v8 brain work,
row 2 is the v7 multi-chat work, rows 3-7 deliver the v6 asks, rows 8-10
finish the single-PC main flow, rows 11-14 cover less overwhelm and the
Windows PC, row 16 is the last big block.

### 14.3 Shipped in v4 (earlier this day; still current)

Shipped and checked in this turn:

1. **UPROJ-01 (done):** `POST /ctl/open-folder`, `buffdeck-msg open-folder
   <folder>` (help lists `open-folder`), tick handler starts the lowest free
   account tab in the folder and switches Deck to it; desktop folder
   precedence aligned with ProjMap; e2e suite `open-folder` PASS, `tabs`
   PASS; full `cargo test` 236 passed, 1 ignored; clippy clean; debug build
   refreshed (the running BuffDeck must restart to pick up `open-folder`).
2. **DESK-02 backend (done) + LAYOUT-01 (done):** `src/desktop_pane.rs`
   (`--desktop-pane status|show|stash|toggle [--json]`, 21 unit tests),
   `scripts/buffdeck-desktop.sh`, Hyprland `SUPER + ALT + D` binding in
   `~/.config/hypr/buffdeck.lua` + require line with backup. Live check on
   Hyprland 0.57.2: show tiles BuffDeck 858 px (62.35%) left and Freebuff
   Desktop 518 px (37.65%) right beside the existing `foot` tile; stash
   hides it in `special:desktop` and restores BuffDeck; toggle brings it
   back. `hyprctl configerrors` clean.
3. **Spec v4:** unified project rules, main-flow-first rule, default layout,
   ProjMap contract, Phase 4B readiness cards, and Phase 5 Queue & Away
   (QUE-01..08) at the end.

Try it now (v6) - restart BuffDeck first to load the new code:

- **New project with checks:** in Deck click **NEW** (or `Ctrl+K` -> "New
  project…", `Ctrl+Shift+N`). Enter a name and a one-line idea. Click
  **CHECK** to see overlap with existing projects and the machine fit, or
  click **CREATE**: a clean project is created at once; with warnings the
  button becomes **CREATE ANYWAY** and the reasons stay on screen. Leave
  the toggle off for a simple project (one empty folder); turn it on for
  the full ProjMap setup. From a shell: `buffdeck-msg new-project <name>
  --idea "..." --check` (add `--full` for ProjMap files).
- **ProjMap:** click **PROJMAP** in Deck (or in the dialog), or run
  `buffdeck-msg projmap`. It opens ProjMap or focuses its window.
- **Send to PC:** open the project in a Deck tab and click **SEND PC**
  (`buffdeck-msg send-to-pc <path>`). The folder goes on the Lan Mouse
  shared clipboard; on the Windows PC paste in Explorer.
- **Login:** just start a tab; a logged-out CLI signs in by itself (Enter
  retries, browser link opens once, one toast). No key press needed.

Try it now (v5) - restart BuffDeck first to load the new code:

- **Import a chat:** open History, pick any CLI chat (also one made outside
  BuffDeck), click **IMPORT & RESUME**. Or press `Ctrl+Shift+I` (or
  `Ctrl+K` -> "Import latest CLI chat") to import the newest CLI chat not
  open in a tab. An idle or ended account tab is replaced; a working
  account tab is left alone with a clear toast.
- **Desk button:** in Deck, click **DESK** (or `Ctrl+K` -> "Open desk:
  Freebuff Desktop + terminal beside BuffDeck"). BuffDeck stays 64% left;
  the 36% right column gets the running Freebuff Desktop on top and the
  `BuffDeck Desk` terminal below (with a 2nd desktop window: desktop 1 /
  terminal / desktop 2). Without a restart, run
  `./scripts/buffdeck-desktop.sh desk --cwd <folder>`.
- **New project:** `buffdeck-msg new-project <name>` (or
  `./target/debug/buffdeck msg new-project <name>`). It creates
  `~/Projects/<name>` (or `$PROJMAP_ROOT/<name>`) as an empty folder,
  registers it for ProjMap, and opens it in the next free tab (v6 default;
  add `--full` for the v5 ProjMap starter files). Names: letters, digits,
  `-`, `_`, `.`; no `/`, no leading `.`, max 48 characters.
- **Tiling is optional:** ignore DESK and `SUPER + ALT + D` completely;
  desktop threads and imported CLI chats still show up in Deck, History,
  and Stats (D20).

Try it now (v4, still valid):

- Press `SUPER + ALT + D` to toggle the Freebuff Desktop pane beside
  BuffDeck (currently shown beside BuffDeck). Or run
  `./scripts/buffdeck-desktop.sh toggle` / `status --json`.
- Restart BuffDeck, then from any folder or terminal run
  `buffdeck-msg open-folder <folder>` (helper under
  `~/.config/buffdeck/bin`, or `./target/debug/buffdeck msg open-folder
  <folder>`). It starts the folder in the next free account tab.
- For a screen-wide 62/38, use a workspace with only BuffDeck and Freebuff
  Desktop; other tiles on the workspace stay untouched and the split is
  62/38 of the BuffDeck + Desktop region. If the split ever drifts (for
  example after a manual resize), run `./scripts/buffdeck-desktop.sh show`
  (or press toggle twice) to restore 62/38.
- For ProjMap on this PC: `buffdeck` is not on PATH yet (UPROJ-04). Either
  start ProjMap with `PROJMAP_BUFFDECK_BIN=<repo>/target/debug/buffdeck` or
  add the binary to PATH; restart BuffDeck first so `/ctl/open-folder` is
  live. `buffdeck-msg` already resolves.

Next tasks in order (the same order as the roadmap table above; main flow
first, then Windows PC, optional extras last):

0. Restart BuffDeck and look at the v6 flow on screen: NEW dialog checks,
   PROJMAP button, SEND PC to the Windows PC, and a logged-out tab signing
   in by itself (LOGIN-02 live check); then CHAT-03 (live import check +
   fake-CLI e2e).
1. DESK-04 (Deck pane chip + palette actions + account switcher) and
   DESK-03 (desktop accounts, hard cap 2) so the pane is a first-class
   in-app control and 1-2 signed-in clients are enforced.
2. WD-01 -> WD-02 -> WD-03 (desktop actions, Deck desktop strip, comfort +
   focus) so the UI is readable and one window is the home; CALM-01 with it.
3. **Windows PC (WIN-02 -> WIN-03 -> WIN-04 -> WIN-05 -> WIN-06 ->
   WIN-07):** build spike first (toolchain + gpui), then package/install,
   Fleet on Windows, login/terminal, one-click receive/install, human test
   checklist. WIN-02 decides the toolchain before any packaging work.
4. **Phase 5 - Queue & Away (QUE-01 -> QUE-02 -> QUE-03/04 -> QUE-05 ->
   QUE-06/07 -> QUE-08)** at the end: local queue, 12h away mode, guards,
   queue panel, e2e + recovery, history/stats, project-scoped + script hooks.
5. Optional stage 2 and extras after the main flow: ASST-01/02 (Ask Buffy),
   UPROJ-02/03/04 (project chip and ProjMap polish), READY-01/02 (peer
   hooks parked), then Lan Mouse tasks (LM-02/03, BD-01..03, PAIR-*) only
   when the user wants them. No optional task may block steps 1-4.

## 15. Findings log

- 2026-12-17 (BuffDeck agent): read `INTEGRATION-LAN-MOUSE.md`, a2a notes
  `lan-mouse-buffdeck` / `lan-mouse`, and the Lan Mouse `dist/INTEGRATION.md`.
  Confirmed on this PC: Freebuff Desktop is an Electron AppImage
  (`/home/bindles/.local/bin/freebuff.AppImage`, user data
  `/home/bindles/.config/Freebuff`); its desktop entry registers
  `x-scheme-handler/freebuff` and is the default handler for `freebuff://`;
  BuffDeck's desktop scan reads `~/.config/freebuff-desktop` only. Wrote
  this spec and shared it. No feature code was started.
- 2026-12-17 (BuffDeck agent, review pass): corrected the CLI profile
  layout wording, the deck strip task reference, and the sharing list; added
  user questions 8-9 (desktop chat text, Desktop app zoom); added the
  PAIR-02 config backup/restore step; pointed base-draft task cards at the
  base draft to avoid two sources of truth.
- 2026-12-17 (BuffDeck agent, v2): user added the standalone-first rule:
  BuffDeck must be fully usable without Lan Mouse and gets extra features
  with it. Added R9, D9, the standalone/supercharged capability matrix,
  STAND-01, absent-case acceptance in BD-01..03/EVT-01/PAIR-01..03/WD-02/
  UX-01, definition-of-done items 1 and 9, risks, and question 10. Noted
  that `lan-mouse` is installed at `/home/bindles/.local/bin/lan-mouse` on
  this PC, so tests simulate absence with `BUFFDECK_LAN_MOUSE_BIN=/nonexistent`.
  No feature code was started.
- 2026-12-17 (BuffDeck agent, v2 review pass): made R1/R5/R6 conditional on
  Lan Mouse; added precedence over the base draft for standalone
  constraints; split UX-01 ownership; rewrote STAND-01 to use only
  `BUFFDECK_LAN_MOUSE_BIN=/nonexistent` through `launch_app` across all six
  suites and grep the per-suite logs; fixed the Layer D and 8.2 wording.
- 2026-12-17 (BuffDeck agent, v3): user asked to bring Freebuff Desktop
  into the BuffDeck workspace, tiled or stashed with the CLI tabs, very fast
  and memory-light; many desktop accounts set up for instant swapping, but
  never more than 2 signed in, with no accidental extra sessions. Recon
  (read-only): Hyprland 0.57.2 on Wayland, `hyprctl` works; BuffDeck window
  class `buffdeck` on workspace 1; Freebuff Desktop window class
  `codebuff-freebuff-desktop` on workspace 311; `special:` workspaces are
  in use (`special:minimized`). Freebuff Desktop: 6 processes, about
  2,086 MB PSS total (GPU 229 MB; renderers 11, 514, 1,315 MB); BuffDeck
  about 141 MB PSS. `~/.config/Freebuff` is a 235 MB Electron profile
  (`Cookies` 0600); `~/.config/freebuff-desktop` is 52 GB of thread data
  (read-only). `app.asar` has `https://freebuff.com/auth/complete`,
  `freebuff://auth/complete?token=...`, `freebuff://user`,
  `freebuff://agentic-lab?skillId=...`, login token key
  `freebuff-login-token`; no thread-open route found. CLI
  `credentials.json` keys: email, fingerprintHash, fingerprintId, id, name,
  tokenStore; CLI has a `login` command. `secret-tool` and
  `gnome-keyring-daemon` exist. Added Layer C2, R10-R12, D10-D13,
  DESK-01..05, budget table, risks, questions 11-13. No GUI launched, no
  writes to profiles, temp asar copy deleted, no feature code started.
- 2026-12-17 (BuffDeck agent, v3 review pass): hardened Layer C2 and
  DESK-01..05: pinned default/active account protection with sign-out
  confirmation; honest cold-swap limit and under-5 s feedback target; wait
  for all profile processes to exit before clearing a session; per-window
  stash/toggle for 2 warm profiles; `open_beside` must handle existing
  windows on workspace 1; secondary-profile `freebuff://` sign-in routing
  test; sign-in completion detection without reading secrets; slow guard
  timer (60 s or more); single state owner in `desktop_sessions.rs`; moved
  DESK-02/03 to Phase 0B and defined the file interleaving with WD-01..03;
  fixed R9/definition-of-done wording and the refresh interval phrasing.

- 2026-12-17 (BuffDeck agent, v4): user asked for the finished Unified Desk
  workflow, a default Hyprland layout (BuffDeck left 62% / Freebuff Desktop
  right 38%) set up for testing, 1-2 tiled desktop clients out of the way
  until needed, queueing work and leaving for up to 12 hours, one unified
  project, main flow first on one PC with multi-PC optional, and readiness
  for a project manager and dual-PC features. Implemented and verified the
  first slice:
  - **Desktop pane + layout:** `src/desktop_pane.rs` (`--desktop-pane
    status|show|stash|toggle [--json]`, env `BUFFDECK_HYPRCTL_BIN`,
    `BUFFDECK_FREEBUFF_APP`, `BUFFDECK_DESKTOP_RATIO`), 21 unit tests;
    `scripts/buffdeck-desktop.sh`; `scripts/buffdeck-desktop.sh status
    --json` live = `separate` (desktop on workspace 9, BuffDeck on 1)
    before the test. Hyprland 0.57.2 facts: `hyprctl dispatch` accepts Lua
    expressions (`hl.dsp.window.move({ workspace, window, follow = false })`,
    `hl.dsp.focus({ window })`, `hl.dsp.window.float({ window, action =
    "disable" })`, `hl.dsp.window.swap({ window, target })`,
    `hl.dsp.layout("splitratio 1.24 exact")`,
    `hl.dsp.workspace.toggle_special("desktop")`); rejected dispatches
    print `warning:`/`error:` but still exit 0, so only `ok` counts.
    Dwindle `splitratio` = 2 x first-child fraction, so 62/38 with BuffDeck
    first is `1.24 exact` (0.76 if BuffDeck is second), not 1.63;
    `BUFFDECK_DESKTOP_RATIO` stays left/right 1.6316 and is converted.
  - **Live layout check (workspace 1, existing `foot` tile kept):** before:
    BuffDeck [12,12] 1390x1056, foot [1416,12] 464x1056, desktop floating
    839x761 on workspace 9. After `show`: BuffDeck [12,12] 858x1056
    (62.35%), desktop [884,12] 518x1056 (37.65%), foot [1412,12] 464x1056;
    state `beside`, `deck_share_pct` 62.35. After `stash`: desktop on
    `special:desktop` (not shown; monitor specialWorkspace empty), BuffDeck
    restored to 1390x1056. After `toggle`: beside again with the same
    geometry. `status` says "62% / 38% of their split; 1 other tiled
    window on this workspace".
  - **Hyprland config (user-requested default key):** new
    `~/.config/hypr/buffdeck.lua` binds `SUPER + ALT + D` ("BuffDeck:
    toggle Freebuff Desktop pane") to
    `<repo>/scripts/buffdeck-desktop.sh toggle`; one `require("hypr.buffdeck")`
    line appended to `~/.config/hypr/hyprland.lua` (backup:
    `hyprland.lua.bak-buffdeck-20261217`); `hyprctl reload` OK,
    `hyprctl configerrors` empty, bind registered (modmask 72, key D).
    Side note: while probing dispatch error behavior, a test
    `hl.dsp.window.float({ action = "bogus" })` toggled the desktop window
    from floating to tiled; it was restored to floating on workspace 9
    (at 93,12) before the live layout check, and `show` then tiled it beside
    BuffDeck as intended.
  - **ProjMap contract:** read `~/Projects/projmap/src/projects.rs` and
    `main.rs` (read-only): ProjMap checks `buffdeck-msg help` for
    `open-folder`, calls `buffdeck-msg open-folder <folder>` detached, parses
    `--fleet-json` `accounts[]` (`name`, `status`, `cwd`, `live`), and
    resolves desktop data via `PROJMAP_FREEBUFF_DIR` /
    `BUFFDECK_DESKTOP_HOME` / `~/Work/desktop` then legacy state. BuffDeck:
    `POST /ctl/open-folder` (validates existing dir, `~/` expansion, 400
    `folder not found`, queue cap 32), `buffdeck-msg open-folder <folder>`
    with help line, app tick opens the lowest free tab via
    `spawn_session_in` and switches Deck; `desktop_home()` now
    `BUFFDECK_DESKTOP_HOME` -> `~/Work/desktop` when `state.json` exists ->
    `~/.config/freebuff-desktop`; e2e suite `open-folder` PASS (0.6 s) and
    `tabs` PASS (3.4 s). `--fleet-json` already exposes the fields ProjMap
    reads.
  - **Checks:** `cargo test` 236 passed, 1 ignored; `cargo clippy
    --all-targets -- -D warnings` clean; `cargo fmt --check` clean; debug
    build refreshed; live desktop pane status/show/stash/toggle verified as
    above. Running BuffDeck (pid 996954) was not restarted, so `open-folder`
    works after the next app start.
  - **Plan:** organized task cards UPROJ-01..04, LAYOUT-01, READY-01/02, and
    **Phase 5 Queue & Away (QUE-01..08) at the end**; main-flow-first rule,
    R13-R16, D14-D19, DoD 13-17, new risks, defaults for all v3 questions.
    No queue code was written yet; Phase 5 is the next build block after
    DESK-03/04 and WD-01..03.

- 2026-12-17 (BuffDeck agent, v4 audit pass): one audit; fixed the named gaps
  worth fixing now: (a) open-folder tick makes one attempt per request,
  prefers a free signed-in tab, drops the duplicate success toast, handles a
  missing CLI with one toast, and never loops over all free slots; (b)
  `desktop_pane` has the non-Hyprland fallback: `show`/`toggle` launch the
  AppImage once only when no Freebuff Desktop process is running (scans
  `/proc/*/cmdline`; never a second instance) and show the quiet hint;
  verified live with `BUFFDECK_HYPRCTL_BIN=/nonexistent` -> "already
  running", no launch; (c) spec counts and claims corrected (236 tests
  passed, 1 ignored; 21 pane tests; R13 and DoD 14 wording). Not done here
  (planned in cards): in-app Deck pane chip/palette (DESK-04), account-aware
  2-window matching (DESK-03), desktop pane refactor (not needed for
  behavior), ProjMap PATH install (UPROJ-04; on this PC `buffdeck` is not on
  PATH yet - use `PROJMAP_BUFFDECK_BIN` or install it), and the queue itself
  (Phase 5). Note: the pane split drifted once from 62.35% to 77.54% between
  checks while state stayed `beside`; running `show` again restored 62.35%
  (idempotent), so `show` is the way to reset a drifted split.

- 2026-12-17 (BuffDeck agent, v5): user asked for one-click import of
  existing CLI chats, a desk button (1-2 desktops + terminal in a 36% right
  column), easy ProjMap new project, a real task roadmap, and a decision on
  whether desktop tiling is needed at all.
  - **Chat storage recon:** History already scans CLI chats from every
    profile config dir, including slot 0 `~/.config/manicode/projects/*/chats`
    (chats made outside BuffDeck on this PC: Work 27, agent2agent 3,
    bd_probe_dir 2, bindles 2, tmp.* 1, buffdeck 1). A CLI chat resumes
    with full context via `--continue <chat_id>` in its own profile and
    folder. Before v5 the History detail button refused whenever the
    account had any live session; now an idle/ended tab is replaced in one
    step and a busy tab is never stopped.
  - **Chat import shipped:** `history::pick_import_chat` (+ test),
    `chat_externally_live` (skips/refuses chats owned by another live CLI
    process), `AppView::import_chat` / `import_latest_chat` /
    `slot_busy_now` (fresh busy check), History **IMPORT & RESUME** button
    (busy account refused with a clear toast), palette and keyboard action
    `import-latest-chat` (`Ctrl+Shift+I`); success is shown only when the
    spawn worked; already-open chat focuses its tab.
  - **Desk button shipped:** `desktop_pane::open_desk` (`desk` CLI action,
    `DESK_TERM_CLASS=buffdeck-desk`, `DESK_COLUMN_SHARE=0.36`,
    `MAX_DESK_DESKTOPS=2`; 27 pane tests), Deck tab bar **DESK** button,
    palette action `desk-open`, background thread + result toast. Live check
    on Hyprland 0.57.2 with 1 running desktop: BuffDeck [12,12] 1025x1056
    (64%), right column [1051,12] 568 wide (35.7%): Freebuff Desktop
    568x521 top, `buffdeck-desk` foot 568x521 bottom; the user's `foot`
    tile stayed untouched at [1633,12] 247x1056; message `beside: Desk
    open: BuffDeck 64% left; right column 36%: Freebuff Desktop (top),
    terminal (bottom). 1 other tiled window on this workspace stays
    untouched.` The 2-desktop stacking (desktop 1 / terminal / desktop 2)
    is covered by unit tests; a live 2-client check waits for DESK-03/
    DESK-07.
  - **New project shipped:** `src/project.rs` (6 tests: name validation,
    project creation, `.projmap.json` update + `.bak`, backup-merge,
    UUID v4 project-id, `.freebuff/.gitignore`), `POST /ctl/new-project`,
    `buffdeck-msg new-project <name>`, e2e suite `new-project` PASS. Follows ProjMap's
    rules in `~/Projects/projmap/src/projects.rs`; ProjMap code not edited.
  - **Decision D20:** tiling is not required. Desktop threads enter
    read-only from the desktop scan and CLI chats enter with full context
    through import; the desk button and `SUPER + ALT + D` toggle stay as
    optional convenience only.
  - **v5 audit pass fixes (one audit):** import reports success only when
    the spawn worked; the busy check uses fresh signals (working flag,
    unclosed chat steps, output within 3 s); chats owned by another live
    CLI process are skipped/refused; an already-open chat focuses its tab;
    `read_map` merges `.projmap.json.bak` like ProjMap (test added); spec
    wording fixed (48-char names, refused vs disabled, new-project write
    exception). Not changed: `desk_with` helper refactor, moving the desk
    job handle into `desktop_pane`, live 2-desktop check (DESK-07), fake-CLI
    import e2e + History "open in tab" hint (CHAT-03).
  - **Checks:** `cargo test` 250 passed, 1 ignored; `cargo clippy
    --all-targets -- -D warnings` clean; `cargo fmt --check` clean; e2e
    `new-project`, `open-folder`, `tabs` PASS; debug build refreshed.
    Running BuffDeck (pid 996954) was not restarted; the new DESK button,
    History import button, and `/ctl/new-project` are live after the next
    app start (the `desk` CLI action works now via
    `./scripts/buffdeck-desktop.sh desk [--cwd <dir>]`).

- 2026-12-17 (BuffDeck agent, v6): user asked for new-project checks
  (is the idea already implemented elsewhere; does it need tools that
  belong to another machine), information about redundancy/tool checks,
  simple folder-is-the-project creation, a ProjMap popup, one-click
  send-to-PC (Windows target), seamless login, a way to use the Buffy
  assistant to feel less overwhelmed, **convenience > security**, and a
  real task list with LLM best practices before installing on the 2nd
  Windows PC and human testing.
  - **Recon:** ProjMap map `~/Projects/.projmap.json` has 3 mapped
    projects (agent2agent, buffdeck, projmap) + folder entries (artex, gpui,
    laravel-rust, os-contrib, rust-anything); ProjMap release binary exists
    at `~/Projects/projmap/target/release/projmap` (not on PATH); Lan Mouse
    0.11.0 live status shows peer `ASUS-TUF-Z790` (10.0.0.184) connected,
    transfer enabled with clipboard + files on, auto limit 2048 MB,
    download dir `~/Downloads/Lan Mouse`; `wl-copy` 2.3.0 present; remote
    attachments already exist (signed `/msg-file`, max 5 x 25 MB); gpui 0.3
    and gpui-kit 1.0 have Windows cfg code, rust target
    `x86_64-pc-windows-gnu` installed, no mingw gcc on this PC -> WIN-02
    spike; existing remote code has no BuffDeck on Windows yet -> WIN-02..07.
  - **Preflight + simple project shipped:** `src/project.rs` gained
    `SimilarProject`, `MachineCheck`, `Preflight`, `preflight`,
    `preflight_json`, `create_project_simple`, `projmap_bin`/`open_projmap`,
    `LanPeer`/`parse_lan_status`/`uri_list_for`/`send_to_pc` (+8 tests);
    `/ctl/project-check`, `/ctl/open-projmap`, `/ctl/send-to-pc`;
    `new-project` takes `--idea`, `--full`, `--check`; `buffdeck-msg` gained
    `projmap` and `send-to-pc`; default new project is an empty folder +
    `.projmap.json` entry.
  - **UI shipped:** Deck tab bar has **NEW**, **PROJMAP**, **SEND PC**
    chips; NEW opens the centered New Project dialog (name, optional idea,
    simple/full toggle, CHECK, CREATE / CREATE ANYWAY, OPEN PROJMAP,
    CLOSE) with a checks card (overlap list with shared words + path,
    machine-fit label + reasons, notes); palette actions `new-project`
    (`Ctrl+Shift+N`), `open-projmap`, `send-to-pc`; dialog is in
    `views_deck.rs` (`render_newproj_dialog`).
  - **Seamless login shipped:** `src/login.rs` (`LoginAuto`, 10 tests),
    `src/app.rs` auto Enter (immediate + 1.3 s retry, max 5), one-shot URL
    open via `BUFFDECK_OPEN_URL_BIN`, signed-in/stuck toasts, 0.7 s profile
    refresh during login; `scripts/fake-freebuff` login mode
    (`FAKE_FREEBUFF_LOGIN=1`, drops the first Enter, URL
    `https://example.test/login`, writes `fake-login-a2@example.test`,
    markers log); new e2e suite `login` PASS (9.0 s: no key press,
    credentials written, URL opened once, a2 live and answers `ask`).
  - **Buffy assistant decision (D25):** Buffy is the Freebuff CLI agent
    BuffDeck already runs; no new LLM backend. v6 ships calm surfaces
    (small chips, one-dialog project start, automatic login); ASST-01/02
    plan an optional **Ask Buffy** helper that prefills a free tab with a
    prompt + context (explain checks, start brief, "what next?") and never
    auto-sends. CALM-01 lists the rest of the less-overwhelm pass.
  - **Windows decision (D28):** the Windows PC is a real BuffDeck target;
    D7/WIN-01 parked is superseded. Cards WIN-02..07 are in Phase 4D and
    section 14; WIN-02 (build spike) is next for the Windows work.
  - **v6 audit pass (one audit):** checks now run live while typing in the
    dialog (and still on CHECK/CREATE); warnings need the first CREATE click
    to turn the button into CREATE ANYWAY; SEND PC uses only the active live
    tab folder (no `last_cwd` fallback); `wl-copy` has a 5 s timeout; a
    spawned ProjMap is reaped; Esc closes the dialog from any focus; e2e
    `ui` renders and screenshots the New Project dialog through
    `BUFFDECK_DEV_NEWPROJ`. Not changed (recorded as future polish): splitting
    `src/project.rs` and grouping dialog state into a struct, a duplicate
    chip helper, and a live send against the real Windows peer.
  - **Checks:** unit tests + clippy + fmt clean; e2e `login`, `tabs`,
    `open-folder`, `new-project`, `project-tools`, `ui` (with the New Project
    dialog screenshot) PASS; debug build refreshed. Running BuffDeck (pid
    996954) was not restarted, so the new chips, dialog, routes, and login
    automation are live after the next app start; the dialog screenshot was
    taken under headless sway and not reviewed on the real desktop.

- 2026-12-17 (BuffDeck agent, v8): user asked to plug one connected CLI
  account in as the brain to help control all projects, with the user or
  while away. Chose the first extra chat tab of the account as a reserved
  brain chat in `<buffdeck-home>/brain` with an `AGENTS.md` playbook, using
  the existing CLI login (D25/D32); single-line prompts with state reuse
  `delivery_action`; away mode is runtime-only with idle/wake/stop; control
  via `POST /ctl/brain` and `buffdeck-msg brain ...`. Implemented and
  checked (281 unit tests, 12 e2e suites incl. new `brain`, UI Brain dialog
  screenshot); audit pass added brain-tab reply routing, signed-in account
  checks, dead-tab away recovery, focus preservation and single publish per
  tick; spec v8 synced to the Lan Mouse copy.

## Appendix A - Facts checked on this Linux PC (2026-12-17)

- `~/.local/share/applications/freebuff.desktop`:
  `Exec=/home/bindles/.local/bin/freebuff.AppImage %U`,
  `MimeType=x-scheme-handler/freebuff;`.
- `xdg-mime query default x-scheme-handler/freebuff` -> `freebuff.desktop`.
- Running Freebuff Desktop processes: `/tmp/.mount_freebu8eXXIu/freebuff`
  with `--user-data-dir=/home/bindles/.config/Freebuff` (Electron renderer,
  GPU, network, utility processes; host version 0.0.211).
- BuffDeck desktop data: `~/.config/freebuff-desktop` (override
  `BUFFDECK_DESKTOP_HOME`); read-only (SQLite WAL index file can change on
  read).
- BuffDeck CLI path: `config::cli_bin()` -> `BUFFDECK_CLI_BIN` or
  `~/.config/manicode/freebuff`.
- Lan Mouse binary on this PC: `/home/bindles/.local/bin/lan-mouse` (in
  `PATH`). Tests simulate absence with `BUFFDECK_LAN_MOUSE_BIN=/nonexistent`.
- BuffDeck home: `~/.config/buffdeck` (override `BUFFDECK_HOME`); control
  token file `ctl.env` (0600).
- Lan Mouse repo on this PC: `/home/bindles/Work/lan-mouse`; dist:
  `/home/bindles/Work/lan-mouse/dist`.
- Desktop session: Hyprland 0.57.2 on Wayland (`hyprctl` at `/usr/bin`);
  BuffDeck window class `buffdeck`; Freebuff Desktop window class
  `codebuff-freebuff-desktop`; special workspace `special:minimized` in use.
- Freebuff Desktop memory (PSS, 2026-12-17): 6 processes, about 2,086 MB
  total; BuffDeck pid 996954 about 141 MB. CLI processes: 10, about 2,543 MB
  total.
- Freebuff Desktop profile: `~/.config/Freebuff` (235 MB); thread data:
  `~/.config/freebuff-desktop` (52 GB, read-only).
- OS keyring tools: `secret-tool` at `/usr/bin/secret-tool`,
  `gnome-keyring-daemon` present.
- Hyprland 0.57.2: `hyprctl dispatch` takes Lua expressions (`hl.dsp.*`);
  dwindle `splitratio 1.24 exact` gives 62/38 with BuffDeck as first child;
  `hyprctl -j clients` / `-j monitors` give window/workspace/special data.
- Default desk layout on this PC: live after v4 on workspace 1 - BuffDeck
  [12,12] 858x1056 (62.35%) left, Freebuff Desktop [884,12] 518x1056
  (37.65%) right, existing `foot` [1412,12] 464x1056 third tile; stash uses
  `special:desktop`; keybinding `SUPER + ALT + D` in
  `~/.config/hypr/buffdeck.lua` (backup `hyprland.lua.bak-buffdeck-20261217`).
- ProjMap repo: `~/Projects/projmap/src/projects.rs` and `main.rs`;
  `~/Projects/projmap/BUFFDECK.md`; ProjMap calls `buffdeck-msg open-folder`,
  reads `buffdeck --fleet-json`; BuffDeck helper at
  `<BUFFDECK_HOME>/bin/buffdeck-msg`; `~/Work/desktop` exists but is empty
  today (real desktop data: `~/.config/freebuff-desktop`).

## Appendix B - Prompt template for one task

```
Task: <ID and title> (from UNIFIED-WORKSPACE-SPEC.md, section 9)
Read first: UNIFIED-WORKSPACE-SPEC.md, INTEGRATION-LAN-MOUSE.md, <task files>,
and a2a notes buffdeck-workspace / lan-mouse-buffdeck.
Own only these files: <files>. Do not edit other files.
Acceptance: <copy the task's acceptance lines>.
Before editing, restate the acceptance check in one line.
Run: <focused check(s)>.
When done: write a 5-line note to a2a note buffdeck-workspace, send the other
owner a one-line status, and report files + check output.
Standalone rule: the feature must work with Lan Mouse absent; add the
absent-case test (`BUFFDECK_LAN_MOUSE_BIN=/nonexistent`).
Main-flow rule (v4): the feature must work on one PC with no peer, no Lan
Mouse, no ProjMap; optional extras degrade quietly and never block.
Queue rule (v4): persist before send, never double-send, 12h cap and timeouts
in one place, never auto-approve prompts, test with fake CLI + fake clock.
Ask the user before: firewall, pairing/trust, GUI launches, moving real
windows, deleting data. Never store credentials outside the OS keyring.
```

## Appendix C - Glossary

- **BuffDeck:** Linux app that manages Freebuff CLI accounts/tabs, reads
  Freebuff Desktop data, and handles Fleet, messages, remote control, and
  workflow tools.
- **Freebuff Desktop:** the Electron desktop app for Freebuff threads.
- **Freebuff CLI:** the command-line agent (`freebuff`), run in tabs by
  BuffDeck.
- **Lan Mouse (the mouse-lan kit):** the cross-PC desktop tool:
  mouse/keyboard sharing, clipboard/files, window handoff. Optional for
  BuffDeck.
- **Standalone mode:** BuffDeck running with no Lan Mouse installed; every
  core feature works.
- **Supercharged mode:** BuffDeck running with Lan Mouse installed; extra
  desktop-fabric features appear (link card, repair, send window, push
  files, events, one-code provisioning).
- **Control plane:** the app that decides and tracks work (BuffDeck).
- **Desktop fabric:** the layer that moves input, files, and windows between
  PCs (Lan Mouse).
- **Bridge / contract:** a small typed interface (CLI JSON + local routes)
  between two programs that stay separate.
- **Window handoff:** showing a window from one PC on the other PC's screen
  and forwarding input to it; the program keeps running on its own PC.
- **Pairing:** the one-time trust setup between two PCs.
- **Deep link:** a URL such as `freebuff://...` that opens the app to a
  place.
- **Focus mode:** a layout with only the current terminal or conversation,
  hiding navigation and side panels.
- **Desktop pane:** the real Freebuff Desktop window, tiled beside BuffDeck
  or stashed in a hidden workspace by Hyprland and controlled from BuffDeck.
  Not an embedded browser.
- **Warm / standby account:** a desktop account that is signed in now. Max
  2: one active, one optional standby.
- **Ready (cold) account:** an account set up in BuffDeck but not signed in.
  No process, 0 MB; it signs in when swapped in.
- **Warm swap:** switching between the 2 signed-in desktop accounts without
  relaunching the app.
- **Session guard:** the check that keeps signed-in desktop accounts at 2 or
  fewer and signs out extras.
- **Special workspace:** a hidden Hyprland workspace used to stash a window
  (for example `special:desktop`).
- **Default desk layout:** BuffDeck tiled left at 62% and Freebuff Desktop
  tiled right at 38% on the same Hyprland workspace; `SUPER + ALT + D`
  toggles beside/stash (`buffdeck --desktop-pane`).
- **Unified project:** one folder (plus read-only `.freebuff/project-id`
  when present) that links CLI tabs, desktop threads, the desktop pane,
  and queue items; `buffdeck-msg open-folder <folder>` opens it in the next
  free account tab.
- **Queue & Away:** the Deck control that starts the queued work and arms
  away mode (up to 12 hours), with caps, guards, countdown, and a
  "while you were away" summary on return.
- **needs_input:** a queued item whose CLI turn is waiting for a question or
  approval; it is never auto-approved and is listed in the summary.
- **Preflight checks (v6):** local checks BuffDeck runs before creating a
  project folder: idea overlap with existing projects/folders (redundancy),
  machine fit from the tools named in the idea (this PC vs Windows PC vs
  split), and name/folder/root notes. They explain reasons and never block.
- **Simple project (v6):** the default new-project shape - one empty folder
  that is the project, plus one `.projmap.json` entry; ProjMap's starter
  files/git/project-id are the opt-in full form.
- **Ask Buffy (v6, planned):** optional in-app helper that prefills a
  prompt + context for the Freebuff CLI agent BuffDeck already runs; no new
  LLM backend, never auto-sends.
- **Send to PC (v6):** one click puts the active project folder on the Lan
  Mouse shared clipboard (`text/uri-list`) so the connected Windows PC can
  paste it.
