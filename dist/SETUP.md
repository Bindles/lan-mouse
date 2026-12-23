# Lan Mouse setup (Linux + Windows)

Built from `lan-mouse` branch `work` (upstream PR #580 plus a local fix so
deleting the last client clears it from `config.toml`).

## One-click Linux installer (2026-12-22)

Build the package from the repo root:

```sh
scripts/package-linux.sh
```

This writes `dist/lan-mouse-linux-x86_64.tar.gz` with the release binaries and
`install-linux.sh`. On the Linux PC, unpack it and run `./install-linux.sh`.
The installer copies `lan-mouse`, `lan-mouse-ui` and `lan-mouse-command-center`
to `~/.local/bin`, writes the two desktop entries and the systemd user units,
enables `lan-mouse.service` at graphical login (the handoff unit stays off),
and runs `lan-mouse start` (mouse, keyboard and clipboard sharing; files, handoff, messages and phone stay off). If UFW is active it adds only the missing
4242/4243 rules with `sudo -n`; it never asks for a password. Use
`--no-start` to write files only. It needs no repo and no Cargo. The check
script `scripts/install-linux-check.sh` covers the install and package path in
a temp home. The Windows installer is the other half of the package:
`dist/lan-mouse-windows-x86_64.zip` holds `install-windows.cmd` and
`install-windows.ps1`.

## Files

- `lan-mouse-linux-x86_64` - daemon + CLI + GTK window, installed at
  `~/.local/bin/lan-mouse`.
- `lan-mouse-ui` - GPUI settings app with tray icon, installed at
  `~/.local/bin/lan-mouse-ui`.
- `lan-mouse-windows-x86_64.exe` - Windows daemon + CLI. One small file, no
  PowerToys, no GTK, no installer. It does not include the GPUI app yet.
  `lan-mouse.exe handoff update` copies this file to both `lan-mouse.exe`
  and `lan-mouse-handoff.exe` in `C:\Apps\Lan Mouse` and starts basic mouse
  sharing (window handoff stays off).
- `lan-mouse-ui.desktop` - launcher entry ("Lan Mouse Settings").
- `config.example.toml` - Linux config template.

## What works (Linux side tested here)

- Bidirectional mouse/keyboard sharing design: each machine can add the other
  as a client. Lan Mouse selects the `wlroots` emulation backend (virtual
  pointer + virtual keyboard) and the `input-capture-portal` (libei) capture
  backend on Hyprland 0.57.
- Encrypted transport (DTLS) with certificate authorization.
- Clipboard sharing: text, rich text and images.
- File sharing by clipboard: copy files or folders in the file manager on one
  machine, paste them on the other. Received files go to `download_dir`
  (`Downloads\Lan Mouse` by default) with conflict-free names. Names with
  spaces and non-English letters work. Linux shows a desktop note when files
  arrive and names the sender. Copy of one batch cancels an older batch still
  in flight. With 3 PCs, copied files go to every linked PC once.
- Release hotkey: press all five keys together, `Left Ctrl + Left Shift + Left Super + Left Alt + Esc`, on Linux to lock the mouse back to the local screen. On Windows press `Left Ctrl + Left Shift + Left Alt + Left Win + Esc` to release Windows input capture; this also tells the other PC to release keys and capture. In `config.toml` on both PCs set `release_bind = [ "KeyLeftCtrl", "KeyLeftShift", "KeyLeftMeta", "KeyLeftAlt", "KeyEsc" ]`. Five keys together cannot fire while playing a game that uses WASD. If Windows input is stuck, tap Left Ctrl twice while control is on Windows to clear a local Ctrl, or press `Ctrl + Alt + Del` (Lan Mouse cannot block it), open Task Manager, and end `lan-mouse.exe` and `lan-mouse-handoff.exe`.
- Desk map: the simple view shows this PC in the middle and each paired PC on its edge (left, right, top, bottom) with online, paused or offline state. The same edge works for mouse, Ctrl-drag window handoff and file drag. Up to 3 PCs total (this PC plus 2 peers).
- Linux mouse, keyboard and clipboard sharing start at graphical login and restart after a crash (`Restart=on-failure`). Clipboard sync is always on in basic mode and needs no confirmation. **Start Lan Mouse** or `lan-mouse start` resets to basics: starts clipboard sharing, clears Transfer mode, stops window handoff and restarts mouse sharing. Windows does not start at login: click **Start Lan Mouse** after you sign in. Transfer mode (files, messages, phone and window handoff) and handoff stay off until you tap F1 and turn them on in Options.
- GPUI settings window + tray icon: shows the local fingerprint, port,
  capture/emulation state, authorized devices, permission requests, screen
  clients (activate/deactivate, rotate position, remove), and add-client
  input. Verified on Hyprland: window maps, daemon connects, client add/remove
  updates live. A Hyprland rule in `~/.config/hypr/looknfeel.lua` floats the
  settings window at 900x760.

## 1.0 work in this build

