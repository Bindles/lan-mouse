# Lan Mouse

[![CI](https://github.com/feschber/lan-mouse/actions/workflows/rust.yml/badge.svg)](https://github.com/feschber/lan-mouse/actions/workflows/rust.yml) [![Cachix](https://github.com/feschber/lan-mouse/actions/workflows/cachix.yml/badge.svg)](https://github.com/feschber/lan-mouse/actions/workflows/cachix.yml) [![Release](https://github.com/feschber/lan-mouse/actions/workflows/release.yml/badge.svg)](https://github.com/feschber/lan-mouse/actions/workflows/release.yml)

[![crates.io](https://img.shields.io/crates/v/lan-mouse.svg)](https://crates.io/crates/lan-mouse)  [![license](https://img.shields.io/crates/l/lan-mouse.svg)](https://github.com/feschber/lan-mouse/blob/main/Cargo.toml)

Lan Mouse is a *cross-platform* mouse and keyboard sharing software similar to universal-control on Apple devices.
It allows for using multiple PCs via a single set of mouse and keyboard.
This is also known as a Software KVM switch.

Goal of this project is to be an open-source alternative to proprietary tools like [Synergy 2/3](https://symless.com/synergy), [Share Mouse](https://www.sharemouse.com/de/)
and other open source tools like [Deskflow](https://github.com/deskflow/deskflow) or [Input Leap](https://github.com/input-leap) (Synergy fork).

Focus lies on performance, ease of use and a maintainable implementation that can be expanded to support additional backends for e.g. Android, iOS, ... in the future.

***blazingly fastв„ў*** because it's written in rust.

- _Now with a gtk frontend_

<picture>
    <source media="(prefers-color-scheme: dark)" srcset="/screenshots/dark.png?raw=true">
    <source media="(prefers-color-scheme: light)" srcset="/screenshots/light.png?raw=true">
    <img alt="Screenshot of Lan-Mouse" srcset="/screenshots/dark.png">
</picture>


## Encryption

Lan Mouse encrypts all network traffic using the DTLS implementation provided by [WebRTC.rs](https://github.com/webrtc-rs/webrtc).
There are currently no mitigations in place for timing side-channel attacks.

## OS Support

Most current desktop environments and operating systems are fully supported, this includes
- GNOME >= 45
- KDE Plasma >= 6.1
- Most wlroots based compositors, including Sway (>= 1.8), Hyprland and Wayfire
- Windows
- MacOS

## Just make my mouse and keyboard work

1. **Start on both PCs.** On Linux run `lan-mouse start` (it also starts at login). On Windows click **Start Lan Mouse** on the Desktop or in the Start Menu, or run `lan-mouse.exe start`. This starts mouse, keyboard and clipboard sharing: clipboard is always on in basic mode and needs no confirmation. It clears Transfer mode, stops window handoff, stops `lan-mouse-handoff.exe`, and forces the other optional extras off even if an old `config.toml` enabled them.
2. **Cross the screen edge.** In this setup the ASUS Windows PC (`10.0.0.184`) is on the left edge of Linux: move the pointer off the left edge of the Linux screen. On the Windows PC move the pointer off the right edge to come back.
3. **Check status.** Run `lan-mouse status` on Linux or `lan-mouse.exe status` on Windows. The line after the name must say `Connection: CONNECTED - ...`. If it says `Connection: NOT CONNECTED`, run `lan-mouse start` again and check that both PCs are on the same network.

**When only one PC is on:** Lan Mouse shuts itself off after 5 minutes with no peer (`idle_shutdown_minutes = 5` in `config.toml`; set `0` to never shut off). On Linux, `lan-mouse-wake.timer` runs `lan-mouse wake` every 30 s: while the mouse service is stopped it pings the configured peer PCs, and starts `lan-mouse.service` again as soon as one answers. While the other PC is off, Lan Mouse stays off.

If the pointer is stuck or edges stop working, run `lan-mouse start` again. To get the pointer back without restarting, press all `release_bind` keys together: default **Left Ctrl + Left Shift + Left Meta + Left Alt + Esc**. In `config.toml` this is `release_bind = [ "KeyLeftCtrl", "KeyLeftShift", "KeyLeftMeta", "KeyLeftAlt", "KeyEsc" ]`. Five keys together cannot fire while playing a game that uses WASD or other common keys. On the Windows PC press **Left Ctrl + Left Shift + Left Alt + Left Win + Esc** (Win takes the place of Meta); put the same `release_bind` line in `%LOCALAPPDATA%\lan-mouse\config.toml` and restart Lan Mouse.

Clipboard sync is always on in basic mode and needs no confirmation; it starts with Lan Mouse and `lan-mouse start`. File transfer, window drag, desk messages, phone page/web UI, Transfer mode, Game mode and window handoff all stay off by default. Only mouse, keyboard and clipboard sharing across the screen edge run. The `lan-mouse-handoff.service` on Linux is not enabled and not started. Tap F1 to open Options: it shows `Window handoff: OFF`, Game mode OFF and Transfer mode OFF. No key press, edge touch, hover, stray click or F1 toggle turns handoff on. To turn it on, open Options (F1), click the Transfer mode switch, and accept the clear **Turn on window handoff and Transfer mode?** dialog with **Turn on window handoff**; or type `lan-mouse extras on --confirm`. The dialog defaults to Cancel. Old `config.toml` true values are ignored. Once on, the panel shows `Window handoff: ON` in red and the log names who turned it on. `lan-mouse start` clears Transfer mode and stops window handoff. If windows on the Windows PC turn yellow or get hidden, old window handoff is still running there: update that PC with the new zip and run `lan-mouse.exe start` (or check Task Manager for `lan-mouse-handoff.exe`). Window handoff is off by default and forced off by the Windows installer and `start`. The new Windows build keeps the source window visible while a viewer mirrors it, so a crash or forced kill can never leave it hidden; the Windows installer also restores windows left invisible (alpha 1) by the old build. On Linux, an allowed window moves to a private headless output only while it is deliberately handed off and returns afterwards.

### Caveats / Known Issues

> [!Important]
> - **X11** currently only has support for input emulation, i.e. can only be used on the receiving end.
>
> - **Sway / wlroots**: Wlroots based compositors without libei support on the receiving end currently do not handle modifier events on the client side.
> This results in CTRL / SHIFT / ALT / SUPER keys not working with a sending device that is NOT using the `layer-shell` backend
>
> - **Wayfire**: If you are using [Wayfire](https://github.com/WayfireWM/wayfire), make sure to use a recent version (must be newer than October 23rd) and **add `shortcuts-inhibit` to the list of plugins in your wayfire config!**
> Otherwise input capture will not work.
>
> - **Windows**: The mouse cursor will be invisible when sending input to a Windows system if
> there is no real mouse connected to the machine.

For more detailed information about os support see [Detailed OS Support](#detailed-os-support)

### Android & IOS

A proof of concept for an Android / IOS Application by [rohitsangwan01](https://github.com/rohitsangwan01) can be found [here](https://github.com/rohitsangwan01/lan-mouse-mobile).
It can be used as a remote control for any device supported by Lan Mouse.

## Installation

### Linux one-click package

Unpack `lan-mouse-linux-x86_64.tar.gz` and run the installer once:

```sh
./install-linux.sh
```

It installs Lan Mouse to `~/.local/bin` for this user, adds the desktop entries
and systemd user units, enables Linux login start, starts mouse and keyboard
sharing, and adds missing UFW rules for ports 4242 and 4243 when possible. Use
`./install-linux.sh --no-start` to write the files without starting services.
Build the tarball from a checkout with `scripts/package-linux.sh`. The Linux
package does not build Cargo or need the source tree.

<details>
    <summary>Arch Linux</summary>

Lan Mouse can be installed from the [official repositories](https://archlinux.org/packages/extra/x86_64/lan-mouse/):

```sh
pacman -S lan-mouse
```

The prerelease version (following `main`) is available on the AUR:

```sh
paru -S lan-mouse-git
```
</details>


<details>
    <summary>Nix (OS)</summary>

- nixpkgs: [search.nixos.org](https://search.nixos.org/packages?channel=unstable&show=lan-mouse&from=0&size=50&sort=relevance&type=packages&query=lan-mouse)
- flake: [README.md](./nix/README.md)
</details>

<details>
    <summary>Fedora</summary>
You can install Lan Mouse from the [Terra Repository](https://terra.fyralabs.com).


After enabling Terra:

```sh
dnf install lan-mouse
```
</details>

<details>
    <summary>MacOS</summary>

- Download the package for your Mac (Intel or ARM) from the releases page
- Unzip it
- Remove the quarantine with `xattr -rd com.apple.quarantine "Lan Mouse.app"`
- Launch the app
- Use the menu bar item to open the settings window or quit Lan Mouse. Bundled macOS builds run as a menu bar app and do not keep a Dock icon visible.
- Grant accessibility permissions in System Preferences

</details>

<details>
    <summary>Windows</summary>

Lan Mouse can be installed from the [winget community repositories](https://github.com/microsoft/winget-pkgs/tree/master/manifests/f/feschber/LanMouse):

```sh
winget install lan-mouse
```

To control UAC prompts, elevated windows (e.g. Task Manager) and the sign-in /
lock screen from another device, run Lan Mouse as a service. In an
administrator PowerShell:

```powershell
lan-mouse.exe install
```

The Windows service starts a daemon in the active console session using the
machine configuration in `C:\ProgramData\lan-mouse`. Install the service
from an administrator-controlled binary directory. Use `lan-mouse.exe status`
to query it and `lan-mouse.exe uninstall` to remove it.

### Windows one-click package

Unpack `lan-mouse-windows-x86_64.zip` and double-click `install-windows.cmd` (or
run `install-windows.ps1` in PowerShell). It needs no repo and no Cargo. It
installs `C:\Apps\Lan Mouse\lan-mouse.exe` and `lan-mouse-handoff.exe`, starts
mouse sharing, creates the **Start Lan Mouse** shortcuts on the Desktop and in
the Start Menu, and adds missing firewall rules for ports 4242 and 4243 (one
UAC prompt if needed). Use `-NoFirewall` to skip firewall rules. Build the zip
from a checkout with `scripts/package-windows.sh`. It does not start at login
and it does not ask for or store credentials: pairing and remote install use
your current SSH key or WinRM session only. Keyring storage is a later option
for the user to approve.

### Start the daemon on Windows (manual)

This build does not start at login on Windows. Click **Start Lan Mouse** on the
Desktop or in the Start Menu after you sign in. It runs the daemon without a
console window. Do not add a Startup folder shortcut or a Task Scheduler task.
For diagnosis, run `lan-mouse.exe daemon` in a terminal after stopping the
existing daemon.

On Linux, use the [systemd user service](#systemd-service) to run the same
`daemon` command with access to the graphical session and clipboard.

</details>

<details>
    <summary>Manual Installation</summary>

First make sure to [install the necessary dependencies](#installing-dependencies-for-development--compiling-from-source).

Precompiled release binaries for Windows, MacOS and Linux are available in the [releases section](https://github.com/feschber/lan-mouse/releases).
For Windows, the depenedencies are included in the .zip file, for other operating systems see [Installing Dependencies](#installing-dependencies-for-development--compiling-from-source).

Alternatively, the `lan-mouse` binary can be compiled from source (see below).

### Installing desktop file, app icon and firewall rules (optional)
```sh
# install lan-mouse (replace path/to/ with the correct path)
sudo cp path/to/lan-mouse /usr/local/bin/

# install app icon
sudo mkdir -p /usr/local/share/icons/hicolor/scalable/apps
sudo cp lan-mouse-gtk/resources/de.feschber.LanMouse.svg /usr/local/share/icons/hicolor/scalable/apps

# update icon cache
gtk-update-icon-cache /usr/local/share/icons/hicolor/

# install desktop entry
sudo mkdir -p /usr/local/share/applications
sudo cp de.feschber.LanMouse.desktop /usr/local/share/applications

# when using firewalld: install firewall rule
sudo cp firewall/lan-mouse.xml /etc/firewalld/services
# -> enable the service in firewalld settings
```

Instead of downloading from the releases, the `lan-mouse` binary
can be easily compiled via cargo or nix:

### Compiling and installing manually:
```sh
# compile in release mode
cargo build --release

# install lan-mouse
sudo cp target/release/lan-mouse /usr/local/bin/
```

### Compiling and installing via cargo:
```sh
# will end up in ~/.cargo/bin
cargo install lan-mouse
```

### Compiling and installing via nix:
```sh
# you can find the executable in result/bin/lan-mouse
nix-build
```
### Conditional compilation
Support for other platforms is omitted automatically based on the active
rust toolchain.

Additionally, available backends and frontends can be configured manually via
[cargo features](https://doc.rust-lang.org/cargo/reference/features.html).

E.g. if only support for sway is needed, the following command produces
an executable with support for only the `layer-shell` capture backend
and `wlroots` emulation backend:
```sh
cargo build --no-default-features --features layer_shell_capture,wlroots_emulation
```
For a detailed list of available features, checkout the [Cargo.toml](./Cargo.toml)
</details>



## Development

### Git pre-commit hook

This repository includes a local git hooks directory `.githooks/` with a `pre-commit` script that enforces formatting, lints, and tests before allowing a commit.  It is optional to enable it, but it will prevent you from committing code with failing unit tests or that needs clippy/fmt fixes. To enable the hook locally:

1. Make the hook executable:

```sh
chmod +x .githooks/pre-commit
```

2. Point git to the hooks directory (one-time per clone):

```sh
git config core.hooksPath .githooks
```

The `pre-commit` script runs `cargo fmt --all` (and fails if files were modified), `cargo clippy --workspace --all-targets --all-features -- -D warnings`, and `cargo test --workspace --all-features`.

### Dependencies & Compiling from Source
<details>
    <summary>MacOS</summary>

```sh
# Install dependencies
brew install libadwaita pkg-config imagemagick
cargo install cargo-bundle
# Create the macOS icon file
scripts/makeicns.sh
# Create the .app bundle
cargo bundle
# Copy all dynamic libraries into the bundle, and update the bundle to find them there
scripts/copy-macos-dylib.sh
```
</details>

<details>
    <summary>Ubuntu and derivatives</summary>

```sh
sudo apt install libadwaita-1-dev libgtk-4-dev libx11-dev libxtst-dev
```
</details>

<details>
    <summary>Arch and derivatives</summary>

```sh
sudo pacman -S libadwaita gtk libx11 libxtst
```
</details>

<details>
    <summary>Fedora and derivatives</summary>

```sh
sudo dnf install libadwaita-devel libXtst-devel libX11-devel
```
</details>
<details>
    <summary>Nix</summary>

```sh
nix-shell .
```
</details>
<details>
    <summary>Nix (flake)</summary>

```sh
nix develop
```
</details>

<details>
    <summary>Windows</summary>

- First install [Rust](https://www.rust-lang.org/tools/install).

- Then follow the instructions at [gtk-rs.org](https://gtk-rs.org/gtk4-rs/stable/latest/book/installation_windows.html)

*TLDR:*

Build gtk from source

- The following commands should be run in an **admin power shell** instance:
```sh
# install chocolatey
Set-ExecutionPolicy Bypass -Scope Process -Force; iex ((New-Object System.Net.WebClient).DownloadString('https://community.chocolatey.org/install.ps1'))

# install gvsbuild dependencies
choco install python git msys2 visualstudio2022-workload-vctools
```

- The following commands should be run in a **regular power shell** instance:

```sh
# install gvsbuild with python
python -m pip install --user pipx
python -m pipx ensurepath
```

- Relaunch your powershell instance so the changes in the environment are reflected.
```sh
pipx install gvsbuild

# build gtk + libadwaita
gvsbuild build gtk4 libadwaita librsvg adwaita-icon-theme
```

- **Make sure to add the directory** `C:\gtk-build\gtk\x64\release\bin`
[**to the `PATH` environment variable**]((https://learn.microsoft.com/en-us/previous-versions/office/developer/sharepoint-2010/ee537574(v=office.14))). Otherwise the project will fail to build.

To avoid building GTK from source, it is possible to disable
the gtk frontend (see conditional compilation).
</details>

## Safety defaults and keys

- Clipboard sharing is always on in basic mode and starts with `lan-mouse start`; it needs no confirmation. Every other multi-PC feature is opt-in and starts off on a fresh install. Old `config.toml` values such as `clipboard = false` are ignored.
- **Opt-in switches:** `file_transfer` (file copy and file drag), `handoff` (process/window drag and window handoff), `messages` (desk messages and notes) and `phone` (phone page/web UI) are all off by default. Old `true` values in `config.toml` are ignored. Turning them on needs explicit confirmation: **Options** (tap **F1**) -> Transfer mode switch -> confirm **Turn on window handoff** in the warning dialog (Cancel is the default), or type `lan-mouse extras on --confirm`. Plain `lan-mouse extras on` and `lan-mouse extras toggle` refuse to turn it on without `--confirm`. In **Lan Mouse Command Center**, click the header button **Risky features: OFF**; a warning dialog asks first, and **Turn on risky features** turns the same features on (Cancel is the default). While on, the button says **Risky features: ON** and one click turns them off. Turn it off with the switch, the button or `lan-mouse extras off`. Nothing reads, captures or sends files, processes or windows, opens the phone page port, or starts the handoff service while Transfer mode is off. Clipboard sync stays on. A reconnect never turns extras or Game mode back on. The session flag is cleared on logout and by `lan-mouse start`.
- On Linux, mouse, keyboard and clipboard sharing start at graphical login. On Windows, Lan Mouse does not start at login: click **Start Lan Mouse** on the Desktop or in the Start Menu. On either PC, **Start Lan Mouse** (or `lan-mouse start`) starts or repairs basic mouse, keyboard and clipboard sharing by hand.
- Lan Mouse shuts itself off after 5 minutes with no other PC connected by default (`idle_shutdown_minutes = 5`; set `0` to keep it on). On Linux, `lan-mouse-wake.timer` runs `lan-mouse wake` every 30 s: when the mouse service is stopped, it pings the configured peer PCs and starts `lan-mouse.service` again as soon as one answers. While the other PC is off, Lan Mouse stays off. The old `idle_shutdown_hours` setting is still read when `idle_shutdown_minutes` is not set.
- **Tap F1**: open **Options** on Linux and Windows. There you can turn **Game mode** (lock the mouse and keyboard to this PC until you turn it off) or **Window handoff / Transfer mode** (file drag, desk messages, the phone page and window handoff) on or off. Both show OFF by default. Clipboard sync is always on and is not toggled there. F1 never cycles or toggles handoff; it only opens Options. Turning window handoff on asks a second yes/no question with **Turn on window handoff**, and Cancel is the default. On Linux the panel also changes drag process settings (JPEG quality, frames per second, allowed apps) and opens Advanced settings, the key sheet or Command Center. On Windows it is a small native dialog: Yes = Game mode, No = Window handoff and Transfer mode (asks to confirm when turning on), Cancel = close.
- **F1 + drag window**: hold F1 and push an allowed window to the facing edge to send it. After a drag, releasing F1 does not open Options. This only works while Transfer mode is on for the session.
- **SUPER + F1**: open the key sheet (`lan-mouse keys`; use `lan-mouse keys --print` in a terminal).
- **SUPER + ALT + F4**: lock the mouse to this PC (on/off). The edge crossings and incoming control are off while locked, so the pointer stays here; the other PC sees normal input and gets a release if it reaches the edge. The same toggle is in Command Center, `lan-mouse game toggle`, and Options (Game mode). It is not saved to the config. On Hyprland add: `o.bind("SUPER + ALT + F4", "Lan Mouse: lock mouse to this PC", "/home/<user>/.local/bin/lan-mouse game toggle")`. While input is captured, the daemon catches the chord itself.
- **SUPER + ALT + F1 / F2 / F3**: switch to one PC per key. F1 comes back to this PC, F2 goes to the first connected PC, F3 goes to the second by default. Map each key to a PC in `config.toml`; the local hostname (or `this`) means "come back here":
  ```toml
  switch_keys = [
    { key = "f1", peer = "bindles-alienware-aurorar13" },
    { key = "f2", peer = "ASUS-TUF-Z790" },
    { key = "f3", peer = "buffy-legion" },
  ]
  ```
  This block is an example only: add it to `config.toml` only if you want explicit keys. With no `switch_keys` block the keys are F1 = pon (the ASUS, 10.0.0.184), F2 = chicken (the 11400 PC) and F3 = stephen (the Legion, 10.0.0.168). The names `pon`, `chicken` and `stephen` work in `switch --to` and are shown in status, notes and the UI. Pressing the key that belongs to the PC you are on gives the mouse back to that PC (for example F2 on chicken, F1 on pon, F3 on stephen); that also drops control from another PC that is using this one. `lan-mouse switch --key f2` uses the same slots, `lan-mouse switch --to ASUS-TUF-Z790` targets one PC by hostname or IP, and plain `lan-mouse switch` still cycles through connected PCs (or comes back here when controlling one). The target PC keeps its last cursor position. If the PC is not configured, not active, not connected, or Game mode is on, the switch is refused with a short note and exit status 1. On Hyprland register all three: `o.bind("SUPER + ALT + F1", "Lan Mouse: this PC", "/home/<user>/.local/bin/lan-mouse switch --key f1")`, and the same for `F2` with `--key f2` and `F3` with `--key f3`. On Windows the mouse daemon catches the three chords itself; rebuild that PC to use them.
- Window handoff starts only with F1 held, only after you confirmed Transfer mode on for the session, and only after the other PC answers. A plain edge drag keeps the window on this PC. Windows never sends a dragged window automatically. Reconnect does not turn Transfer mode or Game mode on.

### Options panel (Linux)

Tap **F1** to open **Options**. The **Game mode** switch locks the mouse and keyboard to this PC until you turn it off. Clipboard sync is always on in basic mode. The **Transfer mode: files, handoff and phone** switch asks for confirmation before turning on file drag, window handoff, desk messages and the phone page; it starts off. The panel clearly shows `Window handoff: OFF` or `Window handoff: ON`. The panel also sets drag JPEG quality and frames per second, and opens Advanced settings, the key sheet and Command Center. On Windows, Options is a simple dialog: Yes toggles Game mode, No asks to confirm Window handoff and Transfer mode before turning them on, Cancel closes.

<img src="dist/screenshot-options-linux.png" alt="Lan Mouse Options panel with Game mode and Transfer mode switches" width="560">

### Command Center Power panel and Wake-on-LAN

The **Power & Buffy** card in **Lan Mouse Command Center** lists the managed PCs from `~/.config/lan-mouse/power.toml` and shows PCs found on your LAN. **Power controls** start **OFF** on every login. Turning them on needs the confirmation dialog, and every shut down, restart and **Wake** still asks for confirmation. Before a shutdown, Command Center cancels it if a Buffy task is running. Wake-on-LAN sends a magic packet to the PC's MAC address on the LAN broadcast (ports 9 and 7); Wake-on-LAN must be on in that PC's BIOS and network card.

The **Discovered PCs on this LAN** list scans when the Command Center opens. It reads the local ARP table first and runs a short UDP sweep plus subnet broadcast only when the ARP table has no PCs. Loopback, this PC and PCs on another subnet are skipped. Each row shows the host name when known, the IP address, the MAC address, and plain words: **Can be woken: MAC address found.** or **Cannot be woken: no MAC address found.** Select **Scan LAN** to scan again or **Cancel scan** to stop a scan. A scan does not add or wake anything. Select **Add to Power list** on one row to add that PC to `power.toml`; nothing is added automatically. Power controls stay OFF, and every Wake still asks first.

## Usage
<details>
    <summary>Gtk Frontend</summary>

By default the gtk frontend will open when running `lan-mouse`.

To connect a device you want to control, simply click the `Add` button and enter the hostname
of the device.

On the *remote* device, authorize your *local* device for incoming traffic using the `Authorize` button
under the "Incoming Connections" section.
The fingerprint for authorization can be found under the general section of your *local* device.
It is of the form "aa:bb:cc:..."

Authorized devices can be persisted using the configuration file (see [Configuration](#configuration)).

If the device still can not be entered, make sure you have UDP port `4242` (or the one selected) opened up in your firewall.
Clipboard and file sharing use TCP on the same port; it is enough if one of
the two devices accepts the connection.
</details>

<details>
    <summary>Command Line Interface</summary>

The cli interface can be accessed by passing `cli` as a commandline argument.
Use
```sh
lan-mouse cli help
```
 to list the available commands and
```sh
lan-mouse cli <cmd> help
```
for information on how to use a specific command.

</details>

<details>
    <summary>Daemon Mode</summary>

Lan Mouse can be launched in daemon mode to keep it running in the background (e.g. for use in a systemd-service).

To do so, use the `daemon` subcommand:

```sh
lan-mouse daemon
```
</details>

## Systemd Service

The project Linux unit (`dist/lan-mouse.service`) starts at graphical login. The
upstream [systemd-service](service/lan-mouse.service) example below is opt-in:
copy the file to `~/.config/systemd/user/` and start it by hand when needed.

```sh
cp service/lan-mouse.service ~/.config/systemd/user
systemctl --user daemon-reload
systemctl --user start lan-mouse.service
```
> [!Important]
> Make sure to point `ExecStart=/usr/bin/lan-mouse daemon` to the actual `lan-mouse` binary (in case it is not under `/usr/bin`, e.g. when installed manually.


## Configuration
To automatically load clients on startup, the file `$XDG_CONFIG_HOME/lan-mouse/config.toml` is parsed.
`$XDG_CONFIG_HOME` defaults to `~/.config/`.

To create this file you can copy the following example config:

### Example config
> [!TIP]
> key symbols in the release bind are named according
> to their names in [input-event/src/scancode.rs#L172](input-event/src/scancode.rs#L176).
> This is bound to change

```toml
# example configuration

# configure release bind: press all keys together to get the pointer back
# (default: Left Ctrl + Left Shift + Left Meta + Left Alt + Esc)
release_bind = [ "KeyLeftCtrl", "KeyLeftShift", "KeyLeftMeta", "KeyLeftAlt", "KeyEsc" ]

# optional port (defaults to 4242)
port = 4242

# clipboard sync is always on in basic mode (old false values are ignored)
# share the clipboard (text, rich text, images) with connected devices
clipboard = true
# all other optional features default off; old true values are ignored until
# Transfer mode is confirmed for this session (Options F1 dialog or
# `lan-mouse extras on --confirm`)
# file transfer, window handoff, messages and phone page are off by default too
# send files copied in the file manager to connected devices; once
# received they are put on the clipboard, ready to paste
file_transfer = false
# window handoff and file drag to the other PC
handoff = false
# desk messages, notes and send/listen bus
messages = false
# phone page web server on port 8787
phone = false
# shut Lan Mouse off after this many minutes with no peer (default 5, 0 = never)
idle_shutdown_minutes = 5
# copied files larger than this in total (MiB) are not sent (defaults to 2048)
file_auto_limit_mb = 2048
# where received files are stored (defaults to Downloads/Lan Mouse)
# download_dir = "/home/me/Downloads/Lan Mouse"

# list of authorized tls certificate fingerprints that
# are accepted for incoming traffic
[authorized_fingerprints]
"bc:05:ab:7a:a4:de:88:8c:2f:92:ac:bc:b8:49:b8:24:0d:44:b3:e6:a4:ef:d7:0b:6c:69:6d:77:53:0b:14:80" = "iridium"

# define a client on the right side with host name "iridium"
[[clients]]
# position (left | right | top | bottom)
position = "right"
# hostname
hostname = "iridium"
# activate this client immediately when lan-mouse is started
activate_on_startup = true
# optional list of (known) ip addresses
ips = ["192.168.178.156"]

# define a client on the left side with IP address 192.168.178.189
[[clients]]
position = "left"
# The hostname is optional: When no hostname is specified,
# at least one ip address needs to be specified.
hostname = "thorium"
# ips for ethernet and wifi
ips = ["192.168.178.189", "192.168.178.172"]
# optional port
port = 4242
```

Where `left` can be either `left`, `right`, `top` or `bottom`.

## Roadmap
- [x] Graphical frontend (gtk + libadwaita)
- [x] respect xdg-config-home for config file location.
- [x] IP Address switching
- [x] Liveness tracking Automatically ungrab mouse when client unreachable
- [x] Liveness tracking: Automatically release keys, when server offline
- [x] MacOS KeyCode Translation
- [x] Libei Input Capture
- [x] MacOS Input Capture
- [x] Windows Input Capture
- [x] Encryption
- [ ] X11 Input Capture
- [ ] Latency measurement and visualization
- [ ] Bandwidth usage measurement and visualization
- [x] Clipboard support


## Detailed OS Support

In order to use a device for sending events, an **input-capture** backend is required, while receiving events requires
a supported **input-emulation** *and* **input-capture** backend.

A suitable backend is chosen automatically based on the active desktop environment / compositor.

The following sections detail the emulation and capture backends provided by lan-mouse and their support in desktop environments / operating systems.

### Input Emulation Support

| Desktop / Backend         | wlroots                  | libei                    | remote-desktop portal    | windows                  |   macos                                | x11                |
|---------------------------|--------------------------|--------------------------|--------------------------|--------------------------|----------------------------------------|--------------------|
| Wayland (wlroots)         | :heavy_check_mark:       |                          |                          |                          |                                        |                    |
| Wayland (KDE)             |                          | :heavy_check_mark:       | :heavy_check_mark:       |                          |                                        |                    |
| Wayland (Gnome)           |                          | :heavy_check_mark:       | :heavy_check_mark:       |                          |                                        |                    |
| Windows                   |                          |                          |                          | :heavy_check_mark:       |                                        |                    |
| MacOS                     |                          |                          |                          |                          |   :heavy_check_mark:                   |                    |
| X11                       |                          |                          |                          |                          |                                        | :heavy_check_mark: |

- `wlroots`: This backend makes use of the [wlr-virtual-pointer-unstable-v1](https://wayland.app/protocols/wlr-virtual-pointer-unstable-v1) and [virtual-keyboard-unstable-v1](https://wayland.app/protocols/virtual-keyboard-unstable-v1) protocols and is supported by most wlroots based compositors.
- `libei`: This backend uses [libei](https://gitlab.freedesktop.org/libinput/libei) and is supported by GNOME >= 45 or KDE Plasma >= 6.1.
- `xdp`: This backend uses the [freedesktop remote-desktop-portal](https://flatpak.github.io/xdg-desktop-portal/#gdbus-org.freedesktop.portal.RemoteDesktop) and is supported on GNOME and Plasma.
- `x11`: Backend for X11 sessions.
- `windows`: Backend for Windows.
- `macos`: Backend for MacOS.



### Input Capture Support

| Desktop / Backend         | layer-shell              | libei                    | windows                  |   macos                                | x11 |
|---------------------------|--------------------------|--------------------------|--------------------------|----------------------------------------|-----|
| Wayland (wlroots)         | :heavy_check_mark:       |                          |                          |                                        |     |
| Wayland (KDE)             | :heavy_check_mark:       | :heavy_check_mark:       |                          |                                        |     |
| Wayland (Gnome)           |                          | :heavy_check_mark:       |                          |                                        |     |
| Windows                   |                          |                          | :heavy_check_mark:       |                                        |     |
| MacOS                     |                          |                          |                          |   :heavy_check_mark:                   |     |
| X11                       |                          |                          |                          |                                        | WIP |

- `layer-shell`: This backend creates a single pixel wide window on the edges of Displays to capture the cursor using the [layer-shell protocol](https://wayland.app/protocols/wlr-layer-shell-unstable-v1).
- `libei`: This backend uses [libei](https://gitlab.freedesktop.org/libinput/libei) and is supported by GNOME >= 45 or KDE Plasma >= 6.1.
  It also works on Hyprland through the input capture portal of xdg-desktop-portal-hyprland. There, set `input-capture:capture_modifiers = true`:
  with the default, a modifier pressed during a capture can make Hyprland replace the captured keyboard, and keys stop reaching the remote device until the next crossing.
- `windows`: Backend for input capture on Windows.
- `macos`: Backend for input capture on MacOS.
- `x11`: TODO (not yet supported)
