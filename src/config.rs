use crate::capture_test::TestCaptureArgs;
use crate::center::CenterArgs;
use crate::emulation_test::TestEmulationArgs;
use crate::extras::ExtrasArgs;
use crate::game::GameArgs;
use crate::helper::HelperArgs;
use crate::hotkey::HotkeyArgs;
use crate::keys::KeysArgs;
use crate::options::OptionsArgs;
use crate::switch::SwitchArgs;
use clap::{Args as ClapArgs, Parser, Subcommand, ValueEnum};
use notify::event::ModifyKind;
use notify::{EventKind, RecommendedWatcher, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env::{self, VarError};
use std::fmt::Display;
use std::fs::{self, File};
use std::io::Write;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::{collections::HashSet, io};
use thiserror::Error;
use toml;
use toml_edit::{self, DocumentMut};

use lan_mouse_cli::CliArgs;
use lan_mouse_ipc::{DEFAULT_PORT, MAX_PEERS, Position};

use input_event::scancode::{
    self,
    Linux::{KeyEsc, KeyLeftAlt, KeyLeftCtrl, KeyLeftMeta, KeyLeftShift},
};

use shadow_rs::shadow;

shadow!(build);

/// Local build's 8-byte ASCII short commit hash, suitable for use
/// in [`lan_mouse_proto::ProtoEvent::Hello`]. Pads with `'?'` if
/// shadow_rs returns an unexpected length so the field is always
/// well-formed on the wire.
pub fn local_commit() -> [u8; 8] {
    let bytes = build::SHORT_COMMIT.as_bytes();
    let mut out = [b'?'; 8];
    let n = bytes.len().min(8);
    out[..n].copy_from_slice(&bytes[..n]);
    out
}

const CONFIG_FILE_NAME: &str = "config.toml";
const CERT_FILE_NAME: &str = "lan-mouse.pem";

fn default_path() -> Result<PathBuf, VarError> {
    #[cfg(unix)]
    let default_path = {
        let xdg_config_home =
            env::var("XDG_CONFIG_HOME").unwrap_or(format!("{}/.config", env::var("HOME")?));
        format!("{xdg_config_home}/lan-mouse/")
    };

    #[cfg(not(unix))]
    let default_path = {
        let app_data =
            env::var("LOCALAPPDATA").unwrap_or(format!("{}/.config", env::var("USERPROFILE")?));
        format!("{app_data}\\lan-mouse\\")
    };
    Ok(PathBuf::from(default_path))
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn default_config_path() -> Result<PathBuf, VarError> {
    Ok(default_path()?.join(CONFIG_FILE_NAME))
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct ConfigToml {
    capture_backend: Option<CaptureBackend>,
    emulation_backend: Option<EmulationBackend>,
    port: Option<u16>,
    release_bind: Option<Vec<scancode::Linux>>,
    cert_path: Option<PathBuf>,
    clients: Option<Vec<TomlClient>>,
    authorized_fingerprints: Option<HashMap<String, String>>,
    /// old clipboard switch; clipboard sync is always on in basic mode and
    /// this value is ignored
    clipboard: Option<bool>,
    /// send files copied to the clipboard to connected devices
    /// (default: false; set true or turn on Transfer mode in Options)
    file_transfer: Option<bool>,
    /// window handoff and file drag to the other PC
    /// (default: false; set true or turn on Transfer mode in Options)
    handoff: Option<bool>,
    /// desk messages, notes and send/listen bus
    /// (default: false; set true or turn on Transfer mode in Options)
    messages: Option<bool>,
    /// phone page web server on LAN port 8787
    /// (default: false; set true or turn on Transfer mode in Options)
    phone: Option<bool>,
    /// shut Lan Mouse off after this many minutes with no peer (default: 5,
    /// 0 = never); wins over idle_shutdown_hours when set
    idle_shutdown_minutes: Option<u64>,
    /// older name for the same limit, in hours; used when
    /// idle_shutdown_minutes is not set (0 = never)
    idle_shutdown_hours: Option<u64>,
    /// largest total size, in MiB, of copied files that are sent automatically
    file_auto_limit_mb: Option<u64>,
    /// where received files are stored (default: Downloads/Lan Mouse)
    download_dir: Option<PathBuf>,
    /// map Super+Alt+F1/F2/F3 to a PC name or IP; a matching local hostname
    /// means "come back to this PC"
    switch_keys: Option<Vec<TomlSwitchKey>>,
    /// flock command door: PC name, loopback port and layer name to Lan Mouse peer mapping
    door: Option<TomlDoor>,
}

#[derive(Clone, Serialize, Deserialize, Debug, Default, PartialEq)]
struct TomlDoor {
    name: Option<String>,
    port: Option<u16>,
    peers: Option<HashMap<String, String>>,
}

#[derive(Clone, Serialize, Deserialize, Debug, Eq, PartialEq)]
struct TomlSwitchKey {
    key: String,
    peer: String,
}

#[derive(Clone, Serialize, Deserialize, Debug, Eq, PartialEq)]
struct TomlClient {
    hostname: Option<String>,
    host_name: Option<String>,
    ips: Option<Vec<IpAddr>>,
    port: Option<u16>,
    position: Option<Position>,
    activate_on_startup: Option<bool>,
    enter_hook: Option<String>,
    leave_hook: Option<String>,
}

fn clamp_clients(clients: &mut Vec<TomlClient>) {
    if clients.len() > MAX_PEERS {
        log::warn!(
            "Lan Mouse works with up to 3 PCs. Keeping the first {} clients from the config.",
            MAX_PEERS
        );
        clients.truncate(MAX_PEERS);
    }
}

impl ConfigToml {
    fn new(path: &Path) -> Result<ConfigToml, ConfigError> {
        let config = fs::read_to_string(path)?;
        let mut parsed: ConfigToml = toml::from_str(&config)?;
        if let Some(clients) = parsed.clients.as_mut() {
            clamp_clients(clients);
        }
        Ok(parsed)
    }
}

#[derive(Parser, Debug)]
#[command(author, version=build::CLAP_LONG_VERSION, about, long_about = None)]
struct Args {
    /// the listen port for lan-mouse
    #[arg(short, long)]
    port: Option<u16>,

    /// non-default config file location
    #[arg(short, long)]
    config: Option<PathBuf>,

    /// capture backend override
    #[arg(long)]
    capture_backend: Option<CaptureBackend>,

    /// emulation backend override
    #[arg(long)]
    emulation_backend: Option<EmulationBackend>,

    /// path to non-default certificate location
    #[arg(long)]
    cert_path: Option<PathBuf>,

    /// subcommands
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Clone, Debug, Eq, PartialEq)]
pub enum Command {
    /// test input emulation
    TestEmulation(TestEmulationArgs),
    /// test input capture
    TestCapture(TestCaptureArgs),
    /// Lan Mouse commandline interface
    Cli(CliArgs),
    /// run in daemon mode
    Daemon,
    /// start basic mouse and keyboard sharing (clears Transfer mode and stops window handoff)
    Start,
    /// start the mouse service when the other PC answers ping (Linux wake timer)
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    Wake,
    /// share an authorized window with the other PC
    Handoff(crate::handoff::HandoffArgs),
    /// send a small command to a named PC on the flock layer (ping, name, load)
    Door(DoorArgs),
    /// turn keyboard and mouse sharing between PCs on or off (default: off)
    Input(InputArgs),
    /// hidden layer watcher: keep the daemon running (started at login)
    #[command(hide = true)]
    LayerWatch,
    /// show where Lan Mouse is installed and how the PCs are mapped
    Status(StatusArgs),
    /// show a short message on the other PC
    Note(NoteArgs),
    /// send a typed message to another PC over the existing link
    Send(SendArgs),
    /// print a live JSON line stream of messages, links, files and handoff
    Listen(ListenArgs),
    /// list recent desk messages (sent and received notes)
    Messages(MessagesArgs),
    /// lock the mouse and keyboard to this PC (game mode)
    Game(GameArgs),
    /// turn extra multi-PC features on or off for this session (tap F1 for Options too)
    Extras(ExtrasArgs),
    /// show the Lan Mouse key sheet (F1 and SUPER+F1)
    Keys(KeysArgs),
    /// open the Options panel (game mode, transfer mode, drag process settings)
    Options(OptionsArgs),
    /// handle the global F1 hotkey (called by the desktop key binding)
    #[command(hide = true)]
    Hotkey(HotkeyArgs),
    /// move the pointer to the next connected PC, or back to this PC
    /// (Super+Alt+F2)
    Switch(SwitchArgs),
    /// list PCs on the local network (installed or not)
    Discover(DiscoverArgs),
    /// show this PC's devices, network and system summary
    Center(CenterArgs),
    /// show the phone page link (send prompts to the default agent from a phone)
    Phone(PhoneArgs),
    /// helper agent for Command Center power, Wake-on-LAN and Buffy tasks
    Helper(HelperArgs),
    /// install Lan Mouse on a PC and pair both PCs in one step
    InstallOn(InstallArgs),
    /// update Lan Mouse on a PC to this build in one step
    UpdateOn(InstallArgs),
    /// Install the Windows service.
    #[cfg(windows)]
    Install,
    /// Uninstall the Windows service.
    #[cfg(windows)]
    Uninstall,
    #[cfg(windows)]
    #[command(hide = true)]
    WinSvc,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct DoorArgs {
    /// PC name on the layer: asus, legion or chicken
    pub to: String,
    /// command: ping, name or load
    pub command: String,
    /// optional argument for the command
    pub arg: Option<String>,
    /// print one JSON line
    #[arg(long)]
    pub json: bool,
    /// wait this many seconds for the answer
    #[arg(long, default_value_t = 5)]
    pub timeout: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum InputAction {
    On,
    Off,
    Status,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct InputArgs {
    /// on, off or status (default: status)
    #[arg(value_enum, default_value = "status")]
    pub action: InputAction,
    /// print one JSON line
    #[arg(long)]
    pub json: bool,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct StatusArgs {
    /// print machine-readable JSON (schema 1) for other apps
    #[arg(long)]
    pub json: bool,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct NoteArgs {
    /// text to show on the other PC
    pub text: String,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct SendArgs {
    /// target PC name, IP or client id (default: first linked PC)
    #[arg(long)]
    pub to: Option<String>,
    /// topic name for the message
    #[arg(long)]
    pub topic: String,
    /// message text; omit or use `-` to read stdin
    pub text: Option<String>,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct ListenArgs {
    /// print JSON lines
    #[arg(long)]
    pub json: bool,
    /// only messages with this topic
    #[arg(long)]
    pub topic: Option<String>,
    /// exit 0 after the first matching line
    #[arg(long)]
    pub once: bool,
    /// exit 2 if no matching line arrives in this many seconds
    #[arg(long)]
    pub timeout: Option<u64>,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct MessagesArgs {
    /// print a JSON list for other apps
    #[arg(long)]
    pub json: bool,
    /// how many recent messages to show
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct PhoneArgs {
    /// print machine-readable JSON (url, port, agent) for other apps
    #[arg(long)]
    pub json: bool,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct DiscoverArgs {
    /// print machine-readable JSON for other apps such as BuffDeck
    #[arg(long)]
    pub json: bool,
    /// how long to wait for replies, in milliseconds
    #[arg(long, default_value_t = 1200)]
    pub timeout_ms: u64,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct InstallArgs {
    /// PC name or IP address of the target
    pub target: String,
    /// SSH or Windows user name for the admin channel
    #[arg(long)]
    pub user: Option<String>,
    /// screen edge where the target sits on this PC: left, right, top or bottom
    #[arg(long)]
    pub edge: Option<String>,
    /// force the admin channel: ssh or winrm
    #[arg(long)]
    pub transport: Option<String>,
    /// skip pairing after install (copy binary and start services only)
    #[arg(long)]
    pub no_pair: bool,
    /// print one JSON result line for other apps such as BuffDeck
    #[arg(long)]
    pub json: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ValueEnum)]
pub enum CaptureBackend {
    #[cfg(libei_capture)]
    #[serde(rename = "input-capture-portal")]
    InputCapturePortal,
    #[cfg(layer_shell_capture)]
    #[serde(rename = "layer-shell")]
    LayerShell,
    #[cfg(x11_capture)]
    #[serde(rename = "x11")]
    X11,
    #[cfg(windows)]
    #[serde(rename = "windows")]
    Windows,
    #[cfg(target_os = "macos")]
    #[serde(rename = "macos")]
    MacOs,
    #[serde(rename = "dummy")]
    Dummy,
}

impl Display for CaptureBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(libei_capture)]
            CaptureBackend::InputCapturePortal => write!(f, "input-capture-portal"),
            #[cfg(layer_shell_capture)]
            CaptureBackend::LayerShell => write!(f, "layer-shell"),
            #[cfg(x11_capture)]
            CaptureBackend::X11 => write!(f, "X11"),
            #[cfg(windows)]
            CaptureBackend::Windows => write!(f, "windows"),
            #[cfg(target_os = "macos")]
            CaptureBackend::MacOs => write!(f, "MacOS"),
            CaptureBackend::Dummy => write!(f, "dummy"),
        }
    }
}

impl From<CaptureBackend> for input_capture::Backend {
    fn from(backend: CaptureBackend) -> Self {
        match backend {
            #[cfg(libei_capture)]
            CaptureBackend::InputCapturePortal => Self::InputCapturePortal,
            #[cfg(layer_shell_capture)]
            CaptureBackend::LayerShell => Self::LayerShell,
            #[cfg(x11_capture)]
            CaptureBackend::X11 => Self::X11,
            #[cfg(windows)]
            CaptureBackend::Windows => Self::Windows,
            #[cfg(target_os = "macos")]
            CaptureBackend::MacOs => Self::MacOs,
            CaptureBackend::Dummy => Self::Dummy,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, ValueEnum)]
pub enum EmulationBackend {
    #[cfg(wlroots_emulation)]
    #[serde(rename = "wlroots")]
    Wlroots,
    #[cfg(libei_emulation)]
    #[serde(rename = "libei")]
    Libei,
    #[cfg(rdp_emulation)]
    #[serde(rename = "xdp")]
    Xdp,
    #[cfg(x11_emulation)]
    #[serde(rename = "x11")]
    X11,
    #[cfg(windows)]
    #[serde(rename = "windows")]
    Windows,
    #[cfg(target_os = "macos")]
    #[serde(rename = "macos")]
    MacOs,
    #[serde(rename = "dummy")]
    Dummy,
}

impl From<EmulationBackend> for input_emulation::Backend {
    fn from(backend: EmulationBackend) -> Self {
        match backend {
            #[cfg(wlroots_emulation)]
            EmulationBackend::Wlroots => Self::Wlroots,
            #[cfg(libei_emulation)]
            EmulationBackend::Libei => Self::Libei,
            #[cfg(rdp_emulation)]
            EmulationBackend::Xdp => Self::Xdp,
            #[cfg(x11_emulation)]
            EmulationBackend::X11 => Self::X11,
            #[cfg(windows)]
            EmulationBackend::Windows => Self::Windows,
            #[cfg(target_os = "macos")]
            EmulationBackend::MacOs => Self::MacOs,
            EmulationBackend::Dummy => Self::Dummy,
        }
    }
}

impl Display for EmulationBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(wlroots_emulation)]
            EmulationBackend::Wlroots => write!(f, "wlroots"),
            #[cfg(libei_emulation)]
            EmulationBackend::Libei => write!(f, "libei"),
            #[cfg(rdp_emulation)]
            EmulationBackend::Xdp => write!(f, "xdg-desktop-portal"),
            #[cfg(x11_emulation)]
            EmulationBackend::X11 => write!(f, "X11"),
            #[cfg(windows)]
            EmulationBackend::Windows => write!(f, "windows"),
            #[cfg(target_os = "macos")]
            EmulationBackend::MacOs => write!(f, "macos"),
            EmulationBackend::Dummy => write!(f, "dummy"),
        }
    }
}

#[derive(Debug)]
pub struct Config {
    /// command line arguments
    args: Args,
    /// path to the certificate file used
    cert_path: PathBuf,
    /// path to the config file used
    config_path: PathBuf,
    /// path to config directory (parent of above)
    config_dir: PathBuf,
    /// the (optional) toml config and it's path
    config_toml: Option<ConfigToml>,
    // filesystem watcher
    watcher: notify::RecommendedWatcher,
    // channel for filesystem events
    watch_rx: tokio::sync::mpsc::Receiver<Result<notify::Event, notify::Error>>,
}

pub struct ConfigClient {
    pub ips: HashSet<IpAddr>,
    pub hostname: Option<String>,
    pub port: u16,
    pub pos: Position,
    pub active: bool,
    pub enter_hook: Option<String>,
    pub leave_hook: Option<String>,
}

impl From<TomlClient> for ConfigClient {
    fn from(toml: TomlClient) -> Self {
        let active = toml.activate_on_startup.unwrap_or(false);
        let enter_hook = toml.enter_hook;
        let leave_hook = toml.leave_hook;
        let hostname = toml.hostname;
        let ips = HashSet::from_iter(toml.ips.into_iter().flatten());
        let port = toml.port.unwrap_or(DEFAULT_PORT);
        let pos = toml.position.unwrap_or_default();
        Self {
            ips,
            hostname,
            port,
            pos,
            active,
            enter_hook,
            leave_hook,
        }
    }
}

impl From<ConfigClient> for TomlClient {
    fn from(client: ConfigClient) -> Self {
        let hostname = client.hostname;
        let host_name = None;
        let mut ips = client.ips.into_iter().collect::<Vec<_>>();
        ips.sort();
        let ips = Some(ips);
        let port = if client.port == DEFAULT_PORT {
            None
        } else {
            Some(client.port)
        };
        let position = Some(client.pos);
        let activate_on_startup = if client.active { Some(true) } else { None };
        let enter_hook = client.enter_hook;
        let leave_hook = client.leave_hook;
        Self {
            hostname,
            host_name,
            ips,
            port,
            position,
            activate_on_startup,
            enter_hook,
            leave_hook,
        }
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error(transparent)]
    Toml(#[from] toml::de::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Var(#[from] VarError),
    #[error(transparent)]
    Watcher(#[from] notify::Error),
}

// Five keys together (including Esc) so the chord cannot fire while playing
// a game that uses WASD or other common key combinations.
const DEFAULT_RELEASE_KEYS: [scancode::Linux; 5] =
    [KeyLeftCtrl, KeyLeftShift, KeyLeftMeta, KeyLeftAlt, KeyEsc];

/// Minutes with no peer before Lan Mouse stops (default: 5; 0 = never).
const DEFAULT_IDLE_SHUTDOWN_MINUTES: u64 = 5;

/// Minutes without a peer before shutting down. `idle_shutdown_minutes` wins;
/// the older `idle_shutdown_hours` setting still works when minutes is absent.
fn idle_shutdown_minutes_value(minutes: Option<u64>, hours: Option<u64>) -> u64 {
    match (minutes, hours) {
        (Some(minutes), _) => minutes,
        (None, Some(hours)) => hours.saturating_mul(60),
        (None, None) => DEFAULT_IDLE_SHUTDOWN_MINUTES,
    }
}

impl Config {
    pub fn new() -> Result<Self, ConfigError> {
        let args = Args::parse();

        // --config <file> overrules default location
        let config_path = args
            .config
            .clone()
            .unwrap_or(default_path()?.join(CONFIG_FILE_NAME));
        let config_dir = config_path
            .parent()
            .expect("config directory")
            .to_path_buf();

        // Ensure the config directory exists and write a default config file
        // if none is present. Runs on every Config::new(), regardless of which
        // entry path (GUI main, spawned daemon, CLI, test commands) we're on,
        // so a fresh Mac never hits "No such file or directory" on config.toml
        // and notify::Watcher (which requires the dir to exist on macOS
        // FSEvents and some Linux backends) has a concrete path to watch.
        fs::create_dir_all(&config_dir)?;
        if !config_path.exists() {
            let default_toml = toml::to_string_pretty(&ConfigToml::default())
                .expect("default ConfigToml serialization cannot fail");
            fs::write(&config_path, default_toml)?;
        }

        let config_toml = match ConfigToml::new(&config_path) {
            Err(e) => {
                log::warn!("{config_path:?}: {e}");
                log::warn!("Continuing without config file ...");
                None
            }
            Ok(c) => Some(c),
        };

        // --cert-path <file> overrules default location
        let cert_path = args
            .cert_path
            .clone()
            .or(config_toml.as_ref().and_then(|c| c.cert_path.clone()))
            .unwrap_or(default_path()?.join(CERT_FILE_NAME));

        let (tx, watch_rx) = tokio::sync::mpsc::channel(16);
        let watcher = RecommendedWatcher::new(
            move |res| {
                let _ = tx.blocking_send(res);
            },
            notify::Config::default(),
        )?;
        let mut config = Config {
            args,
            cert_path,
            config_path,
            config_dir,
            config_toml,
            watcher,
            watch_rx,
        };
        config.watch()?;
        Ok(config)
    }

    fn watch(&mut self) -> Result<(), notify::Error> {
        self.watcher
            .watch(&self.config_dir, notify::RecursiveMode::NonRecursive)?;
        Ok(())
    }

    fn unwatch(&mut self) -> Result<(), notify::Error> {
        self.watcher.unwatch(&self.config_dir)?;
        Ok(())
    }

    pub async fn changed(&mut self) -> Result<(), notify::Error> {
        loop {
            let event = self.watch_rx.recv().await.expect("channel closed");
            let event = event.expect("filesystem event");
            if event.paths.contains(&self.config_path)
                && matches!(
                    event.kind,
                    EventKind::Create(_)
                        | EventKind::Modify(ModifyKind::Data(_))
                        | EventKind::Remove(_)
                )
                && self.read_from_disk()?
            {
                return Ok(());
            }
        }
    }

    /// the command to run
    pub fn command(&self) -> Option<Command> {
        self.args.command.clone()
    }

    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    /// public key fingerprints authorized for connection
    pub fn authorized_fingerprints(&self) -> HashMap<String, String> {
        self.config_toml
            .as_ref()
            .and_then(|c| c.authorized_fingerprints.clone())
            .unwrap_or_default()
    }

    /// path to certificate
    pub fn cert_path(&self) -> &Path {
        &self.cert_path
    }

    /// flock PC name, door port and layer-name to peer mapping
    pub fn door_settings(&self) -> crate::door::DoorSettings {
        let host = crate::handoff::local_name();
        let mut settings = crate::door::DoorSettings::for_host(&host);
        if let Some(door) = self.config_toml.as_ref().and_then(|c| c.door.as_ref()) {
            if let Some(name) = door
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
            {
                settings.name = name.to_ascii_lowercase();
            }
            if let Some(port) = door.port {
                if port != 0 {
                    settings.port = port;
                }
            }
            if let Some(peers) = &door.peers {
                for (name, peer) in peers {
                    let name = name.trim().to_ascii_lowercase();
                    let peer = peer.trim();
                    if !name.is_empty() && !peer.is_empty() {
                        settings.peers.insert(name, peer.to_string());
                    }
                }
            }
        }
        settings
    }

    /// Keyboard and mouse control between PCs. OFF unless the user's switch
    /// file (`input-sharing` next to the config) is on.
    pub fn input_sharing_enabled(&self) -> bool {
        crate::input::is_on_at(&self.config_path)
    }

    /// optional input-capture backend override; dummy while input sharing is off
    pub fn capture_backend(&self) -> Option<CaptureBackend> {
        if !self.input_sharing_enabled() {
            return Some(CaptureBackend::Dummy);
        }
        self.args
            .capture_backend
            .or(self.config_toml.as_ref().and_then(|c| c.capture_backend))
    }

    /// optional input-emulation backend override; dummy while input sharing is off
    pub fn emulation_backend(&self) -> Option<EmulationBackend> {
        if !self.input_sharing_enabled() {
            return Some(EmulationBackend::Dummy);
        }
        self.args
            .emulation_backend
            .or(self.config_toml.as_ref().and_then(|c| c.emulation_backend))
    }

    /// the port to use (initially)
    pub fn port(&self) -> u16 {
        self.args
            .port
            .or(self.config_toml.as_ref().and_then(|c| c.port))
            .unwrap_or(DEFAULT_PORT)
    }

    /// list of configured clients
    pub fn clients(&self) -> Vec<ConfigClient> {
        self.config_toml
            .as_ref()
            .map(|c| c.clients.clone())
            .unwrap_or_default()
            .into_iter()
            .flatten()
            .take(MAX_PEERS)
            .map(From::<TomlClient>::from)
            .collect()
    }

    /// share the clipboard with connected devices (always on in basic mode;
    /// old config values such as `clipboard = false` are ignored)
    pub fn clipboard_enabled(&self) -> bool {
        let _ = self.config_toml.as_ref().and_then(|c| c.clipboard);
        true
    }

    /// send files copied to the clipboard to connected devices (default: off)
    pub fn file_transfer_enabled(&self) -> bool {
        enabled_by_default_opt(self.config_toml.as_ref().and_then(|c| c.file_transfer))
    }

    /// window handoff and file drag (default: off)
    pub fn handoff_enabled(&self) -> bool {
        enabled_by_default_opt(self.config_toml.as_ref().and_then(|c| c.handoff))
    }

    /// desk messages and notes (default: off)
    pub fn messages_enabled(&self) -> bool {
        enabled_by_default_opt(self.config_toml.as_ref().and_then(|c| c.messages))
    }

    /// phone page web server (default: off)
    pub fn phone_enabled(&self) -> bool {
        enabled_by_default_opt(self.config_toml.as_ref().and_then(|c| c.phone))
    }

    /// minutes with no peer before Lan Mouse shuts itself off (default: 5,
    /// 0 = never); `idle_shutdown_minutes` wins over `idle_shutdown_hours`
    pub fn idle_shutdown_minutes(&self) -> u64 {
        let toml = self.config_toml.as_ref();
        idle_shutdown_minutes_value(
            toml.and_then(|c| c.idle_shutdown_minutes),
            toml.and_then(|c| c.idle_shutdown_hours),
        )
    }

    /// how long without a peer before shutting down; `None` disables it
    pub fn idle_shutdown_duration(&self) -> Option<std::time::Duration> {
        let minutes = self.idle_shutdown_minutes();
        (minutes > 0).then(|| std::time::Duration::from_secs(minutes.saturating_mul(60)))
    }

    /// largest total size, in bytes, of copied files sent automatically
    pub fn file_auto_limit(&self) -> u64 {
        self.config_toml
            .as_ref()
            .and_then(|c| c.file_auto_limit_mb)
            .unwrap_or(2048)
            .saturating_mul(1024 * 1024)
    }

    /// where received files are stored
    pub fn download_dir(&self) -> Option<PathBuf> {
        self.config_toml
            .as_ref()
            .and_then(|c| c.download_dir.clone())
    }

    /// PC mapped to a switch key (`f1`, `f2`, `f3`) in `switch_keys`
    pub fn switch_key_peer(&self, key: &str) -> Option<String> {
        switch_peer_for(
            self.config_toml
                .as_ref()
                .and_then(|config| config.switch_keys.as_deref()),
            key,
        )
    }

    /// release bind for returning control to the host
    pub fn release_bind(&self) -> Vec<scancode::Linux> {
        self.config_toml
            .as_ref()
            .and_then(|c| c.release_bind.clone())
            .unwrap_or(Vec::from_iter(DEFAULT_RELEASE_KEYS.iter().cloned()))
    }

    /// set configured clients
    pub fn set_clients(&mut self, clients: Vec<ConfigClient>) {
        if self.config_toml.is_none() {
            self.config_toml = Some(Default::default());
        }
        self.config_toml.as_mut().expect("config").clients =
            Some(clients.into_iter().map(|c| c.into()).collect::<Vec<_>>());
    }

    /// set authorized keys
    pub fn set_authorized_keys(&mut self, fingerprints: HashMap<String, String>) {
        if self.config_toml.is_none() {
            self.config_toml = Some(Default::default());
        }
        self.config_toml
            .as_mut()
            .expect("config")
            .authorized_fingerprints = Some(fingerprints);
    }

    pub fn read_from_disk(&mut self) -> Result<bool, io::Error> {
        log::info!("reading config from {:?}", self.config_path);

        let current_config = fs::read_to_string(&self.config_path)?;
        let current_config = match current_config.parse::<DocumentMut>() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("{:?} {e}", self.config_path());
                return Ok(false);
            }
        };
        let mut changed = false;
        match toml_edit::de::from_document::<ConfigToml>(current_config) {
            Ok(current_config) => {
                changed = self
                    .config_toml
                    .as_ref()
                    .is_none_or(|c| c != &current_config);
                self.config_toml.replace(current_config);
            }
            Err(e) => log::warn!("{:?} {e}", self.config_path()),
        };
        if changed {
            log::info!("config changed");
        } else {
            log::info!("config unchanged");
        }
        Ok(changed)
    }

    pub fn write_back(&mut self) -> Result<(), io::Error> {
        log::info!("writing config to {:?}", self.config_path);
        /* the new config */
        let new_config = self.config_toml.clone().unwrap_or_default();
        let new_config = toml_edit::ser::to_string_pretty(&new_config).expect("config");

        /*
         * TODO merge with current config file to preserve comments
         * => eventually we might want to split this up into clients configured
         * via the config file and clients managed through the GUI / frontend.
         * The latter should be saved to $XDG_DATA_HOME instead of $XDG_CONFIG_HOME,
         * and clients configured through .config could be made permanent.
         * For now we just override the config file.
         */

        let _ = self.unwatch();
        /* write new config to file */
        if let Some(p) = self.config_path().parent() {
            fs::create_dir_all(p)?;
        }
        {
            let mut f = File::create(self.config_path())?;
            f.write_all(new_config.as_bytes())?;
            f.sync_all()?;
        }

        let _ = self.watch();

        Ok(())
    }
}

fn enabled_by_default_opt(value: Option<bool>) -> bool {
    value.unwrap_or(false)
}

fn switch_peer_for(switch_keys: Option<&[TomlSwitchKey]>, key: &str) -> Option<String> {
    let key = key.trim();
    switch_keys?
        .iter()
        .find(|mapping| mapping.key.trim().eq_ignore_ascii_case(key))
        .map(|mapping| mapping.peer.trim().to_string())
        .filter(|peer| !peer.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_features_default_off() {
        let defaults = ConfigToml::default();
        assert_eq!(defaults.file_transfer, None);
        assert_eq!(defaults.handoff, None);
        assert_eq!(defaults.messages, None);
        assert_eq!(defaults.phone, None);
        assert_eq!(defaults.clipboard, None);
        assert!(!enabled_by_default_opt(defaults.file_transfer));
        assert!(!enabled_by_default_opt(defaults.handoff));
        assert!(!enabled_by_default_opt(defaults.messages));
        assert!(!enabled_by_default_opt(defaults.phone));
        assert!(enabled_by_default_opt(Some(true)));
    }

    #[test]
    fn idle_shutdown_defaults_to_five_minutes_and_reads_old_hours() {
        assert_eq!(idle_shutdown_minutes_value(None, None), 5);
        assert_eq!(idle_shutdown_minutes_value(Some(0), None), 0);
        assert_eq!(idle_shutdown_minutes_value(Some(12), Some(2)), 12);
        assert_eq!(idle_shutdown_minutes_value(None, Some(2)), 120);
        assert_eq!(idle_shutdown_minutes_value(None, Some(0)), 0);
    }

    fn client(host: &str) -> TomlClient {
        TomlClient {
            hostname: Some(host.into()),
            host_name: None,
            ips: None,
            port: None,
            position: Some(Position::Left),
            activate_on_startup: Some(true),
            enter_hook: None,
            leave_hook: None,
        }
    }

    #[test]
    fn switch_keys_map_f1_f2_f3_to_pcs() {
        let parsed: ConfigToml = toml::from_str(
            r#"
            switch_keys = [
              { key = "f1", peer = "bindles-alienware-aurorar13" },
              { key = "F2", peer = "ASUS-TUF-Z790" },
              { key = "f3", peer = "buffy-legion" },
            ]
            "#,
        )
        .unwrap();
        let keys = parsed.switch_keys.as_deref();
        assert_eq!(
            switch_peer_for(keys, "F1").as_deref(),
            Some("bindles-alienware-aurorar13")
        );
        assert_eq!(
            switch_peer_for(keys, "f2").as_deref(),
            Some("ASUS-TUF-Z790")
        );
        assert_eq!(switch_peer_for(keys, "f3").as_deref(), Some("buffy-legion"));
        assert_eq!(switch_peer_for(keys, "f4"), None);
    }

    #[test]
    fn client_list_is_capped_at_three_pcs_total() {
        let mut clients = vec![client("a"), client("b"), client("c")];
        clamp_clients(&mut clients);
        assert_eq!(clients.len(), 2);
        assert_eq!(clients[0].hostname.as_deref(), Some("a"));
        assert_eq!(clients[1].hostname.as_deref(), Some("b"));
    }
}