- Reconnect: if the handoff link drops, the source keeps the window hidden and
  waits 30 s for the viewer. The viewer shows "Connection lost. Reconnecting..."
  and tries again for 35 s. If no link returns, the source restores the window.
- Viewer look: dark header with the app title, source PC name, large **Send
  back** button, and clear Connecting, Reconnecting and error states.
- Settings window: simple view by default. One status card shows the other PC
  and the handoff hint, with one **Fix connection** button. **Advanced** opens
  the fingerprint, screens, authorized devices, handoff settings and the **Road
  to 1.0** card list.
- Handoff keys: the Linux viewer sends the right evdev keycodes now (GTK adds
  8 to hardware keycodes), and both viewers release held keys when focus
  leaves, on Send back, or when the link closes.
- Task list file: `dist/ROADMAP.md` uses the same card layout.
- Stuck-input fallback: Linux does not grab the pointer at an edge when the peer link is down, or while the left mouse button is held or the drop tab is armed. Windows does not start capture while Ctrl, Shift, Alt, Win or the left mouse button is held; it passes local key-up for keys pressed before capture (so Ctrl cannot stay held), sends key-up and Leave to the other PC when the `Ctrl+Shift+Alt+Win` rescue hotkey or a full input queue releases capture, releases capture on link loss or no Ack (1.5 s), and releases all emulated keys when a peer leaves. The Linux viewer coalesces frames and unsets fullscreen before moving, so it does not freeze with `Application Not Responding`.

## What is not in this build yet

- File drag to the edge (FIN-04) is built on Linux and needs a real two-PC
  check. Hold the left mouse button near the edge that faces the other PC;
  the drop tab opens at the edge and does not take focus. Drop files or
  folders on it. A progress card shows the name, size, percent and **Cancel**.
  File drop on a handed-off window is built (FIN-05); real check pending.
- One-code pairing and automatic firewall rules.
- Windows tray/settings app (Windows has the handoff viewer and CLI only).
- Keyboard layout translation when the two machines use different layouts.
- Windows build has no tray/GPUI app and no installer yet: it is CLI/daemon
  only, with manual firewall rule and pairing below.
- Linux UI tray menu: "Open Settings" only activates the app (GPUI's activate
  is a no-op on Linux, so the window stays where it is). "Save Config" and
  "Quit" work. The Settings window does not start at login. On Linux only the
  mouse sharing service starts at login; on Windows you start Lan Mouse by hand.

## Pairing

Linux fingerprint (this machine, put this into the Windows config):

```
e0:13:a1:f3:19:d3:2a:ea:89:ca:f7:b5:0e:96:19:e1:8c:65:c1:b2:4d:7b:a6:d4:2e:7a:30:c3:6c:42:1d:14
```

Linux IP: `10.0.0.157` (Wi-Fi `wlp4s0`). Hostname:
`bindles-alienware-aurorar13`.

### Linux firewall

UFW is active on this machine. Allow the port once:

```sh
sudo ufw allow 4242/tcp
sudo ufw allow 4242/udp
```

### Windows steps

1. Copy `lan-mouse-windows-x86_64.exe` to the Windows PC, for example
   `C:\Apps\Lan Mouse\lan-mouse.exe`. If Windows shows an `Allow Lan Mouse`
   firewall prompt, click **Allow** (or press Enter / Alt+Y). If the prompt
   cannot be clicked, press `Ctrl+Alt+Del`, open Task Manager, end
   `lan-mouse.exe`, then start the new build and allow it.
2. Run `lan-mouse.exe daemon` in a terminal (keep it open for now). It creates
   `%LOCALAPPDATA%\lan-mouse\config.toml` and `lan-mouse.pem`.
3. Read the Windows certificate fingerprint in PowerShell:

```powershell
$cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2("$env:LOCALAPPDATA\lan-mouse\lan-mouse.pem")
[System.BitConverter]::ToString((New-Object System.Security.Cryptography.SHA256Managed).ComputeHash($cert.RawData)).Replace("-",":").ToLower()
```

4. Allow inbound ports once (Administrator PowerShell):

```powershell
netsh advfirewall firewall add rule name="Lan Mouse UDP" dir=in action=allow protocol=UDP localport=4242 profile=private,domain
netsh advfirewall firewall add rule name="Lan Mouse TCP" dir=in action=allow protocol=TCP localport=4242 profile=private,domain
```

5. In a second terminal on Windows, pair with Linux. `position` says where the
   OTHER screen sits relative to this machine. Example: Windows is left of
   Linux, so Linux is to its right:

```powershell
lan-mouse.exe cli authorize-key "Linux" e0:13:a1:f3:19:d3:2a:ea:89:ca:f7:b5:0e:96:19:e1:8c:65:c1:b2:4d:7b:a6:d4:2e:7a:30:c3:6c:42:1d:14
lan-mouse.exe cli add-client --hostname bindles-alienware-aurorar13 --ips 10.0.0.157 --port 4242
lan-mouse.exe cli list
lan-mouse.exe cli set-position <ID> right
lan-mouse.exe cli activate <ID>
lan-mouse.exe cli save-config
```

