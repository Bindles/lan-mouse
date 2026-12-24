# Lan Mouse 1.0 - card task list

Goal: two PCs feel like one desk. Zero setup at login, one gesture to move a
window or the pointer, one click to send a window home, and no silent failures.
Then, only when 1.0 is finished and polished: one-click setup, a 3rd PC, and a
tiny bus for other tools. Full task detail: `dist/SPEC-V2.md`.

Legend: `[x]` done, `[~]` built, needs a real two-PC check, `[ ]` next.

## Workflow roadmap (2026-12-21) - user priority order

Goal: use one mouse and keyboard on both PCs with little friction. Linux
starts on its own at login. Windows starts with one click. Tap F1 opens
Options for games and rare extras; tap must work on both PCs. Work from top
to bottom.

**Stability reset (2026-12-22):** roadmap feature work is paused. Basics only:
one peer (ASUS `10.0.0.184` on the left edge), screen edges, clipboard on; file
transfer, window drag, phone, messages and experimental modes stay off. Run
`lan-mouse start` to reset to basics. Lan Mouse shuts itself off after 5
minutes with no peer (`idle_shutdown_minutes = 5`; `0` = never) and Linux
`lan-mouse-wake.timer` starts it again when the paired PC answers ping. Mouse
service restarts after a crash (`Restart=on-failure`, `RestartSec=2`). Window
handoff is stopped by `start` on both PCs and the new Windows build never
hides the source window.

### P0 - Urgent for daily work