### One-click Windows installer (2026-12-22)

Build the zip from the repo root:

```sh
scripts/package-windows.sh
```

This writes `dist/lan-mouse-windows-x86_64.zip` with the new exe,
`install-windows.ps1` and `install-windows.cmd`. On the Windows PC, unpack it
and double-click `install-windows.cmd` (or run the `.ps1` in PowerShell). It
runs `handoff update`, copies the exe to `C:\Apps\Lan Mouse\lan-mouse.exe` and
`lan-mouse-handoff.exe`, starts mouse sharing, refreshes the **Start Lan Mouse**
shortcuts (Desktop and Start Menu), and adds only missing firewall rules for
4242/4243 with one UAC prompt (`-NoFirewall` skips this). Nothing starts at
login. It does not ask for or store credentials; pairing and remote install
use the current SSH key or WinRM session only. Keyring storage is a later
option for the user to approve. The check script
`scripts/install-windows-check.sh` parses the PowerShell and checks the zip in
a temp folder. The live run on Windows is pending.

### Update Windows to a new build

1. Send the new `lan-mouse-windows-x86_64.exe` to Windows with clipboard file
   share. Give it a new file name so old downloads do not collide.
2. On Windows, open `%USERPROFILE%\Downloads\Lan Mouse` and run the new exe:

```powershell
& "$env:USERPROFILE\Downloads\Lan Mouse\lan-mouse-update-20261218-2134.exe" handoff update
```

Or make a small `.cmd` file next to it and double-click it:

```bat
@echo off
"%~dp0lan-mouse-update-20261218-2134.exe" handoff update
pause
```

`handoff update` stops the old Lan Mouse processes, copies the new exe to
`C:\Apps\Lan Mouse\lan-mouse.exe` and `C:\Apps\Lan Mouse\lan-mouse-handoff.exe`,
checks the bytes, clears old build markers, starts the new daemons and waits
for TCP 4242, UDP 4243 and build markers that match the new exe. It prints
`installed new Lan Mouse build in C:\Apps\Lan Mouse` on success.

Each daemon writes a build marker next to the config. `handoff ensure` and
the Windows handoff watcher compare the marker with the exe on disk and
restart a stale daemon by themselves. On Linux, `lan-mouse handoff ensure`
restarts the user services if the exe was replaced while they were running
(`/proc/<pid>/exe` ends in ` (deleted)`).

### Linux pairing with Windows

When you have the Windows fingerprint and IP:

```sh
lan-mouse cli authorize-key "Windows PC" <WINDOWS-FINGERPRINT>
lan-mouse cli add-client --hostname <WINDOWS-HOST> --ips <WINDOWS-IP> --port 4242
lan-mouse cli list
lan-mouse cli set-position <ID> left
lan-mouse cli activate <ID>
lan-mouse cli save-config
```

You can also do the Linux side in the "Lan Mouse Settings" window: paste the
Windows fingerprint into "Authorized devices" and enter the Windows host/IP in
"Screens" (set the position button first). Any new device that tries to connect
appears under "Permission requests" with an Authorize button.

### Windows start (manual)

Windows does not start Lan Mouse at login. Click **Start Lan Mouse** on the
Desktop or in the Start Menu after you sign in. Do not add a Startup folder
shortcut or a Task Scheduler task. Set `download_dir` in
`%LOCALAPPDATA%\lan-mouse\config.toml` to the folder for received files.

## Window handoff (Linux + Windows)

Turn extras on first (tap **F1**, turn on Transfer mode in Options and confirm **Turn on window handoff**, or run `lan-mouse extras on --confirm`). Then hold **F1**, drag an allowed window (for example Freebuff) and push
it to the screen edge that faces the other PC. Lan Mouse checks that the other
PC answers before it moves the window, and opens it in a viewer there. Type,
click and scroll in the viewer. Click **Send back** to close the viewer and
restore the window with its size, position and focus. If the viewer does not
connect within 15 s, the window stays on this PC.

Drag a window to the edge **without F1** to keep it on this PC (for example to
dock it on your own screen). A plain drag never sends a window. Windows never
sends a dragged window automatically; use `handoff send --window` or
`--address` on Windows when you mean it. `handoff send` without a window
selector is refused.

### Send files

The desk map shows which edge leads to each PC. Hold the left mouse button near that edge to open the drop tab.

1. Start a drag in a file manager on Linux.
2. Move the pointer toward the edge that faces the other PC. Keep the left
   mouse button held. The drop tab opens when the pointer is near the edge.
3. Drop the files or folders on the tab.
4. One progress card shows the name, size, percent and a **Cancel** button.
   The card hides 4 seconds after the transfer ends.

Normal pointer movement over the edge does not open the drop tab. Window
handoff drags do not open it either.

## Add a 3rd PC on the right

Desk chain for this setup:

```text
Windows ASUS-TUF-Z790  10.0.0.184  (left)
Linux this PC          10.0.0.157  (middle)
PC3  i5-11400 / 3050   10.0.0.168  (right)
```

Windows and PC3 talk through Linux; Linux has one client on the left
(Windows) and one on the right (PC3). Lan Mouse allows 3 PCs total (this PC
plus 2 peers). A 4th PC is refused with one clear line. Handoff picks one
target per edge from the client position, so F1-drag to the left edge sends
to Windows and F1-drag to the right edge sends to PC3 (extras must be on).
Copied files go to every linked PC once when extras are on. Received-file notes
name the sender.

Before you start, turn PC3 on and connect it to the same LAN. Check that Linux
can reach it (`ping 10.0.0.168`). It must run Lan Mouse and allow TCP+UDP 4242
and 4243 in its firewall. On a fresh Omarchy/Arch PC, install the runtime
packages first:

```sh
sudo pacman -S --needed gtk4 libadwaita libx11 libxtst libxi grim wl-clipboard \
  libnotify xdg-utils xdg-desktop-portal-hyprland
```

Copy `dist/lan-mouse-linux-x86_64` to PC3 as `~/.local/bin/lan-mouse` (or
copy `dist/lan-mouse-windows-x86_64.exe` if PC3 is Windows, and follow the
Windows steps above). Then pair both sides:

1. On PC3, read the new fingerprint (`lan-mouse status --json` for
   `self_fingerprint`, or the Windows `lan-mouse.pem` command above), then
   authorize Linux and add Linux as a client on the left:

```sh
lan-mouse cli authorize-key "Linux" e0:13:a1:f3:19:d3:2a:ea:89:ca:f7:b5:0e:96:19:e1:8c:65:c1:b2:4d:7b:a6:d4:2e:7a:30:c3:6c:42:1d:14
lan-mouse cli add-client --hostname bindles-alienware-aurorar13 --ips 10.0.0.157 --port 4242
lan-mouse cli list
lan-mouse cli set-position <PC3-client-id-of-Linux> left
lan-mouse cli activate <PC3-client-id-of-Linux>
lan-mouse cli save-config
```

2. On Linux, authorize PC3 and add PC3 on the right:

```sh
lan-mouse cli authorize-key "PC3" <PC3-fingerprint>
lan-mouse cli add-client --hostname <PC3-hostname> --ips 10.0.0.168 --port 4242
lan-mouse cli list
lan-mouse cli set-position <Linux-client-id-of-PC3> right
lan-mouse cli activate <Linux-client-id-of-PC3>
lan-mouse cli save-config
```

3. Check both ends:

```sh
lan-mouse handoff config          # targets: 10.0.0.184 left AND 10.0.0.168 right
lan-mouse status --json           # peers[] has Windows left and PC3 right
lan-mouse start                    # restart basic mouse sharing; stop handoff
```

Pairing Windows stays as before (Linux sits to the right of Windows). The
Windows PC does not need a client entry for PC3: its mouse, files and handoff
go through Linux. Run the three-PC checklist in `dist/TEST-RESULTS.md` after
pairing. If PC3 has SSH (Linux) or WinRM/OpenSSH (Windows) open, one command
can do the copy, firewall, services, pairing and right edge:

```sh
lan-mouse install-on 10.0.0.168 --edge right --json
```

Otherwise use the manual steps above. PC3 `10.0.0.168` had no ping reply and
`lan-mouse discover --json` listed it as `unknown`, `installed: false` on
2026-12-22; the live config still has only Windows, so these steps are ready
for when PC3 is online.

### Files

- `lan-mouse-linux-x86_64` -> `~/.local/bin/lan-mouse`
- `lan-mouse-windows-x86_64.exe` -> `C:\Apps\Lan Mouse\lan-mouse-handoff.exe`
- Keep the old mouse daemon next to it as `C:\Apps\Lan Mouse\lan-mouse.exe`.

### Linux

`lan-mouse.service` is enabled for the graphical login session, so mouse,
keyboard and clipboard sharing start at login. `lan-mouse-handoff.service` stays
disabled and starts only while Transfer mode is on for this session. Clipboard
sync is always on and old `config.toml` false values are ignored. File transfer,
window handoff, messages, phone page, Transfer mode and Game mode are all off by
default; old `config.toml` true values are ignored.
The mouse unit uses `Restart=on-failure` and `RestartSec=2`, so a crash or
dropped link recovers by itself. It shuts itself off after 5 minutes with no
other PC connected (`idle_shutdown_minutes = 5`; `0` = never). The
`lan-mouse-wake.timer` runs `lan-mouse wake` every 30 s: when the mouse service
is stopped, it pings the configured peer PCs and starts it again as soon as
one answers, so Lan Mouse stays off while the other PC is off. The handoff
unit stays `Restart=no` and is never enabled at login.

- `lan-mouse.service`: mouse and keyboard sharing (starts at login).
- `lan-mouse-wake.timer`: starts the mouse service again when the other PC is on.
- `lan-mouse-handoff.service`: handoff receiver and edge watcher (not enabled; only while Transfer mode is on).