| | Task | State |
|---|---|---|
| `[~]` | Round 6b: lock key is Super+Alt+L (2026-12-24) | Moved off Super+Alt+F4 (too close to Alt+F4). Super+Alt+L was free in `~/.config/hypr/*.lua`; used on Linux captured chord, Hyprland bind, Windows hook (`VK_L`), Command Center, Options, key sheet, README and DOC.md. F1/F2/F3 and give-back unchanged; F4 unused. 156 tests pass, clippy clean. Windows zip SHA256 `988678550cb7573e2b36a1167f8f871da473d79bf4182ac68d87224b1a9b1337`; Linux installed (`d7f10683`). |
| `[~]` | Round 6: three-PC names, give-back key, Windows F4 lock, UI buttons (2026-12-24) | On `feat/quick-switch` (`a019200`): quick-switch defaults F1 pon (ASUS 10.0.0.184), F2 chicken (11400 PC), F3 stephen (Legion 10.0.0.168); nicknames resolve and show in status/UI/notes. Own-PC key gives the mouse back and drops an incoming controller; still allowed while locked. Windows hook catches Super+Alt+F4 lock and F1-F3 switch. Command Center adds one-click pon/chicken/stephen/Back here buttons; Options and key sheet renamed to Lock mouse with key hints. 156 tests pass, clippy clean; Linux installed/restarted (`CONNECTED - pon`), config unchanged. Windows zip rebuilt SHA256 `375274705473bd3e386a4a8701c410c9a0c01a7e8b954fb3ae261eede93ba545`; not installed on ASUS/Legion. Chicken IP unknown and only pon is configured on Linux; real Windows F4/give-back not run. |
| `[~]` | Round 5: mouse lock key, faster reconnect, lighter input path (2026-12-24) | On `feat/quick-switch` (`2b38317`): Super+Alt+F4 toggles mouse lock (Game mode) via Hyprland bind, captured F4 chord, CLI/Command Center/Options; F1/F2/F3 untouched, F3 free for the Legion. Retry backoff 1-5 s -> 250 ms-2 s. Drag/drop marker files checked only on capture Begin (was four file reads per pointer event). Repeated reconnect and dtls log lines throttled to once per 30 s with skipped count. Loopback: edge return 76 -> 75 ms, kill+restart recovery 1036-1182 -> 323-466 ms, graceful restart 1182 -> 323 ms, idle CPU about 0% before and after, idle memory 28.05 -> 28.49 MB (no change), 155 tests pass, clippy clean. Linux installed and restarted (`commit_hash:2b383174`), game mode toggled live and left off; config unchanged. Windows zip rebuilt, nothing installed on ASUS or Legion. Real pointer latency and a real game session not measured. |
| `[~]` | ASUS still on old build - link flaps (2026-12-24) | Diagnosed from live logs after the round-4 install on the Alienware. Linux is healthy: `lan-mouse.service` active, one daemon, round-4 code (`6d992af`), portal capture started with no errors, extras off, clipboard on, game mode off, config unchanged, single 1920x1080 monitor. `10.0.0.184` answers ping with 0/150 loss at 200 ms and 0/100 at 50 ms, and the TCP data link stays up, but the input link flapped: 58 `peer did not respond; reconnecting`, 32 DTLS connect timeouts and simultaneous drops in both directions every 5-100 s. The peer `Hello` over the daemon IPC reports commit `74219072` = `7421907` (2026-12-11), which lacks `19cb806` (2 s listener accept reset, 2 s heartbeat, dead listener links never closed), `54a0dac`, `67a0118` and `6d992af`. The dist packages were built 3 minutes before the `6d992af` commit and reported `commit_hash:54a0dac2`; rebuilt both from committed `6d992af` (now `commit_hash:6d992af0`), repackaged, installed Linux `~/.local/bin/lan-mouse` (12,599,832 bytes SHA256 `bfb352c6e6c85d211f531b6281ef755ea63fecd6390bdca29120b7f43403dece`; tarball 15,651,518 bytes SHA256 `bbd3c51fbddf1cf319c5c3c3f2bdd4223298e429b40681c363d18c73ef5f289f`; Windows exe 7,949,312 bytes SHA256 `2399bf3877e6251184aad7dd51597e8e14312400b9ad24241c1024d304f51477`; zip 3,697,051 bytes SHA256 `3a8e39a21de42a694bbc0320762681be263c226b6c5a7aa0c784199fd19db628`) and restarted the service. `cargo test --workspace` 155/155 passed. No code change. Left for Nick: copy `dist/lan-mouse-windows-x86_64.zip` to the ASUS, run `install-windows.cmd` (admin), then `lan-mouse.exe start`; `lan-mouse.exe --version` must show `commit_hash:6d992af0` and `lan-mouse.exe status` must show connected. |
| `[~]` | Input path polish round 4 (2026-12-24) | Fixed on `feat/quick-switch`: return barriers for peers that control this PC are now keyed by peer IP instead of `ip:port` (the peer's UDP port changes on reconnect), a new Enter from the same peer replaces its old barrier, and a Leave from any port of that peer clears it. Before, a stale barrier stayed on the left edge and the edge handler (`edge_priority`) dropped the outgoing capture on every push, so the cursor stuck at the left edge instead of returning to the left PC. When the return barrier hands control back (past the 150 ms grace), the barrier is removed at once and the local client at that edge is captured again as soon as the peer releases, so one push returns the cursor to the left PC. The return-barrier and drop-outgoing paths now go through `release_capture` so `active_client` and the outgoing bounce guard cannot stay set after a return. Two new tests cover the stale barrier on reconnect and a Leave from a new port; `cargo test --workspace` passes 155/155, `cargo fmt --check` clean, `cargo clippy --workspace --all-targets --all-features` clean. `scripts/loopback-check.sh` adds 100 left-right-left edge returns: `cli_fail=0 stuck=0 connected=yes total=7605 ms avg=76 ms/return`; other checks unchanged (startup 273 ms, 12+6 rapid rounds 0 failures, restarts 1035-1179 ms, 30 s idle clean, graceful restart 1180 ms, 0 panics). Rebuilt Linux `dist/lan-mouse-linux-x86_64.tar.gz` 15,651,543 bytes SHA256 `0d416a6ae8f9a7003c8f8b73c47d822a638f32759581833e4bc845908dcfad59` (binary `84009f30bd3386cb846219b8ed1256b06a2cc2b62b4708f04f2d453562d62012`); Windows `dist/lan-mouse-windows-x86_64.zip` 3,697,058 bytes SHA256 `ca21011fb2bbb2f0e668f33039c55b5618ab33a00651a84e86bd37f39edf005e` (exe 7,949,312 SHA256 `7a2b2639dd5e6f9702fb4d753bfea6a0ac7274bc6e6adf5e9c48e5f165777b41`). Nothing installed; live service still runs the old binary and live config is untouched. Left for Nick: copy the zip to ASUS and run `install-windows.cmd` then `lan-mouse.exe start`; install Linux from the tarball; live two-PC edge-return check. |
| `[~]` | Input path polish round 3 (2026-12-24) | Fixed on `feat/quick-switch` (commit after `67a0118`): late `Input` after `Leave` is dropped so a stray packet cannot press a key or button, orphan capture input without an active capture is dropped (no implicit `Enter`), a quick switch cancelled before capture `Begin` ignores the late `Begin` (return to this PC or a second target during a switch), the layer-shell backend clears pointer focus on release (a click on the hovered edge strip stays local) and waits for a push instead of grabbing when a strip starts under the pointer at startup, and scroll frames clear the discrete flag / send `axis_stop` so scroll cannot stall or double. New tests cover each fix; `cargo test --workspace` passes 153/153, `cargo clippy --workspace --all-targets --all-features` clean. `scripts/loopback-check.sh` extended for quick-switch keys and rapid switches: f2/f1 ok, f3 and unknown PC refused, `--to` IP and plain return ok, 12+6 rapid rounds 0 failures with capture settled on local and both peers connected, 5/5 peer restarts ~1190 ms, 30 s idle clean, graceful restart 1189 ms, 0 panics. Linux `dist/lan-mouse-linux-x86_64.tar.gz` rebuilt size 15,648,724 SHA256 `d456bf2fd8dffe205a01f590a6fa8e61cf09bca4d1445122873c7c064aaaac21`; Windows `dist/lan-mouse-windows-x86_64.zip` rebuilt size 3,694,515 SHA256 `dcb1a6bda31092bfc1fcaacb5bafbaf8d8d18f62d25f45488ff75acd80096f92` (exe 7,944,704 SHA256 `1603e3f3cfdf8a799c166b022980f6a721028287d37003bcbf54af9da8bf7320`). Nothing installed; live service still runs the old binary. Left for Nick: copy the zip to ASUS and run `install-windows.cmd` then `lan-mouse.exe start`; install Linux from the tarball (`./install-linux.sh`); the `switch_keys` block is an example only in README (defaults work with no config edit). |
| `[~]` | Mouse and keyboard sharing on both PCs | Linux mouse service is active and listening on 4242; peer `ASUS-TUF-Z790` `10.0.0.184` connected on the left edge. Rebuilt Windows exe `7a2b2639...` (zip `ca21011f...`, 2026-12-24) adds per-PC switch keys F1/F2/F3, the input path fixes and the round-4 left-edge return fix; run `install-windows.cmd` and `lan-mouse.exe start` on ASUS to match. Clipboard is always on in basic mode. |
| `[~]` | Linux auto-start at login | `lan-mouse.service` enabled in `graphical-session.target.wants`; `lan-mouse-wake.timer` also linked there; `lan-mouse-handoff.service` stays disabled. Mouse sharing is running now. Login and reboot check pending. |
| `[x]` | Off with one PC, auto-wake | Idle shutdown default is 5 minutes with no peer (`idle_shutdown_minutes = 5`, `0` = never; old `idle_shutdown_hours` still read). Live temp daemon test 00:14 UTC: unreachable peer, 1-minute limit -> exit 0 after 60 s, log `no peer detected for 1 minute(s); shutting Lan Mouse off`. Linux `lan-mouse-wake.timer` active at login and runs `lan-mouse wake` every 30 s: live stop at 00:15:18 was restarted by the timer 16 s later (log `peer 10.0.0.184 answers ping; starting Lan Mouse`); offline-peer temp config left the service inactive. Real 5-minute peer-off wait and Windows live check pending. Windows turns off the same way but has no wake timer; start by hand. |
| `[x]` | Start Lan Mouse click on Linux | App launcher entry runs `lan-mouse-start` -> `lan-mouse start` (mouse, keyboard and clipboard sharing; clears Transfer mode, stops window handoff, enables and restarts the mouse service). Live check 2026-12-23 02:02 UTC: service active, connected to ASUS, clipboard on, capture marker 0 while idle. |
| `[~]` | Windows manual start only | Windows has no Run key, Startup folder or Task Scheduler entry. New exe creates **Start Lan Mouse** on Desktop and Start Menu; `install-windows.cmd` and `start` stop `lan-mouse-handoff.exe` and force extras off. Needs copy, `install-windows.cmd`, and live check on Windows. |
| `[~]` | F1 tap opens Options | Single tap F1 opens Options on Linux (GTK) and Windows (native Yes/No/Cancel dialog): Yes = Game mode, No = Transfer mode, Cancel = close. Hold gestures dropped; F1 + drag window still works and its release does not open Options. 2026-12-23 02:06 UTC: F1 hotkey tap opened Options while the daemon ran; 4 status polls stayed connected with clipboard on, capture marker 0, no freeze. Portal activation fix in `input-capture/src/libei.rs`: track the latest activation, cancel it with a per-activation token, and release stale queued activations during a 600 ms handover grace. Windows cross-build passes; Windows live F1 check pending Nick. |
| `[~]` | Transfer mode off/on in Options | Turn Transfer mode on/off in Options (tap F1; turning on asks for confirmation in a dialog) or `lan-mouse extras on --confirm|off`; plain `extras on`/`toggle` without `--confirm` is refused. Starts/stops the handoff service/daemon and restarts the mouse daemon so files, messages and the phone page match. Clipboard sync is always on in basic mode and needs no confirmation; only extras (files, window handoff, messages, phone page) require confirmed Transfer mode. Old config true values are ignored; the log records who turned it on. Off by default; nothing extra is captured while off. Linux path live-checked; Windows live check pending. |
| `[x]` | Safety defaults | Clipboard sync is always on in basic mode: old `clipboard = false` values are ignored, it starts with `lan-mouse start`, and TCP 4242 listens. All other optional features are off by default: old config true values are ignored, plain `extras on`/`toggle` is refused, and only a confirmed turn-on (Options F1 dialog or `extras on --confirm`) enables Transfer mode for the session. No extras runtime flag on a fresh install; nothing reads, captures or sends files, processes or windows, opens the phone page, or starts handoff until opted in; clipboard stays on. `lan-mouse start` stops handoff and clears Transfer mode on both PCs. Default idle shutdown is 5 minutes with no peer; on Linux `lan-mouse-wake.timer` starts the service again when a configured peer answers ping. The new Windows build never hides the source window (the old `lan-mouse-handoff.exe` does). `lan-mouse-handoff.exe` is stopped by `start`, `install-windows.cmd` and `handoff update`, so no yellow border or hidden windows by default. No Windows login autostart. Command Center shows **Risky features: OFF/ON**; turning on opens a warning dialog with Cancel as the default. The mouse link keeps a silent peer for 5 s before dropping and only resets reconnect backoff after a 10 s stable link. |
| `[~]` | Connection flaps | 2026-12-23 00:25-00:40 UTC: repeated `peer did not respond; reconnecting` / `releasing capture: peer link lost`. A 5 Hz ping probe to ASUS around the 00:35:16 UTC flap had 0 lost replies and max gap 0.32 s, so Wi-Fi was clean; Windows (old build, `handoff_active` true) went silent for over 2 s. Linux now keeps the link for 5 s and holds capture through short stalls; real fix needs the new Windows build. |
| `[~]` | Install new Windows build | New exe `dist/lan-mouse-windows-x86_64.exe` (7,837,184 bytes, SHA256 `d16d812561d0679ffce491e8cf7369b5cabba150b498e3806b2566d98a4bcb4d`, built 2026-12-23 04:01 UTC) has `lan-mouse start` (stops `lan-mouse-handoff.exe`, fresh mouse daemon only), left-edge bounce guard (ignores a bounced `Enter` from the peer for 1 s after Linux enters it), portal activation fix, clipboard always on in basic mode, requires explicit confirmation to turn handoff/extras on, adds the five-key release chord (default includes Esc), removes the old handoff window hide (source window always stays visible), shuts down after 5 minutes with no peer (`idle_shutdown_minutes = 5`, no wake timer on Windows: start by hand), and the installer runs `start` and repairs windows left invisible by the old build. `dist/lan-mouse-windows-x86_64.zip` (SHA256 `8287428d056ee59b4eb2dd26b0e0dca2a631a16e848d2629d3980156ec941670`) has `install-windows.cmd` + `install-windows.ps1`. The Windows desk launcher now runs basic `start` instead of `handoff ensure`. Run `install-windows.cmd` on Windows, then `lan-mouse.exe start` and `lan-mouse.exe status`. Clipboard is always on, so no clipboard setting is needed; `release_bind` defaults to five keys, so only add `release_bind = [ "KeyLeftCtrl", "KeyLeftShift", "KeyLeftMeta", "KeyLeftAlt", "KeyEsc" ]` and restart if the existing Windows config overrides it with old four keys. Live check pending. WinRM from Linux has no WSMan client, SSH 22 is closed and SMB 445 denies access. |

### P1 - Next (workflow extras when needed)

| | Task | State |
|---|---|---|
| `[~]` | Wake any PC on LAN | Built in the Command Center Power panel: discovery reads the local ARP table first, then runs a short UDP sweep plus subnet broadcast only when the ARP table has no PCs; loopback, this PC and other subnets are skipped. Each discovered PC shows host name when known, IP, MAC and plain words **Can be woken: MAC address found.** or **Cannot be woken: no MAC address found.** **Scan LAN** / **Cancel scan** stops a fast scan. **Add to Power list** saves one PC to `power.toml`; nothing is auto-added. Power controls stay OFF by default and every Wake still asks first. Unit tests cover ARP/table parsing, MAC lookup, subnet filtering, add-to-managed, no auto-add and the wake gate (README updated). Live Command Center check with Nick pending. |
| `[~]` | Drag a file to the edge | Built on Linux with drop tab and progress card. Needs a real two-PC drag check. |
| `[~]` | Drag a process/window to the other PC | Built: hold F1 and drag an allowed window to the facing edge, then **Send back**. Needs a real two-PC drag check. |
| `[~]` | Drop files on a viewer | Built. Needs a real two-PC check. |
| `[~]` | Real game session check | Test F1 tap with Fortnite and confirm the mouse stays on this PC. |
| `[ ]` | Reboot test on both PCs | See **Handoff for Nick** below: confirm Linux starts mouse sharing at login, Windows stays off until **Start Lan Mouse**, and tap F1 opens Options on both PCs after a cold reboot. |

### P2 - Later (less used, stay opt-in)

| | Task | State |
|---|---|---|
| `[~]` | Desk messages and phone page | 2026-12-22 live loopback check on temp config/ports passed: page GET 200 with parsed ids/forms and no external URLs; bare token 200; wrong token/root/traversal 404; PUT 405; favicon 204; seeded feed.json 200 with `no-store`; sent/noted banners; empty/2001-byte prompt 400; empty/501-char note 400; note with no peer gives a clear 500; 8 prompts deliver Unicode intact and the 9th hits 429; `phone.toml` loose mode fixed to 0600 on load. Real phone over Wi-Fi still needs UFW 8787 open and Nick's phone (see **Handoff for Nick**). |
| `[~]` | Third PC (3 max) | Core built and verified locally with a temp 2-peer config (Windows left + PC3 right give both handoff targets; a 4th client logs the 3-PC warning and keeps first 2). PC3 `10.0.0.168` still has no ping reply and discovery lists it `unknown`, not installed (2026-12-22). Live check with PC3 pending (see **Handoff for Nick**). |
| `[~]` | Remote install and update (`install-on`, `update-on`) | Built with no stored credentials (SSH keeps key/agent + `BatchMode=yes`; WinRM uses the current session; keyring later only if Nick approves). 2026-12-22 local check from Linux: `install-on`/`update-on ASUS-TUF-Z790 --json` exit 1 with one clear WSMan message and change nothing; fake-transport tests pass. Live remote install/update needs a Windows manager PC or OpenSSH on Windows (see **Handoff for Nick**). |
| `[~]` | Tiny PC bus for other tools | Built on Linux and Windows; BuffDeck consumer pending. |
| `[~]` | Settings and Command Center look check | 2026-12-22 headless sway 1280x900 with temp HOME/daemon/phone enabled: Settings fits with new F1/opt-in text; Command Center shows on state and all header buttons fit after moving buttons below the title; phone dialog screenshot fits 430x660. Real Hyprland session visual check and human read still open. |

## Handoff for Nick (what is left on his PCs)

All work that needs no PC, phone or password is on branch
`feat/linux-installer` (not pushed). Do these steps in order and mark the
rows in `dist/TEST-RESULTS.md`. No credentials are stored anywhere: use the
existing SSH key or WinRM session only; keyring storage is a later option
for Nick to approve.

### 1. Windows PC `ASUS-TUF-Z790` `10.0.0.184`

1. Copy `dist/lan-mouse-windows-x86_64.zip` to Windows (file share or USB).
2. Unpack it and run `install-windows.cmd` (or `install-windows.ps1` in
   PowerShell). Allow the one UAC prompt so ports 4242/4243 are added; use
   `-NoFirewall` to skip firewall rules. The new build turns clipboard sync on
   by default; `lan-mouse.exe start` starts mouse, keyboard and clipboard
   sharing and leaves files, window handoff, messages and the phone page off.
   If the existing `%LOCALAPPDATA%\lan-mouse\config.toml` overrides
   `release_bind` with the old four keys, replace it with
   `release_bind = [ "KeyLeftCtrl", "KeyLeftShift", "KeyLeftMeta", "KeyLeftAlt", "KeyEsc" ]`
   and restart.
3. Check **Start Lan Mouse** is on the Desktop and Start Menu and starts mouse
   and clipboard sharing. Check nothing starts at login; check `lan-mouse.exe status`
   shows `Clipboard: on`, `Window handoff: OFF`, and connected to Linux on the right edge.
4. Tap **F1** once: Options must open. **Yes** toggles Game mode (header shows
   **Lock mouse: ON/OFF**), **No** turns on risky features (header shows
   **Risky features: ON/OFF**; Command Center turns them off), **Cancel** closes. If Lan Mouse is off, **Yes**
   starts it.
5. Hold **F1** and drag an allowed window to the facing edge while Transfer
   mode is on. Release F1 after the drag: Options must not open.
6. Confirm the installer asked for no password and stored no credentials.

### 2. Two-PC checks (Linux <-> Windows)

Run from the repo on Linux: `scripts/two-pc-check.sh`; on Windows:
`scripts/two-pc-check.ps1`. Then fill the human checklist in
`dist/TEST-RESULTS.md`: edge crossing both ways, keys/wheel/clicks, release
hotkey, no stuck key, text/image/file clipboard, file names and desktop
note, F1 + drag window (Transfer mode on), viewer type/click/scroll and
**Send back**, plain drag keeps the window, mid-session link drop and
reconnect, and no held key after drop. Row 22/23: run `install-on` and
`update-on` from a Windows PowerShell with WinRM, or from Linux after turning
on OpenSSH on Windows; from this Linux PC they stop with the clear WSMan
message.

### 3. Real phone over Wi-Fi

1. Allow TCP 8787 once: `sudo ufw allow 8787/tcp`, or in Command Center open
   **Phone page** and select **Allow port 8787** (one password prompt). The
   dialog must turn green: `Port 8787 is allowed.`
2. On the phone (same Wi-Fi, no guest isolation), scan the QR code or open
   the copied link and bookmark it.
3. Check the page loads (`Your desk`), the **Desk messages** feed shows
   existing notes, **Send prompt** opens/sends to the Omarchy default agent,
   and **Quick note to all PCs** shows in Command Center and on the Windows
   PC. Check a note from the Windows PC appears in the phone feed.

### 4. Third PC `PC3` `10.0.0.168` (right of Linux)

1. Turn PC3 on, join the same LAN, and check from Linux:
   `ping -c 1 10.0.0.168` and `lan-mouse discover --json` (must show PC3).
2. Install Lan Mouse on PC3: use the package in `dist/` and follow
   `dist/SETUP.md` -> **Add a 3rd PC on the right**, or, if PC3 has SSH or
   WinRM/OpenSSH open, run `lan-mouse install-on 10.0.0.168 --edge right --json`.
3. Check `lan-mouse handoff config` shows Windows on the left and PC3 on the
   right, then run the **Three-PC checklist** in `dist/TEST-RESULTS.md`.

### 5. Cold reboot on both PCs

1. Reboot Linux and log in. `systemctl --user is-active lan-mouse.service`
   must be `active`; `lan-mouse-handoff.service` must stay `inactive` (off
   until Transfer mode is on for this session).
2. Reboot Windows and sign in. Mouse sharing must stay off until you click
   **Start Lan Mouse**; no Run key, Startup folder or Task Scheduler entry.
3. Start Windows sharing, wait for the link, then check `lan-mouse status
   --json` shows the peer connected. Tap **F1** on both PCs: Options must open
   on both.
4. Confirm Transfer mode is still off after boot on both PCs, file/window
   drag does nothing while off, and with Transfer mode on the left/right
   handoff targets still match the edge map.
5. Mark rows 19/22/23 and FIN-08 in `dist/TEST-RESULTS.md`. Tag 1.0 only on
   Nick's go.

### 6. Fresh-PC installer check (optional, when a clean PC is free)

Run the Linux tar.gz (`scripts/package-linux.sh`) or Windows zip
(`scripts/package-windows.sh`) on a fresh PC with no repo or Cargo. Check the
installed app launches and the README/SETUP steps are clear.

## Release shape (user goal, 2026-12-17)

Lan Mouse ships as a one-click installer. Run it once on a PC: it finds the
network state and the devices on it. From that PC you can install Lan Mouse
on any PC next to you without touching that PC. After that, the PCs work as
one desk. Other apps can use the same link, e.g. BuffDeck can share windows
and send prompts from one PC to another.

What is built vs missing:

- Built (dev CLI + Linux UI): `discover --json` finds PCs and network state;
  `install-on` / `update-on` copy, pair and start Lan Mouse on a remote PC;
  Linux settings app has the **PCs on your network** card and a **Control
  center** card for devices, network and local commands; `lan-mouse center
  [--json]` prints the same local summary.
- Single package per OS for a fresh PC (no dev repo, no cargo): Linux
  `dist/lan-mouse-linux-x86_64.tar.gz` (`scripts/package-linux.sh` +
  `dist/install-linux.sh`) and Windows `dist/lan-mouse-windows-x86_64.zip`
  (`scripts/package-windows.sh` + `install-windows.ps1`/`.cmd`) are built
  2026-12-22. Fresh-PC runs on both OSes are pending (Nick).
- Still missing: a no-channel path for a fresh target PC (copy one line or one
  file, or an open admin channel); Windows settings app; keyring for admin
  credentials (decision: keep using existing SSH keys / WinRM session only for
  now; keyring is a later option for Nick to approve); signed builds and a 1.0
  tag (on user go). Discovery, install-on/update-on, the 3-PC cap, per-edge
  handoff targets, the desk map, and the tiny PC bus (`send` / `listen
  --json`) are built; live checks remain.

## Card 1 - Always on

| | Task | Notes |
|---|---|---|
| `[~]` | Auto-start on Linux only | Linux mouse service is enabled at graphical login (`graphical-session.target.wants`). Windows stays manual: no Run key, Startup folder or Task Scheduler entry. Live login/reboot check pending. |
| `[x]` | One-command repair | `lan-mouse handoff ensure` enables Linux login start, starts missing services, and refreshes the **Start Lan Mouse** launcher. On Windows it removes old login entries and starts the mouse daemon only. |
| `[~]` | Mouse daemon keeper | The Windows handoff watcher restarts the mouse daemon if port 4242 is down. Stuck-Ctrl fix 2026-12-18: Linux skips edge capture when the peer link is down or the left button/drop tab is active. New Windows build blocks edge capture while Ctrl, Shift, Alt or Win is held or the left button is down; it passes local key-up for keys pressed before capture (no held Ctrl), tells the daemon to release the peer on rescue hotkey `Ctrl+Shift+Alt+Win` or a full queue, auto-releases capture on link loss or no Ack (1.5 s), and releases all emulated keys on peer leave. Linux build `28fa720b...` installed 20:40 UTC. Windows exe `fc8bca7e...` sent 20:49 UTC as `lan-mouse-windows-x86_64.exe`; install and live check pending. |
| `[~]` | Reconnect handoff link | Source keeps the window hidden and accepts a reconnect for 30 s after a link drop. Viewer shows "Reconnecting..." and retries for 35 s. Linux fullscreen restore, stop-restore and stale headless cleanup fixed 2026-12-18; real drop check pending (FIN-07). |
| `[x]` | Visible status | Settings window opens in a simple view: one status card, a **Desk map** card (this PC in the middle, paired PCs on their edges with online/paused/offline state), a **Control center** card (device manager, network manager, command center), **PCs on your network**, one **Fix connection** button, and **Advanced** for fingerprints, devices, handoff settings and the task list. |

## Card 2 - Window handoff

| | Task | Notes |
|---|---|---|
| `[x]` | F1-drag sends window | Hold F1 and push an allowed window to the facing edge, or use `handoff send`. |
| `[x]` | Plain drag keeps window home | Drag an allowed window to the edge without F1; the window stays on this PC. A window is never sent by mistake. |
| `[x]` | Terminal and workflow windows | Allow list includes Freebuff, BuffDeck and common Linux and Windows terminal apps. A terminal can move both ways; type a command in the viewer and send it back. |
| `[~]` | Smooth two-way viewer | Linux viewer keeps one latest frame (no frame backlog), input bursts merge pointer moves, and reconnect tries reset after a long session. Linux source releases held keys on link loss. Windows viewer gets a Close button on a final link error. Live two-way terminal check pending. (FIN-06, FIN-07) |
| `[x]` | Viewer input | Keyboard, pointer, wheel and clicks work in the viewer. Keys release when focus leaves and when a viewer or link closes, so no key stays held. Linux viewer converts GTK keycodes to evdev keycodes correctly. |
| `[x]` | Send back | One click hides the viewer and restores size, place and focus. |
| `[x]` | Errors restore window | Any link or decode error gives the window back; no black frames, no loss. |
| `[x]` | Both ways | Linux to Windows and Windows to Linux, tested end to end. |

## Card 3 - Files and clipboard

| | Task | Notes |
|---|---|---|
| `[x]` | Clipboard share | Text, rich text, images and copied files work between the PCs. Files go over the TLS data link on TCP 4242. |
| `[~]` | Drag a file to the edge | Linux built 2026-12-18: hold the left mouse button near the facing edge to open the drop tab. The tab does not take focus or move during the drag; normal edge crossings and window drags do not open it. Capture is blocked while the left button is held or the drop tab is armed, so a drag cannot cross the edge by accident. Dropping sends with one progress card (name, size, percent, Cancel). Live: 40 MB send and 0/40/65/96/100% progress lines; real drag-to-edge check on both PCs pending. (FIN-04) |
| `[~]` | Drop files on a viewer | Linux GTK viewer accepts dropped files, sends them back to the source IP with `open: true`, opens them there and removes partial files on cancel. Built; two-PC check pending. (FIN-05) |
| `[x]` | Safe file names | Folders and files keep their names; spaces and non-English names are percent-encoded in file URIs. Existing names get ` (2)`. Linux shows a desktop note when files arrive. |

## Card 4 - Controls and polish

| | Task | Notes |
|---|---|---|
| `[~]` | One viewer look | Linux GTK and Windows viewer share the same dark header: app title, source PC, big Send back button, "Connecting", "Reconnecting" and error states. Linux viewer coalesces frames (max 200 updates per GTK tick, paints newest) and unsets fullscreen before moving, to avoid `Application Not Responding`. Linux screenshots taken 2026-12-18 (simple view, viewer Reconnecting, progress card); Windows viewer screenshot and human look check pending. (FIN-06) |
| `[x]` | One settings window | Simple view by default: connection state, other PC, one **Fix connection** button and clear handoff hint. Technical details and the Road to 1.0 cards sit under **Advanced**. |
| `[x]` | Where map and app bridge | The settings **Desk map** shows up to 3 paired PCs by edge and state (desktop map with `remove` in Advanced). `lan-mouse status` shows install paths, daemons and the PC edge map. `status --json` (schema 2), `note "text"`, `send` and `listen --json` let other apps read state and talk over the existing link. |
| `[ ]` | Pair with one code | Replaced by SETUP-01 and SETUP-04: discovery on UDP 4243 plus one-click pair in the manager. |
| `[~]` | English text in ASD-STE100 style | No logs or jargon in the main window. Simple view text shortened 2026-12-18; human read check pending. (FIN-06) |

## Card 5 - Testing and release

| | Task | Notes |
|---|---|---|
| `[x]` | Loopback and smoke test | Scripted check on Linux (14/14) plus a two-PC script for services, ports, link, config and peer (Windows 12/12). Linux handoff loopback passed 2 clean runs (Hello, JPEG frame, hidden focus, typed key reached the terminal, Send back restored the window). Human checks cover drag, type, click, scroll, Send back and reconnect. (FIN-02) |
| `[x]` | Release size | Windows exe stays 6-7 MB, no console window, no admin needed after the one-time firewall rules. |
| `[~]` | Installer and readme | Readme has screenshots, tap-F1 Options, opt-in switches and install steps. Linux one-click installer `dist/install-linux.sh` + `scripts/package-linux.sh` (check script 21/21 pass); Windows one-click installer `dist/install-windows.ps1` + `install-windows.cmd` + `scripts/package-windows.sh` built 2026-12-22 (`scripts/install-windows-check.sh` passes; PowerShell syntax parses). No credentials stored (`-NoFirewall` skips UAC). Fresh-PC runs on both OSes and human read check still open. (FIN-08, SETUP-08) |
| `[ ]` | Reboot test and 1.0 tag | Both directions pass the full list after a reboot on both PCs, then tag version 1.0. (FIN-08) |

## Card 6 - Finish and polish 1.0 (GATE - starts now, blocks cards 7-9)

Full detail in `SPEC-V2.md` section 1. One row per feature must pass on both
real PCs. No new feature work starts before this card is closed.

| | Task | Notes |
|---|---|---|
| `[~]` | FIN-01 Install current Windows build | Build `5a2f3469...` installed 2026-12-18 00:38 UTC; `status --json` prints schema 2 on Windows. New build `09b47cbe...` (7,361,024 bytes; Ctrl-gated handoff, stuck-Ctrl key-up fix, drag/modifier capture block, release-peer rescue, link/no-ack auto-release, `handoff update`, daemon build markers, stale-daemon auto-restart, duplicate Enter gate, deleted-binary fallback) built 21:34 UTC and sent 21:33:56 UTC as `lan-mouse-update-20261218-2134.exe` + `Install-Lan-Mouse-20261218-2134.cmd` in `Downloads\Lan Mouse\`. The `fc8bca7e...` exe sent 20:49 UTC was never loaded on Windows (daemon from 20:40:46 UTC stayed up). Install and live check pending. Earlier `457b5f04...` (rescue) and `6e4aca10...` (ctrl) are superseded. |
| `[x]` | FIN-02 Two-PC check scripts and results | `scripts/two-pc-check.sh` + `.ps1`; `dist/TEST-RESULTS.md` row per check. Linux script passes 14/14; Windows script passes 12/12. |
| `[x]` | FIN-03 Fix failures | Windows process check fixed (`lan-mouse.exe ... handoff` command line); script passed 12/12. Stuck-input incident 2026-12-18: Linux skips edge grab when link is down or left button/drop tab is active; Linux viewer coalesces frames. Stuck-Ctrl fix 2026-12-18: Windows hook passes key-up for keys pressed before capture, blocks edge capture while Ctrl or left button is held, rescue hotkey and full queue release the peer, capture auto-releases on link loss or no Ack, Windows emulation releases all held keys on leave. Recurrence 21:10 UTC: stale Windows daemon never restarted after the exe was replaced, and Linux services ran a replaced `(deleted)` binary (handoff viewer spawn failed). Added `current_exe()` deleted-binary fallback, Linux `handoff ensure` restart of deleted services, Windows `handoff update` with byte check and build markers, stale-daemon auto-restart, and `EnterGate` duplicate `Enter` guard with unit test. Loopback handoff test passed 2 clean runs. See `dist/TEST-RESULTS.md`. |
| `[~]` | FIN-04 File drag to the edge | Linux drop tab and progress card built; live 40 MB send at 84.9 MiB/s with progress lines; tab opens only while the left mouse button is held near the facing edge and does not take focus. Real drag-to-edge and Cancel click checks pending. |
| `[~]` | FIN-05 Drop files on a viewer | GTK viewer drop sends files back to source and opens them; no duplicate paths per drop; partial files removed on cancel. Built; two-PC check pending. |
| `[~]` | FIN-06 Viewer and settings look check | Linux screenshots taken 2026-12-18: simple view fits at default size, viewer Reconnecting state, borderless progress card. Settings now adds a **Desk map** card and multi-PC hints; 2026-12-22 Settings and Command Center headless look check passed (see P2 row); task list synced to ROADMAP.md. Windows viewer screenshot and human look check pending. |
| `[ ]` | FIN-07 Reconnect and held-key check | Link drop mid-viewer reconnects or restores; no stuck key. Capture now auto-releases on link loss or no Ack (1.5 s); link drop test pending. |
| `[ ]` | FIN-08 Reboot test and 1.0 tag | Full checklist after cold reboot on both PCs; tag on user go. |

## Card 7 - One-click setup and manager (after 1.0)

Full detail in `SPEC-V2.md` section 2. Manager lists PCs on the LAN (probe on
existing UDP 4243 + neighbor table) and sets up a chosen PC in one click: copy
binary, autostart, firewall, services, pair both ways, edge map. Fresh PC uses
SSH (Linux) or WinRM (Windows) over an existing admin channel. No credentials
are stored: SSH uses the current key/agent and WinRM uses the current
PowerShell session; keyring storage is a later option for Nick to approve.
No new LAN port.

| | Task | Notes |
|---|---|---|
| `[x]` | SETUP-01 Discovery probe and CLI | `lan-mouse discover --json`; `lm-discover-1` / `lm-here-1` on UDP 4243; neighbor-table IPs as not installed. Live check finds both PCs after Windows update. |
| `[x]` | SETUP-02 Public fingerprint in status JSON | `self_fingerprint` field; no secrets. Built and tested; live on Linux and Windows schema 2 status; `dist/status-sample.json` updated. |
| `[~]` | SETUP-03 Remote install transport | `install-on` / `update-on`: SSH adapter (Linux, key/agent only, `BatchMode=yes`), WinRM adapter (Windows, needs `pwsh` with WSMan); idempotent; no stored credentials (keyring later option). 2026-12-22 local Linux check of `install-on`/`update-on ASUS-TUF-Z790 --json`: exit 1 with clear WSMan message, no change. Built; fake-transport tests pass. Linux limit found 2026-12-18: pwsh 7.7.1 on Linux has no WSMan client, SSH 22 is closed on Windows, SMB 445 needs credentials; clear error added before a WinRM copy when WSMan is missing; real check needs a Windows manager PC or OpenSSH on Windows. |
| `[~]` | SETUP-04 One-click pair from manager | Both configs written, edge set, no fingerprint typed. Built into `install-on`; real two-PC check pending (blocked by SETUP-03 transport limit from Linux). |
| `[~]` | SETUP-05 Manager PCs view | Simple view lists PCs with state; one button Install / Update; Scan network. Built; UI look check pending. |
| `[~]` | SETUP-06 Firewall and autostart helper | Install writes systemd units / runs `handoff ensure`; adds missing 4242/4243 rules with `sudo -n` or prints one manual rule; Windows adds private-profile rules. Built; live check pending. |
| `[~]` | SETUP-07 One-click update | `update-on` pushes this build, restarts, reports result. Built; live check pending (blocked by SETUP-03 transport limit from Linux). |
| `[~]` | SETUP-08 Safety and docs | No secrets in reply/config; fake CLI tests; SETUP.md has the contract and BuffDeck hook. Decision 2026-12-22: do not store credentials anywhere; keep using the existing admin channel (SSH keys / WinRM session) only. Keyring storage is a later option for Nick to approve. 3-PC cap line in docs. |

## Card 8 - Third PC, 3 max (after card 7)

Full detail in `SPEC-V2.md` section 3. 3 PCs in total: self + 2 peers.
Planned desk: Windows `10.0.0.184` (left) - Linux `10.0.0.157` (middle) - PC3 `10.0.0.168` (right, i5-11400, RTX 3050).

| | Task | Notes |
|---|---|---|
| `[~]` | PC3-01 Cap at 3 PCs | Built: daemon and `cli add-client` refuse a 4th PC, `install-on` refuses a new 4th, config load warns and keeps 2; unit test passes. Live 4th-PC check pending. |
| `[~]` | PC3-02 Per-edge handoff target | Built: one target per edge (max 2) from client position, old `peer_ip`/`edge` defaults, watcher on all target edges, source name in offers, viewer any authorized peer, Send back to source; unit tests pass. Live check pending. |
| `[~]` | PC3-03 Three-way clipboard and files | Built: clipboard suppresses echo, copied files go to every linked PC once, received-file note names sender, note/message names sender. Unit tests pass; 3-PC live check pending. |
| `[x]` | PC3-04 Status schema 2 | Built: schema 2, `peers[]`, `peer`, `handoff.targets[]`, `self_fingerprint`; sample JSON and two-pc-check accept 1 and 2; unit test passes; live schema 2 on Linux and Windows. |
| `[~]` | PC3-05 Manager map for 3 PCs | Built in `lan-mouse-ui`: **Desk map** card puts this PC in the middle, paired PCs on their edges with online/paused/offline state, and simple hints for up to 3 PCs; remove stays in Advanced. Local temp 2-peer config check 2026-12-22 confirms left/right handoff targets and the 3-PC cap warning. Live 3-PC look and remove check pending (see **Handoff for Nick**). |
| `[ ]` | PC3-06 Three-PC real test | Full checklist in `dist/TEST-RESULTS.md` with PC3 `10.0.0.168` on the right; no synthetic input on Windows. PC3 still had no ping reply and was listed `unknown`, not installed on 2026-12-22; see **Handoff for Nick**. |

## Card 9 - Tiny PC bus (after card 8)

Full detail in `SPEC-V2.md` section 4. Go-like simple: one binary, two
commands, JSON lines, exit codes, no new port, no SDK.

```text
lan-mouse send --to <pc> --topic <name> [text]
lan-mouse listen --json [--topic <name>] [--once] [--timeout <sec>]
```

| | Task | Notes |
|---|---|---|
| `[x]` | BUS-01 Message frame | Built: `Header::Message { topic, text }`, 4096-byte limit on send and receive, existing TLS link, `note` shortcut; proto round-trip and bus tests pass; live Linux <-> Windows messages arrive with non-English text; 4097-byte send exits 4 and link stays up. |
| `[x]` | BUS-02 `send` and `listen --json` | Built: stream of message, link, file and handoff lines; `--topic`, `--once`, `--timeout`, SIGINT/SIGTERM/closed-stdin clean exit; live listener on Linux got Windows send and Windows listener got Linux send, both exit 0. |
| `[~]` | BUS-03 Peer targeting | Built: `--to` name, IP, client id or fingerprint; exit 3 with known PC list; no `--to` uses first linked peer. Live two-PC pass by name and IP; 3-PC check pending (PC3-06). |
| `[x]` | BUS-04 Short docs and 3 examples | Built: `dist/BUS.md` wire contract, limits, exit codes and Bash, Python and Go snippets (listener on receiving PC, sender on the other PC); INTEGRATION updated. Go 1.27.5 installed; Go snippets `go build` and `go vet` pass; Bash and Python syntax-checked; live two-PC listener/send passes both ways. |
| `[ ]` | BUS-05 BuffDeck consumer | BuffDeck reads `listen --json`; absent case stays quiet. |

## Card 10 - Control center (device manager, network manager, commands)

| | Task | Notes |
|---|---|---|
| `[x]` | CC-01 Control center | Device manager, network manager and command runner in Settings; no new service. Linux Settings adds a **Control center** card with three columns: **Device manager** (OS, kernel, CPU/load/temp, memory, GPU, disk use, USB devices, sensors), **Network manager** (IP, interface, gateway, DNS, Wi-Fi name/signal, interface list; **Copy IP**, **Scan PCs**, **Ping gateway**), **Command center** (quick **Status**, **Network**, **Disk**, **Services** buttons and a local command box with 15 s stop and **Copy output**), plus **Open Command Center**. Rust reads `/proc` and `/sys`; no new service, port or network traffic. CLI: `lan-mouse center [--json]`. Live look check passed 2026-12-18 22:15-22:20 UTC (screenshot `dist/screenshot-ui-simple-linux.png`); UI `41c44ed9...` rebuilt 22:26 UTC; Linux binary `0faa80b7...` adds the discovery gateway filter and phone discovery. Final totals: 10 command-center tests and 8 discover tests. |
| `[x]` | CC-02 Command Center app | `lan-mouse-command-center` is a small GTK4 window (908,080 bytes, SHA256 `6ae5127d...`) that lists this PC, paired PCs, other PCs and phones on the LAN in one list; `discover` leaves the router (default gateway) out. Each PC row has **Copy IP**, **Ping** and, when it applies, **Install**, **Update** or **Repair**; phone rows show **On Wi-Fi** with **Find**, **Copy IP** and **Ping** (see CC-04). Header buttons include **Game mode [F1]** (see CC-06); desk buttons: **Scan all**, **Ping all**, **Update all**, **Repair this PC** and **Phone page** (see CC-04); the **Desk messages** card sends one message to every linked PC and the phone page (see CC-05). The same window holds **This PC - device manager**, **Network manager** and **Command runner** (quick commands, local command box with 15 s stop, **Copy output**), refreshes every 2 s and scans the LAN every 20 s or on **Scan all**. It calls the existing `lan-mouse` commands and opens no port of its own; the daemon's phone page (CC-04) listens on TCP 8787. Open from the app launcher entry `lan-mouse-command-center.desktop`, from **Open Command Center** in Settings, or run `lan-mouse-command-center`. A second launch focuses the open window. 15 unit tests pass; `cargo fmt --check` clean; original live check 2026-12-18 22:50-23:05 UTC: window 1160x880 viewed (`dist/screenshot-command-center-linux.png`), **Ping all** ran (5 of 6 replied, phone included), **Update all** ran and reported the WinRM WSMan limit, note bus send exit 0, one window after a second launch. |
| `[x]` | CC-03 Phones and LAN devices | `lan-mouse discover` finds phones and other Wi-Fi devices with no app or setup on the phone: a quick UDP-triggered ARP sweep of the local /24, mDNS name lookup through Avahi when present, network-card maker lookup from the system OUI file, and a private-Wi-Fi-address check. The sweep, Lan Mouse probe, mDNS and ssh/WinRM/SMB checks run in parallel; installed `discover` takes about 0.6 s. Phone rows show name, OS (Android/iOS when known) and maker; the router stays hidden. 8 discover tests (4 new: neighbor parse, subnet/sweep, OUI line, phone/PC classification) and 10 command-center tests pass. Live: Android phone `10.0.0.149` `Android BJ6M01SD` found and shown; `.232` winrm/smb; `.168` LAN device; `lan-mouse` `0faa80b7...` (11,925,784 bytes). |
| `[x]` | CC-04 Phones first-class: Find and phone-to-PC prompts | **Find:** every phone row has a blue **Find** button that opens the phone's built-in finder page in the browser on this PC (Android -> `https://www.google.com/android/find`, iOS/iPadOS -> `https://www.icloud.com/find`). The phone must be online, signed in, and have Find My Device / Find My on. Lan Mouse has no app on the phone, so it cannot force a loud ring or read GPS by itself; the finder page plays the sound or shows the map. **Phone page:** the `lan-mouse` daemon serves a small dark mobile page at `http://<lan-ip>:8787/<token>/` (new LAN listener TCP 8787; token in `~/.config/lan-mouse/phone.toml`, mode 0600, 16 hex; fields `port`, `token`, optional `agent`). `lan-mouse phone [--json]` prints link, port and agent label. On the page, type a prompt and press **Send prompt**: it posts to `/<token>/send`, rate limit 8/min, max 2000 bytes, empty rejected, wrong token 404; success returns 303 to `?sent=1`. With `agent = ""` on Omarchy it runs `omarchy agent prompt <text>` (default agent, here `freebuff`); a custom `agent` is program + args with the prompt as the last arg; config reloads on each request. Command Center has a **Phone page** button: the dialog shows a QR code (`qrencode`), link, agent line, **Copy link**, **Open on this PC**, **Close**, and a yellow UFW hint `sudo ufw allow 8787/tcp` when UFW is on without a TCP rule. **Tests/builds:** 10 phone tests (new), 12 command-center tests and 8 discover tests pass; `cargo fmt --check` clean; `dist/lan-mouse-linux-x86_64` 11,978,072 bytes SHA256 `0b46a75a...`; `dist/lan-mouse-command-center` 871,832 bytes SHA256 `e13653c9...`; installed copies match; services active, peer connected. **Live:** TCP 8787 listening under the daemon; page GET 200, wrong token 404, favicon 204; POST with a temp agent script delivered Unicode text intact (`hello from phone 你好 & fix build`), empty and 2100-byte prompts 400, wrong-token POST 404; page restored to Omarchy default agent; screenshots viewed `dist/screenshot-phone-page-linux.png`, `dist/screenshot-command-center-linux.png` (Find and Phone page buttons), `dist/screenshot-phone-dialog-linux.png` (QR, link, firewall hint). **Not checked:** a real phone over Wi-Fi while UFW has no TCP 8787 rule (run `sudo ufw allow 8787/tcp` once; sudo needs a password), a real Omarchy agent launch, and live Find/browser, Copy link and Open on this PC clicks. Windows exe unchanged (`09b47cbe...`). |

| `[x]` | CC-05 Finished Command Center and desk message flow | **One flow for all devices:** the daemon appends every sent and received `note` to a mode-0600 feed `~/.local/share/lan-mouse/desk-messages.tsv` (last 100, 2 s dedupe for multi-PC sends). `lan-mouse messages [--json] [--limit N]` reads it. Command Center has a **Desk messages** card at the top: live feed (last 4, newest first, updated every 2 s), one input and **Send** (Enter sends) that sends to every linked PC (`send --to <pc> --topic note -- <text>`) and shows on the phone page too. **Phone page:** title **Your desk**, live **Desk messages** feed (JS polls `/<token>/feed.json` every 1.5 s), prompt box, and **Quick note to all PCs** form (`POST /<token>/note` -> 303 `?noted=1`; max 500 chars; sends to every online linked peer through the CLI). **Finishing touches:** **Allow port 8787** in the Phone page dialog runs `pkexec ufw allow 8787/tcp`, re-checks `/etc/ufw/user.rules` and shows green success; **Copy command** copies the sudo line; Network manager has a **Phone page** status row; **All devices** shows device count, scan age and `Scanning network...`; refresh every 2 s; status refreshes after each action; input clears on success; desktop entry comment updated. **Tests/builds:** 4 desk tests, 12 phone tests (2 new), 14 command-center tests (2 new) and 8 discover tests pass; `cargo fmt --check` clean; `dist/lan-mouse-linux-x86_64` 12,010,632 bytes SHA256 `ff3548df...`; `dist/lan-mouse-command-center` 904,968 bytes SHA256 `a8c0edfe...`; installed copies and desktop entry match. **Live:** phone page `POST /note` -> 303, note sent to linked PC, feed file mode 0600, `lan-mouse messages` showed it; prompt re-check with temp agent delivered `hello from phone :)`; Command Center keyboard send added `Desk feed test from Command Center` to feed; screenshots viewed: `dist/screenshot-command-center-linux.png` (Desk messages, 5 devices, Find, Phone page), `dist/screenshot-phone-page-linux.png` (feed, prompt, quick note), `dist/screenshot-phone-dialog-linux.png` (**Allow port 8787**, **Copy command**, QR, UFW hint). **Not checked:** clicking **Allow port 8787** live (needs the password prompt; UFW still has no TCP 8787 rule), incoming note from the Windows PC into the feed (receive hook uses the same tested helper; send side live), real phone over Wi-Fi. Windows exe unchanged (`09b47cbe...`). |

| `[x]` | CC-06 Game mode: lock the mouse to this PC | Current workflow labels are **Lock mouse: OFF/ON** and **Risky features: OFF/ON** (2026-12-23; turning risky features on asks in a warning dialog with Cancel as the default). The live check text below uses the old labels **Game mode: OFF/ON [F1]**. Click it or press **F1** in Command Center; **Tab** then **Return** also works. CLI `lan-mouse game [on|off|toggle|status] [--json]`. Daemon: temporary game mode (not saved); on releases any active capture, removes all edge barriers and refuses each incoming `Enter` with an immediate `Leave`; off restores the barriers. The PC link stays up; `status --json` schema 2 adds `game_mode`; Network manager shows a **Game mode** row. **Tests/builds:** 1 game test, 2 emulation tests, 1 status test and 15 command-center tests pass; `cargo fmt --check` clean; `dist/lan-mouse-linux-x86_64` 12,058,568 bytes SHA256 `c3f152b2...`; `dist/lan-mouse-command-center` 908,080 bytes SHA256 `6ae5127d...`; installed copies match. **Live:** CLI toggle/on/off/status correct; logs show removed 1 edge capture and restored 1 edge capture; Command Center at 1160x880 toggled on with **F1** (green button, activity line), off with **F1**, and on again with **Tab** + **Return**; while on, the Windows peer tried to enter several times and logs show `game mode: refusing control from 10.0.0.184:52649`, then the next Enter was accepted after off. Screenshots viewed: `dist/screenshot-game-mode-linux.png` (on) and `dist/screenshot-command-center-linux.png` (off). **Not checked:** a hand-moved physical mouse crossing the edge while toggling (logs confirm barrier removal and restore; incoming lock was exercised live), a global Hyprland key bind (use `lan-mouse game`; in-window F1 works), Windows rebuild (exe unchanged `09b47cbe...`), a real game session. |

## Milestones

- 0.9 handoff works both ways, services survive reboot (done).
- 0.92 reconnect, viewer polish, one settings window (built, needs a real mouse check).
- 0.95 file drag/drop, transfer progress: backend, viewer drop and Linux drag-edge progress card built; real drag-to-edge check pending (FIN-04, FIN-05).
- 1.0 finish and polish all three features, reboot test on both PCs, tag on user go (card 6).
- 1.1 one-click setup and manager (card 7, only after 1.0).
- 1.2 third PC, 3 max (card 8): core logic built and unit-tested; manager map built in UI; 3-PC live test pending PC3 `10.0.0.168`.
- 1.3 tiny PC bus for other tools (card 9): built on Linux and Windows (live both ways); Go snippet compile check passes; BuffDeck consumer pending.
- 1.4 control center (card 10): device manager, network manager and command runner in Linux Settings, `lan-mouse center`, and the Command Center app (`lan-mouse-command-center`, CC-02) for all PCs and phones together; live look check passed, Ping all (5 of 6, phone included) and Update all ran from the window; phones found with no setup on the phone (CC-03); phone first-class (CC-04): **Find** opens Google Find My Device / Apple Find My (phone online and signed in), token-protected phone page on TCP 8787 sends prompts to the Omarchy default agent, Command Center dialog shows QR and UFW hint; finished Command Center and desk message flow (CC-05): shared feed across PCs and phone page, `lan-mouse messages`, phone quick notes, live phone feed, **Allow port 8787** with `pkexec`, scan status and 2 s refresh; 4 desk, 12 phone, 8 discover and 14 command-center tests pass; UFW rule `sudo ufw allow 8787/tcp` still needed (or select **Allow port 8787** in the Phone page dialog) before a real phone can connect.
- Installer (2026-12-22): Linux one-click package built (`dist/install-linux.sh`, `scripts/package-linux.sh`, check script `scripts/install-linux-check.sh` 21/21 pass); fresh-PC and Windows installer pending.
- 1.5 game mode (CC-06): one-click / F1 lock to this PC, `lan-mouse game` CLI, incoming control refused while on; 1 game, 2 emulation, 1 status and 15 command-center tests pass; live F1/button and Windows Enter refusal verified; Windows rebuild and optional global key bind pending.