You can start or repair basic mouse, keyboard and clipboard sharing at any
time by clicking **Start Lan Mouse** in the app launcher, or with `lan-mouse start`. It starts clipboard sharing, clears Transfer
mode, stops window handoff, refreshes the launcher and keeps login start
enabled. Tap F1 and confirm **Turn on window handoff** in Options (or run `lan-mouse extras on --confirm`) to turn on Transfer mode in
Options for files, messages, phone page and window handoff; that starts the handoff service too. Tap F1 to open Options, where
you can turn Game mode and Transfer mode on or off and change drag process
settings.

```sh
lan-mouse start
lan-mouse status   # first line: Connection: CONNECTED or NOT CONNECTED
```

Firewall: allow TCP+UDP 4242 and 4243 once with `ufw`.

### Windows

Allow inbound TCP+UDP 4242 and 4243 once (Administrator PowerShell):

```powershell
netsh advfirewall firewall add rule name="Lan Mouse UDP" dir=in action=allow protocol=UDP localport=4242 profile=private,domain
netsh advfirewall firewall add rule name="Lan Mouse TCP" dir=in action=allow protocol=TCP localport=4242 profile=private,domain
netsh advfirewall firewall add rule name="Lan Mouse Handoff UDP" dir=in action=allow protocol=UDP localport=4243 profile=private,domain
netsh advfirewall firewall add rule name="Lan Mouse Handoff TCP" dir=in action=allow protocol=TCP localport=4243 profile=private,domain
```

Start or repair basic mouse sharing with one command:

```powershell
& 'C:\Apps\Lan Mouse\lan-mouse.exe' start
```

`start` clears Transfer mode and stale markers, stops `lan-mouse-handoff.exe`
(window handoff off, so no Windows screen capture, yellow border or hidden
windows), removes any old login autostart entry, restarts a fresh mouse daemon
only, and creates a **Start Lan Mouse** shortcut on the Desktop and in the
Start Menu (Programs). Click it to start mouse and keyboard sharing without a
console window. Windows never starts at login: click **Start Lan Mouse** after
a reboot. The Run key and the Startup folder stay empty. If you turned on the
Windows scheduled task from an older build, remove it. The installer and
`start` also stop any old `lan-mouse-handoff.exe` and force extras off even if
an old config enabled them. `handoff ensure` still
exists for Transfer mode; do not use it for basic mouse sharing.

After updating from an older build, run the downloaded new exe once so it
copies itself, restarts the daemons with F1 support, and creates the shortcut:

```powershell
& "$HOME\Downloads\lan-mouse-windows-x86_64.exe" handoff update
```

The shortcut calls `C:\Apps\Lan Mouse\lan-mouse.exe start` through
`Start Lan Mouse.vbs` in the same folder. If you want a manual launcher, that
script is the same file.

### Config

`~/.config/lan-mouse/handoff.toml` on Linux and
`%LOCALAPPDATA%\lan-mouse\handoff.toml` on Windows:

```toml
allow = [
    "codebuff-freebuff-desktop", "org.omarchy.freebuff", "freebuff", "*freebuff*.exe", "freebuff.exe", "buffdeck",
    "foot", "alacritty", "kitty", "wezterm", "ghostty", "konsole", "xterm",
    "windowsterminal.exe", "openconsole.exe", "conhost.exe", "cmd.exe", "powershell.exe", "pwsh.exe",
]
offer_port = 4243
jpeg_quality = 82
max_fps = 20
```

`peer_ip` and `edge` can be set here, or left empty to use the paired Lan Mouse
client IP and screen position. The default list allows Freebuff, BuffDeck and
common Linux and Windows terminal apps, so a terminal or workflow window can
move both ways. Add other process or window-class names to `allow` when needed.

### Commands

```text
lan-mouse status
lan-mouse status --json
lan-mouse note "Lunch is ready"
lan-mouse handoff list
lan-mouse handoff send --window Freebuff --peer 10.0.0.157
lan-mouse handoff daemon
lan-mouse start
lan-mouse handoff ensure          # only for Transfer mode / window handoff
lan-mouse handoff config
```

### Status map and the small app bridge

- `lan-mouse status` prints a short page: `Connection: CONNECTED` or
  `Connection: NOT CONNECTED`, mouse sharing state, Extras, the PC map with
  live active/connected state, clipboard/files/game mode, and the exe/config
  paths. `Connection: NOT CONNECTED` tells you the next command to run.
- `lan-mouse status --json` prints the same as JSON with `schema: 2` for other
  apps: `peers[]` (up to 3 PCs with name, IP, edge, active, connected, port),
  `peer` (first active/connected for old readers), `handoff.targets[]` (one
  target per edge) and `self_fingerprint`. It has no secrets, needs no running
  daemon, exits 0 and answers under 1 s. BuffDeck reads schema 1 and 2.
- `lan-mouse note "text"` shows a short note on the linked PC (desktop
  notification on Linux, message box on Windows). It goes over the existing
  encrypted data link on TCP 4242. No new port, no command runs on the other
  PC.
- Event stream and PC bus: `lan-mouse listen --json [--topic <name>] [--once]
  [--timeout <sec>]` prints one JSON line per message, link, file or handoff
  event. `lan-mouse send --to <pc> --topic <name> [text]` sends text (max 4096
  bytes) to one linked PC over the same TLS data link. No new port. See
  `dist/BUS.md` for the wire contract, exit codes and Bash, Python and Go
  examples. Update both PCs to this build before sending messages: an old
  build drops the link on the new message frame.

## Control center (device manager, network manager, command center)

Open `lan-mouse-ui` (Settings). In the simple view, the **Control center**
card has three parts and refreshes every 3 seconds:

- **Device manager:** OS and kernel, uptime, CPU model, load and temp,
  memory use, GPU, mounted disks with use bars, USB devices and sensors.
- **Network manager:** this PC IP and interface, gateway, DNS, Wi-Fi name and
  signal, interface list with state, IP and MAC. Buttons: **Copy IP**,
  **Scan PCs**, **Ping gateway**.
- **Command center:** quick buttons **Status**, **Network**, **Disk**,
  **Services**, plus a command box and **Run**. Commands run on this PC only
  as your user. A command stops after 15 seconds. **Copy output** copies the
  text box.

Same data in the terminal:

```sh
lan-mouse center
lan-mouse center --json
```

### Command Center app (all PCs and phones)

The header puts the title on top and the status pill and buttons (pill,
**Lock mouse**, **Risky features**, **Keys [Super+F1]**, **Refresh**, **Start
Lan Mouse**, **Open Settings**) in a row below, so the buttons fit at
1160-1280 px without clipping.

The **Risky features: OFF** header button is the explicit switch for
drag-and-drop files, drag-and-drop windows, desk messages and remote prompts,
and the phone page. Click it to open a warning dialog; click **Turn on risky
features** to turn them on (Cancel is the default). While on, it reads **Risky
features: ON** and one click turns them off. Mouse, keyboard and clipboard
sharing always work while it is off.

Open **Lan Mouse Command Center** from the app launcher, select **Open
Command Center** in Settings, or run:

```sh
lan-mouse-command-center
```

It lists this PC, paired PCs, other PCs and phones on the LAN in one list.
Each PC row can have **Copy IP**, **Ping** and one of **Install**, **Update**
or **Repair**. Phones and other Wi-Fi devices need no app or setup: keep the
phone on the same Wi-Fi and select **Scan all**, or wait for the next 20 s
scan. A phone row shows **On Wi-Fi**, the mDNS name when the phone shares
one (for example `Android BJ6M01SD`), Android or iOS when known, maker when
known, and the IP, with **Find**, **Copy IP** and **Ping**. **Update all**
skips phones and **Ping all** includes them. The desk buttons run **Scan
all**, **Ping all**, **Update all**, **Repair this PC** and **Phone page**.
The **Desk messages** card at the top sends one message to every linked PC
and the phone page (see below). The header has **Lock mouse**, **Risky
features** and **Keys [Super+F1]** buttons. The Risky features button asks for
confirmation before turning extras on. Tap F1 in the window to open Options
(game mode, transfer mode, drag process settings); the Lock mouse button
toggles its switch directly (see below).
**All devices**
shows the device count and scan age. The window shows
**This PC - device manager**, **Network manager** and a **Command runner**
with quick buttons, a local command box (stops after 15 s) and **Copy
output**. It refreshes every 2 s and scans the LAN every 20 s. It calls the
existing `lan-mouse` commands. A second launch focuses the open window. The
app runs on Linux. Screenshots:
`dist/screenshot-command-center-linux.png`,
`dist/screenshot-game-mode-linux.png`,
`dist/screenshot-phone-dialog-linux.png`,
`dist/screenshot-phone-page-linux.png` and
`dist/screenshot-ui-simple-linux.png`.

It reads `/proc` and `/sys` in Rust. The Windows CLI target builds with a
small host summary; the full view is in the Linux settings app. Discovery
opens no listening port: it sends only a short local sweep, mDNS queries and
the existing Lan Mouse probe on your own network, and takes about 0.6 s. The
phone page (below) runs in the `lan-mouse` daemon and listens on TCP 8787.

### Find a phone and send prompts from it (CC-04)

**Find a phone:** select **Find** on a phone row. It opens the phone maker's
finder page in the browser on this PC: Google Find My Device
(`https://www.google.com/android/find`) for Android, or Apple Find My
(`https://www.icloud.com/find`) for iPhone/iPad. Sign in once. Use the
finder page to play a loud sound on the phone or see its map location. The
phone must be on and online and signed in to its account, with Find My
Device / Find My turned on. Lan Mouse has no app on the phone, so it cannot
force a ring or read GPS by itself.

**Phone page:** select **Phone page** in Command Center. A dialog shows a
QR code, the page link, the agent that gets prompts and, when needed, a
firewall hint. Scan the QR code with the phone camera, or copy the link and
open it on the phone on the same Wi-Fi. Bookmark it once. The page shows the
live **Desk messages** feed, a prompt box and a quick note box. Type a prompt
and press **Send prompt**; a short **Prompt sent to the agent.** message
confirms it. In the terminal you can also run:

```sh
lan-mouse phone
lan-mouse phone --json
```

The page needs TCP port 8787 on this PC. This is a new LAN listener in the
daemon (it replaces the earlier "no new port" rule for this one feature). If
UFW is on and has no rule for 8787, the dialog shows:

```sh
sudo ufw allow 8787/tcp
```

Run it once, or select **Allow port 8787** in the dialog (it asks for your
password with a system prompt and adds the rule). **Copy command** copies
the line above. The phone also needs to be on the same Wi-Fi and able to
reach this PC (guest Wi-Fi or client isolation blocks it).

**Config and agent:** Lan Mouse creates `~/.config/lan-mouse/phone.toml`
(mode 0600) on first start:

```toml
port = 8787
token = "0123456789abcdef"
agent = ""
```

- `agent = ""` on Omarchy runs `omarchy agent prompt <text>`, which uses the
  default Omarchy agent (here `freebuff`) and opens its terminal window.
- For another agent, set `agent` to a program and fixed args; Lan Mouse adds
  the prompt as the last argument and runs it without a shell. Example:
  `agent = "/usr/local/bin/my-agent --flag"`.
- The file is read again on each send, so changes apply without a restart.
- Lan Mouse keeps `phone.toml` at mode 0600 and fixes loose permissions when
  it loads an existing file.
- Keep the link private: anyone on your Wi-Fi with it can send prompts as
  your user. The page allows 8 sends per minute (prompts or notes), 2000 bytes
  per prompt and 500 characters per note; empty text and wrong tokens are
  rejected. The page works only while the `lan-mouse` daemon runs. No app is
  needed on the phone; any phone browser works. The Command Center window and
  the daemon are Linux only.

### Desk messages (all PCs and the phone page)

The **Desk messages** card in Command Center is the simple communication flow
for every device:

- Type a message and press Enter or **Send**. It goes to every linked PC as a
desktop note and to the shared feed. On success the box clears and the feed
updates in about a second.
- The feed shows the last 4 messages, newest first. It refreshes every 2 s.
  The phone page shows the last 8 messages and refreshes every 1.5 s.
- On the phone page, **Quick note to all PCs** sends a short note (max 500
  characters) to every online linked PC and adds it to the feed. **Send
  prompt** sends to the agent as before.
- Received notes still pop up as desktop notifications on each linked PC
  (including Windows). Each PC keeps its own local feed file
  `~/.local/share/lan-mouse/desk-messages.tsv` (mode 0600, last 100 messages).
- Other tools and scripts can read the feed:

```sh
lan-mouse messages
lan-mouse messages --json
lan-mouse messages --limit 10
```

### Game mode: lock the mouse to this PC (CC-06)

Use **Lock mouse** in Command Center or tap **F1**. The header button says
**Lock mouse: OFF**. Click it, or tap **F1**. The button turns green and
says **Lock mouse: ON**. Tap **F1** again to unlock the mouse.

While game mode is on:

- Lan Mouse removes its edge capture zones and releases any active capture,
  so the mouse and keyboard stay on this PC.
- Lan Mouse refuses control from other PCs and sends them back to their own
  PC. A link stays connected; messages, notes and files still work.
- Game mode is temporary. It stops when the daemon restarts and is not saved
  to the config file.

In a terminal:

```sh
lan-mouse game            # toggle game mode
lan-mouse game on
lan-mouse game off
lan-mouse game status     # add --json for scripts
```

`lan-mouse status` and `lan-mouse status --json` also show the state
(`Game mode: on` or `off`, and the `game_mode` JSON field).

F1 works on both PCs while Lan Mouse runs: on Linux through the global Hyprland
binding, and on Windows through the mouse daemon's keyboard hook. Tap F1 to
open **Options** on both Linux and Windows (`lan-mouse options`: a GTK window
on Linux, a native dialog on Windows where Yes = Game mode, No = Transfer
mode, Cancel = close). There is no hold gesture for Options or Transfer mode;
a tap always works. Holding F1 while dragging a window marks a gesture so the
release does not open Options. Linux Options toggles Game mode (lock the mouse
to this PC until you turn it off) and Transfer mode, edits drag process JPEG
quality and frames per second in `handoff.toml`, and opens Advanced settings,
the key sheet or Command Center. Clipboard sync is always on in basic mode and
old `clipboard = false` values are ignored. Game mode, file transfer, handoff,
messages and the phone page start off by default; old config true values are
ignored and nothing captures files, processes or windows until Transfer mode is
on for this session. Turning Transfer mode on always asks for confirmation; plain `extras on` without `--confirm` is refused. The Linux Options panel was last
live-checked on 2026-12-21 (screenshot
`dist/screenshot-options-linux.png`); the new tap-to-open build was not live
checked on either PC yet. On Linux **SUPER + F1** opens the Lan Mouse key sheet
(`lan-mouse keys`, or `lan-mouse keys --print` in a terminal). While Lan Mouse
runs, F1 is kept for Lan Mouse and is not sent to games or apps on Windows.
If the mouse daemon is off, click **Start Lan Mouse** first.

Other commands: `lan-mouse extras [on|off|toggle|status] [--json]`,
`lan-mouse options` and `lan-mouse keys [--print|--json]`.

## Next plan (v2)

`dist/SPEC-V2.md` and cards 6-9 in `dist/ROADMAP.md`:

1. **Finish and polish 1.0 first (card 6, hard gate).** Real two-PC checks
   for mouse/keyboard, clipboard/files and window handoff; current Windows
   build installed; file drag to edge; drop files on a viewer; viewer and
   settings text check; reconnect check; reboot test; then 1.0 tag.
2. **One-click setup and manager (card 7).** The manager lists the PCs on
   the network. Pick one PC and click Install: it copies the binary, sets
   autostart and firewall, starts services and pairs both PCs both ways.
   Fresh PCs use SSH (Linux) or WinRM (Windows) over an existing admin
   channel. No credentials are stored: SSH uses the current key/agent
   (`BatchMode=yes`) and WinRM uses the current PowerShell session. Keyring
   storage is a later option for the user to approve. No new LAN port.
3. **Third PC, 3 max (card 8) - built 2026-12-17, needs 3-PC live test.**
   Up to 3 PCs total (self + 2 peers): a 4th is refused in `cli add-client`
   and the daemon, config load warns and keeps the first 2; handoff resolves one
   target per edge from client position (old `peer_ip`/`edge` still work as the
   default); clipboard/files go to every linked PC once; notes name the
   sender; status schema 2. Manager map (PC3-05) and the real 3-PC test
   (PC3-06) are still open.
4. **Tiny PC bus for other tools (card 9) - built 2026-12-17, Windows exe
   needs the same build.** `lan-mouse send --to <pc> --topic <name> [text]`
   and `lan-mouse listen --json` with one JSON line per message or event. No
   new port, no SDK, nothing runs on the receiver by itself. See
   `dist/BUS.md`.

## One-click setup (card 7, built 2026-12-17, needs live two-PC check)

One binary does the network work. Any app (BuffDeck, a script, the settings
window) calls the same three commands:

```text
lan-mouse discover [--json] [--timeout-ms 1200]
    List PCs on the LAN. Lan Mouse PCs answer on UDP 4243 (lm-discover-1 /
    lm-here-1: name, IP, OS, version, port, public fingerprint, service state).
    Neighbor-table PCs that do not answer are listed as not installed.
    The default gateway (router) is left out on Linux.

lan-mouse install-on <pc> [--user <name>] [--edge left|right|top|bottom] [--json]
    One click: copy the binary over SSH (Linux) or WinRM (Windows), write
    the units (Linux mouse starts at login; Windows stays manual), add only
    missing firewall rules, pair both PCs both ways, set the edge and save.
    Safe to run again.

lan-mouse update-on <pc> [--json]
    Same flow, for an installed PC. Sends this build from dist/, restarts the
    services and verifies them.
```

- `<pc>` is a LAN IP or a host name seen by discovery or config.
- The target needs an admin channel that is already open: SSH 22 on Linux,
  WinRM 5985 on Windows. WinRM needs `pwsh` with a WSMan client on the
  manager PC. PowerShell 7 on Linux has no WSMan client, so run WinRM
  installs from a Windows PC, or turn on OpenSSH (port 22) on the Windows
  target and use SSH. If no channel works, the command stops with one clear
  line.
- Edge: where the target PC sits on this PC's screen. The target gets the
  opposite edge for this PC.
- The reply is one JSON object when `--json` is given:
  `{ok, action, target, ip, os, transport, installed, paired, message, steps}`.
  Exit 0 on success, 1 on failure.
- No new LAN port is opened: discovery reuses UDP 4243, pairing uses the
  existing TLS link on TCP 4242.
- No credentials are asked for or stored. SSH uses the current key/agent
  with `BatchMode=yes` (no password prompt); WinRM uses the current Windows
  PowerShell session. Keyring storage is a later option for the user to
  approve. On this Linux PC, `install-on ASUS-TUF-Z790 --json` and
  `update-on ASUS-TUF-Z790 --json` stop with one clear WSMan message and
  change nothing (checked 2026-12-22).

### Setup window (PC list)

`lan-mouse-ui` now has a **PCs on your network** card in the simple view:
**Scan network** lists PCs and their state. Each row has one button: **Install**
(not installed) or **Update** (installed). The card calls the same commands
above, so the CLI and the window never disagree.

### BuffDeck hook

BuffDeck does not need to know how install works. To offer "send to other
device on network" it calls:

```sh
lan-mouse discover --json
lan-mouse install-on "<name-or-ip>" --edge left --json
lan-mouse update-on "<name-or-ip>" --json
```

Show `message` from the JSON reply in the BuffDeck UI/log. When `lan-mouse`
is not on PATH, keep the BuffDeck standalone rule: show
"Lan Mouse not installed (optional)" and do nothing.

