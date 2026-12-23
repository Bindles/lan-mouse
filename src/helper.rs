//! Small helper agent for Command Center power and Buffy tasks.
//!
//! Run `lan-mouse helper serve --token <token>` on each managed PC. The
//! helper listens on LAN TCP 4244 (token required for every request), can
//! arm an idle auto-shutdown rule, shut down, restart or cancel a shutdown,
//! and runs Buffy prompts with live status and output.
//!
//! Safety: auto-shutdown only runs while armed by the Command Center power
//! gate, never for a PC marked `never_shutdown`, never while the PC is in
//! use or a Buffy task is running, and only after the OS reports enough idle
//! time. Every manual shutdown is refused while a Buffy task runs.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use clap::{Args as ClapArgs, Subcommand};
use lan_mouse_center::power::{
    self, HelperCall, HelperConfig, HelperReply, HelperRequest, MAX_PROMPT_BYTES,
    MAX_REQUEST_BYTES, ShutdownMode,
};

const MAX_OUTPUT_BYTES: usize = 32 * 1024;
const MAX_CONNECTIONS: usize = 16;
const MONITOR_INTERVAL: Duration = Duration::from_secs(5);

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct HelperArgs {
    #[command(subcommand)]
    pub action: HelperAction,
}

#[derive(Subcommand, Clone, Debug, Eq, PartialEq)]
pub enum HelperAction {
    /// Run the helper agent in the foreground for Command Center power and Buffy tasks
    Serve(HelperServeArgs),
    /// Show helper configuration and whether the helper is listening
    Status(HelperStatusArgs),
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct HelperServeArgs {
    /// LAN TCP port (default 4244, saved in helper.toml)
    #[arg(long)]
    pub port: Option<u16>,
    /// Shared token from Command Center (saved in helper.toml, mode 0600)
    #[arg(long)]
    pub token: Option<String>,
    /// Command that accepts a Buffy prompt as its last argument
    #[arg(long)]
    pub agent_cmd: Option<String>,
    /// Working folder for the Buffy prompt command
    #[arg(long)]
    pub work_dir: Option<String>,
    /// Bind address (default 0.0.0.0)
    #[arg(long)]
    pub bind: Option<String>,
    /// Simulate shutdowns and restarts without running OS power commands (tests)
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(ClapArgs, Clone, Debug, Eq, PartialEq)]
pub struct HelperStatusArgs {
    /// Print machine-readable JSON
    #[arg(long)]
    pub json: bool,
    /// Print the helper token so it can be copied to Command Center
    #[arg(long)]
    pub show_token: bool,
}

pub fn run(args: HelperArgs, config_dir: &Path) -> Result<(), String> {
    match args.action {
        HelperAction::Serve(args) => serve_cli(config_dir, args),
        HelperAction::Status(args) => status_cli(config_dir, args),
    }
}

fn serve_cli(config_dir: &Path, args: HelperServeArgs) -> Result<(), String> {
    let mut cfg = power::load_or_create_helper_config(config_dir)?;
    if let Some(port) = args.port {
        if port == 0 {
            return Err("helper port must not be 0".into());
        }
        cfg.port = port;
    }
    if let Some(token) = args.token {
        let token = token.trim();
        if !power::valid_token(token) {
            return Err("helper token must be at least 8 letters, digits, - or _".into());
        }
        cfg.token = token.to_string();
    }
    if let Some(cmd) = args.agent_cmd {
        cfg.agent_cmd = cmd.trim().to_string();
    }
    if let Some(dir) = args.work_dir {
        cfg.work_dir = dir.trim().to_string();
    }
    if let Some(bind) = args.bind {
        let bind = bind.trim();
        if bind.is_empty() {
            return Err("helper bind address must not be empty".into());
        }
        cfg.bind = bind.to_string();
    }
    if args.dry_run {
        cfg.dry_run = true;
    }
    power::save_helper_config(config_dir, &cfg)?;

    let shared = Arc::new(Shared::new(cfg.clone(), config_dir.to_path_buf()));
    let listener = TcpListener::bind((cfg.bind.as_str(), cfg.port))
        .map_err(|e| format!("helper cannot listen on {}:{}: {e}", cfg.bind, cfg.port))?;
    let addr = listener
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| format!("{}:{}", cfg.bind, cfg.port));
    println!(
        "Lan Mouse helper listening on {addr}{}",
        if cfg.dry_run {
            " (dry run: no real shutdowns)"
        } else {
            ""
        }
    );
    println!("Name: {}", shared.name);
    println!("Buffy prompt command: {}", agent_label(&cfg));
    println!(
        "Token: loaded from {} (use `lan-mouse helper status --show-token` to view it)",
        power::helper_config_path(config_dir).display()
    );
    println!("Keep the helper token private. Stop with Ctrl+C.");
    log::info!("helper listening on {addr} (dry_run={})", cfg.dry_run);

    {
        let monitor = shared.clone();
        let _ = thread::Builder::new()
            .name("helper-monitor".into())
            .spawn(move || {
                loop {
                    thread::sleep(MONITOR_INTERVAL);
                    monitor_tick(&monitor);
                }
            });
    }
    serve_listener(listener, shared);
    Ok(())
}

fn status_cli(config_dir: &Path, args: HelperStatusArgs) -> Result<(), String> {
    let cfg = power::load_or_create_helper_config(config_dir)?;
    let reply = power::call(
        "127.0.0.1",
        cfg.port,
        &cfg.token,
        &HelperRequest::Hello,
        Duration::from_millis(700),
    );
    if args.json {
        let value = serde_json::json!({
            "config": power::helper_config_path(config_dir).display().to_string(),
            "port": cfg.port,
            "token": if args.show_token { Some(cfg.token.clone()) } else { None },
            "agent_cmd": agent_label(&cfg),
            "dry_run": cfg.dry_run,
            "reachable": reply.as_ref().map(|r| r.ok).unwrap_or(false),
            "reply": reply.as_ref().ok(),
            "error": reply.as_ref().err(),
        });
        println!(
            "{}",
            serde_json::to_string(&value).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!(
        "Helper config: {}",
        power::helper_config_path(config_dir).display()
    );
    println!("Port: {} ({})", cfg.port, cfg.bind);
    println!("Buffy prompt command: {}", agent_label(&cfg));
    if cfg.dry_run {
        println!("Mode: dry run (no real shutdowns)");
    }
    if args.show_token {
        println!("Token: {}", cfg.token);
    }
    match reply {
        Ok(r) if r.ok => {
            println!(
                "Helper: online ({}, {}) - armed: {}, auto: {} min, tasks running: {}, pending: {}",
                r.name,
                r.os,
                if r.armed { "yes" } else { "no" },
                if r.never_shutdown {
                    "never".to_string()
                } else {
                    r.auto_minutes.to_string()
                },
                r.tasks_running,
                r.pending.as_deref().unwrap_or("none")
            );
        }
        Ok(r) => println!("Helper: refused request ({})", r.message),
        Err(e) => println!("Helper: not reachable ({e})"),
    }
    Ok(())
}

fn local_name() -> String {
    for key in ["LAN_MOUSE_NAME", "HOSTNAME", "COMPUTERNAME"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if !value.is_empty() {
                return value.to_string();
            }
        }
    }
    #[cfg(target_os = "linux")]
    if let Ok(host) = fs::read_to_string("/proc/sys/kernel/hostname") {
        let host = host.trim();
        if !host.is_empty() {
            return host.to_string();
        }
    }
    "this PC".to_string()
}

struct Task {
    id: String,
    status: Mutex<String>,
    output: Mutex<String>,
    exit_code: Mutex<Option<i32>>,
}

impl Task {
    fn new(id: String, _prompt: String) -> Self {
        Self {
            id,
            status: Mutex::new("queued".into()),
            output: Mutex::new(String::new()),
            exit_code: Mutex::new(None),
        }
    }

    fn snapshot(&self) -> (String, String, Option<i32>) {
        let status = self.status.lock().map(|s| s.clone()).unwrap_or_default();
        let output = self.output.lock().map(|s| s.clone()).unwrap_or_default();
        let exit_code = self.exit_code.lock().map(|c| *c).unwrap_or(None);
        (status, output, exit_code)
    }
}

#[allow(dead_code)]
struct Pending {
    mode: ShutdownMode,
    reason: String,
    auto: bool,
    deadline: Instant,
    delay_secs: u64,
}

struct Inner {
    armed: bool,
    auto_minutes: u32,
    never_shutdown: bool,
    in_use: bool,
    pending: Option<Pending>,
    tasks: BTreeMap<String, Arc<Task>>,
    next_task: u64,
}

impl Inner {
    fn tasks_running(&self) -> u32 {
        self.tasks
            .values()
            .filter(|task| {
                task.status
                    .lock()
                    .map(|s| *s == "queued" || *s == "running")
                    .unwrap_or(false)
            })
            .count() as u32
    }
}

struct Shared {
    #[allow(dead_code)]
    dir: PathBuf,
    cfg: HelperConfig,
    name: String,
    inner: Mutex<Inner>,
}

impl Shared {
    fn new(cfg: HelperConfig, dir: PathBuf) -> Self {
        Self {
            dir,
            cfg,
            name: local_name(),
            inner: Mutex::new(Inner {
                armed: false,
                auto_minutes: 0,
                never_shutdown: false,
                in_use: false,
                pending: None,
                tasks: BTreeMap::new(),
                next_task: 1,
            }),
        }
    }

    fn base_reply(&self, inner: &Inner) -> HelperReply {
        HelperReply {
            ok: true,
            name: self.name.clone(),
            os: std::env::consts::OS.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            agent: agent_label(&self.cfg),
            idle_secs: os_idle_secs(),
            armed: inner.armed,
            auto_minutes: inner.auto_minutes,
            never_shutdown: inner.never_shutdown,
            in_use: inner.in_use,
            tasks_running: inner.tasks_running(),
            pending: inner
                .pending
                .as_ref()
                .map(|p| if p.auto { "auto" } else { "manual" }.to_string()),
            pending_secs: inner.pending.as_ref().map(|p| {
                p.deadline
                    .saturating_duration_since(Instant::now())
                    .as_secs()
            }),
            ..Default::default()
        }
    }
}

fn error_reply(message: impl Into<String>) -> HelperReply {
    HelperReply {
        ok: false,
        message: message.into(),
        ..Default::default()
    }
}

/// Parse a command line into program and arguments. Single and double quotes
/// group words; backslashes stay literal so Windows paths work.
fn split_command(text: &str) -> Result<(String, Vec<String>), String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut single = false;
    let mut double = false;
    for c in text.chars() {
        match c {
            '\'' if !double => {
                single = !single;
                in_word = true;
            }
            '"' if !single => {
                double = !double;
                in_word = true;
            }
            c if c.is_whitespace() && !single && !double => {
                if in_word {
                    words.push(std::mem::take(&mut current));
                    in_word = false;
                }
            }
            c => {
                current.push(c);
                in_word = true;
            }
        }
    }
    if single || double {
        return Err("agent command has an unclosed quote".into());
    }
    if in_word {
        words.push(current);
    }
    let program = words
        .first()
        .cloned()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| "agent command is empty".to_string())?;
    Ok((program, words.into_iter().skip(1).collect()))
}

fn find_in_path(program: &str) -> Option<PathBuf> {
    if program.contains('/') || program.contains('\\') {
        let path = PathBuf::from(program);
        return path.is_file().then_some(path);
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(program);
        if cand.is_file() {
            return Some(cand);
        }
        #[cfg(windows)]
        {
            let exe = dir.join(format!("{program}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

fn agent_label(cfg: &HelperConfig) -> String {
    let custom = cfg.agent_cmd.trim();
    if !custom.is_empty() {
        return custom.to_string();
    }
    if find_in_path("buffy").is_some() {
        return "buffy".to_string();
    }
    #[cfg(target_os = "linux")]
    if find_in_path("omarchy").is_some() {
        return "Omarchy default agent (omarchy agent prompt)".to_string();
    }
    "no prompt command set".to_string()
}

fn agent_command(cfg: &HelperConfig, prompt: &str) -> Result<(String, Vec<String>), String> {
    let custom = cfg.agent_cmd.trim();
    if !custom.is_empty() {
        let (program, mut args) = split_command(custom)?;
        args.push(prompt.to_string());
        return Ok((program, args));
    }
    if find_in_path("buffy").is_some() {
        return Ok(("buffy".to_string(), vec![prompt.to_string()]));
    }
    #[cfg(target_os = "linux")]
    if find_in_path("omarchy").is_some() {
        return Ok((
            "omarchy".to_string(),
            vec!["agent".into(), "prompt".into(), prompt.to_string()],
        ));
    }
    let _ = cfg;
    Err("No Buffy prompt command is set on this PC. Start the helper with `--agent-cmd` set to a command that accepts the prompt as its last argument.".into())
}

fn validate_prompt(prompt: &str) -> Result<String, String> {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err("Type a prompt first.".into());
    }
    if prompt.len() > MAX_PROMPT_BYTES {
        return Err(format!(
            "Prompt is too long. Keep it under {MAX_PROMPT_BYTES} bytes."
        ));
    }
    Ok(prompt.to_string())
}

fn append_output(task: &Task, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Ok(mut output) = task.output.lock() {
        if output.len() >= MAX_OUTPUT_BYTES {
            return;
        }
        let room = MAX_OUTPUT_BYTES - output.len();
        let mut end = text.len().min(room);
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        output.push_str(&text[..end]);
        if output.len() >= MAX_OUTPUT_BYTES {
            output.push_str("\n[output truncated]");
        }
    }
}

fn read_pipe(mut pipe: impl Read, task: Arc<Task>) {
    let mut buf = [0u8; 1024];
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let text = String::from_utf8_lossy(&buf[..n]);
                append_output(&task, &text);
            }
            Err(_) => break,
        }
    }
}

fn start_prompt_task(shared: &Arc<Shared>, prompt: &str) -> HelperReply {
    let (program, args) = match agent_command(&shared.cfg, prompt) {
        Ok(cmd) => cmd,
        Err(message) => return error_reply(message),
    };
    let mut inner = match shared.inner.lock() {
        Ok(inner) => inner,
        Err(_) => return error_reply("helper state is locked"),
    };
    if inner.tasks_running() > 0 {
        return error_reply(format!(
            "A Buffy task is still running on {}. Wait for it to finish.",
            shared.name
        ));
    }
    let mut cancelled_pending = false;
    if inner.pending.take().is_some() {
        cancelled_pending = true;
    }
    let id = format!("t{}", inner.next_task);
    inner.next_task = inner.next_task.saturating_add(1);
    let task = Arc::new(Task::new(id.clone(), prompt.to_string()));
    let mut command = Command::new(&program);
    command
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let work_dir = shared.cfg.work_dir.trim();
    if !work_dir.is_empty() {
        command.current_dir(work_dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            if cancelled_pending {
                let _ = cancel_os_shutdown(shared.cfg.dry_run);
            }
            return error_reply(format!("Could not start Buffy on {}: {e}", shared.name));
        }
    };
    if let Ok(mut status) = task.status.lock() {
        *status = "running".into();
    }
    inner.tasks.insert(id.clone(), Arc::clone(&task));
    // Keep the map small: drop finished tasks beyond the newest eight.
    if inner.tasks.len() > 8 {
        let old: Vec<String> = inner
            .tasks
            .iter()
            .filter(|(_, t)| {
                t.status
                    .lock()
                    .map(|s| *s == "done" || *s == "error")
                    .unwrap_or(false)
            })
            .map(|(k, _)| k.clone())
            .take(inner.tasks.len().saturating_sub(8))
            .collect();
        for k in old {
            inner.tasks.remove(&k);
        }
    }
    let mut readers = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let t = Arc::clone(&task);
        readers.push(thread::spawn(move || read_pipe(stdout, t)));
    }
    if let Some(stderr) = child.stderr.take() {
        let t = Arc::clone(&task);
        readers.push(thread::spawn(move || read_pipe(stderr, t)));
    }
    let wait_task = Arc::clone(&task);
    let name = shared.name.clone();
    let _ = thread::Builder::new()
        .name("helper-prompt".into())
        .spawn(move || {
            let result = wait_child(&mut child);
            for reader in readers {
                let _ = reader.join();
            }
            let (status, code) = match result {
                Ok(code) if code == 0 => ("done", Some(code)),
                Ok(code) => ("error", Some(code)),
                Err(_) => ("error", None),
            };
            if let Ok(mut slot) = wait_task.exit_code.lock() {
                *slot = code;
            }
            if let Ok(mut slot) = wait_task.status.lock() {
                *slot = status.into();
            }
            log::info!(
                "helper prompt {} finished on {name}: {status}",
                wait_task.id
            );
        });
    let mut reply = shared.base_reply(&inner);
    reply.message = if cancelled_pending {
        format!(
            "Pending shutdown cancelled. Buffy prompt sent to {}.",
            shared.name
        )
    } else {
        format!("Buffy prompt sent to {}.", shared.name)
    };
    reply.task_id = id;
    reply.status = "running".into();
    reply
}

fn wait_child(child: &mut Child) -> std::io::Result<i32> {
    let status = child.wait()?;
    Ok(status.code().unwrap_or(1))
}

fn schedule_os_shutdown(mode: ShutdownMode, dry_run: bool) -> Result<u64, String> {
    #[cfg(windows)]
    {
        let delay = 30u64;
        if !dry_run {
            let arg = match mode {
                ShutdownMode::Poweroff => "/s",
                ShutdownMode::Restart => "/r",
            };
            let out = Command::new("shutdown")
                .args([arg, "/t", "30", "/c", "Lan Mouse Command Center"])
                .output()
                .map_err(|e| format!("shutdown: {e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!("shutdown failed: {}", err.trim()));
            }
        }
        Ok(delay)
    }
    #[cfg(target_os = "linux")]
    {
        let delay = 60u64;
        if !dry_run {
            let flag = match mode {
                ShutdownMode::Poweroff => "-P",
                ShutdownMode::Restart => "-r",
            };
            let out = Command::new("shutdown")
                .args([flag, "+1"])
                .output()
                .map_err(|e| format!("shutdown: {e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!("shutdown failed: {}", err.trim()));
            }
        }
        Ok(delay)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (mode, dry_run);
        Err("shutdown and restart are supported on Linux and Windows".into())
    }
}

fn cancel_os_shutdown(dry_run: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        if !dry_run {
            let out = Command::new("shutdown")
                .arg("/a")
                .output()
                .map_err(|e| format!("shutdown cancel: {e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!("could not cancel shutdown: {}", err.trim()));
            }
        }
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        if !dry_run {
            let out = Command::new("shutdown")
                .arg("-c")
                .output()
                .map_err(|e| format!("shutdown cancel: {e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!("could not cancel shutdown: {}", err.trim()));
            }
        }
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = dry_run;
        Err("cancelling a shutdown is supported on Linux and Windows".into())
    }
}

/// Auto-shutdown is allowed only when every safety condition holds.
fn auto_shutdown_allowed(
    armed: bool,
    auto_minutes: u32,
    never_shutdown: bool,
    in_use: bool,
    tasks_running: u32,
    idle_secs: Option<u64>,
) -> bool {
    armed
        && !never_shutdown
        && auto_minutes > 0
        && !in_use
        && tasks_running == 0
        && idle_secs.is_some_and(|idle| idle >= u64::from(auto_minutes) * 60)
}

fn monitor_tick(shared: &Arc<Shared>) -> Option<String> {
    let idle = os_idle_secs();
    let mut inner = shared.inner.lock().ok()?;
    if let Some(pending) = &inner.pending {
        if shared.cfg.dry_run && pending.deadline <= Instant::now() {
            inner.pending = None;
        } else {
            return None;
        }
    }
    let allowed = auto_shutdown_allowed(
        inner.armed,
        inner.auto_minutes,
        inner.never_shutdown,
        inner.in_use,
        inner.tasks_running(),
        idle,
    );
    if !allowed {
        return None;
    }
    match schedule_os_shutdown(ShutdownMode::Poweroff, shared.cfg.dry_run) {
        Ok(delay) => {
            inner.pending = Some(Pending {
                mode: ShutdownMode::Poweroff,
                reason: "idle auto-shutdown".into(),
                auto: true,
                deadline: Instant::now() + Duration::from_secs(delay),
                delay_secs: delay,
            });
            let message = format!(
                "{} idle for {} min; auto-shutdown scheduled in {}s",
                shared.name, inner.auto_minutes, delay
            );
            log::info!("{message}");
            Some(message)
        }
        Err(e) => {
            log::warn!("auto-shutdown failed: {e}");
            None
        }
    }
}

fn parse_idle_hint(text: &str) -> Option<bool> {
    for line in text.lines() {
        if let Some(value) = line.trim().strip_prefix("IdleHint=") {
            return match value.trim() {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            };
        }
    }
    None
}

fn parse_xprintidle(text: &str) -> Option<u64> {
    text.trim().parse::<u64>().ok().map(|ms| ms / 1000)
}

#[cfg(target_os = "linux")]
fn os_idle_secs() -> Option<u64> {
    if std::env::var_os("DISPLAY").is_some() {
        if let Ok(out) = Command::new("xprintidle").output() {
            if out.status.success() {
                if let Some(secs) = parse_xprintidle(&String::from_utf8_lossy(&out.stdout)) {
                    return Some(secs);
                }
            }
        }
    }
    let out = Command::new("loginctl")
        .args(["show-session", "self", "-p", "IdleHint"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    match parse_idle_hint(&String::from_utf8_lossy(&out.stdout))? {
        true => Some(24 * 3600),
        false => Some(0),
    }
}

#[cfg(windows)]
fn os_idle_secs() -> Option<u64> {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            return None;
        }
        let tick = GetTickCount();
        Some(u64::from(tick.wrapping_sub(info.dwTime) / 1000))
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
fn os_idle_secs() -> Option<u64> {
    None
}

fn process_call(shared: &Arc<Shared>, call: HelperCall) -> HelperReply {
    if !power::token_matches(&shared.cfg.token, &call.token) {
        return error_reply("Wrong token");
    }
    match call.request {
        HelperRequest::Hello => {
            let inner = match shared.inner.lock() {
                Ok(inner) => inner,
                Err(_) => return error_reply("helper state is locked"),
            };
            let mut reply = shared.base_reply(&inner);
            reply.message = format!("Helper online on {}", shared.name);
            reply
        }
        HelperRequest::Arm {
            auto_minutes,
            never_shutdown,
            in_use,
        } => {
            let mut cancel_auto = false;
            let reply = {
                let mut inner = match shared.inner.lock() {
                    Ok(inner) => inner,
                    Err(_) => return error_reply("helper state is locked"),
                };
                inner.armed = true;
                inner.auto_minutes = auto_minutes.min(24 * 60);
                inner.never_shutdown = never_shutdown;
                inner.in_use = in_use;
                if inner.pending.as_ref().is_some_and(|p| p.auto)
                    && (never_shutdown || in_use || auto_minutes == 0)
                {
                    inner.pending = None;
                    cancel_auto = true;
                }
                let mut reply = shared.base_reply(&inner);
                reply.message = if never_shutdown || auto_minutes == 0 {
                    format!("Auto-shutdown is off for {}.", shared.name)
                } else if in_use {
                    format!(
                        "Auto-shutdown armed at {} min, paused while {} is in use.",
                        inner.auto_minutes, shared.name
                    )
                } else {
                    format!(
                        "Auto-shutdown armed: {} min idle on {}.",
                        inner.auto_minutes, shared.name
                    )
                };
                reply
            };
            if cancel_auto {
                let _ = cancel_os_shutdown(shared.cfg.dry_run);
            }
            reply
        }
        HelperRequest::Disarm => {
            let had_auto = {
                let mut inner = match shared.inner.lock() {
                    Ok(inner) => inner,
                    Err(_) => return error_reply("helper state is locked"),
                };
                inner.armed = false;
                inner.auto_minutes = 0;
                inner.in_use = false;
                if inner.pending.as_ref().is_some_and(|p| p.auto) {
                    inner.pending = None;
                    true
                } else {
                    false
                }
            };
            if had_auto {
                let _ = cancel_os_shutdown(shared.cfg.dry_run);
            }
            let inner = match shared.inner.lock() {
                Ok(inner) => inner,
                Err(_) => return error_reply("helper state is locked"),
            };
            let mut reply = shared.base_reply(&inner);
            reply.message = format!("Auto-shutdown disarmed on {}.", shared.name);
            reply
        }
        HelperRequest::Shutdown { mode, reason } => {
            let mut inner = match shared.inner.lock() {
                Ok(inner) => inner,
                Err(_) => return error_reply("helper state is locked"),
            };
            if inner.tasks_running() > 0 {
                let msg = format!(
                    "A Buffy task is still running on {}. Shutdown cancelled.",
                    shared.name
                );
                log::warn!("{msg}");
                let mut reply = shared.base_reply(&inner);
                reply.ok = false;
                reply.message = msg;
                return reply;
            }
            if inner.pending.is_some() {
                let mut reply = shared.base_reply(&inner);
                reply.ok = false;
                reply.message = "A shutdown is already pending. Cancel it first.".into();
                return reply;
            }
            let delay = match schedule_os_shutdown(mode, shared.cfg.dry_run) {
                Ok(delay) => delay,
                Err(e) => return error_reply(e),
            };
            let reason = if reason.trim().is_empty() {
                "Command Center".to_string()
            } else {
                reason
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(120)
                    .collect()
            };
            inner.pending = Some(Pending {
                mode,
                reason: reason.clone(),
                auto: false,
                deadline: Instant::now() + Duration::from_secs(delay),
                delay_secs: delay,
            });
            log::info!(
                "helper {} requested on {} ({}s, reason: {reason})",
                mode.verb(),
                shared.name,
                delay
            );
            let mut reply = shared.base_reply(&inner);
            reply.message = match mode {
                ShutdownMode::Poweroff => format!(
                    "Shutdown scheduled on {} in {delay}s. Use Cancel shutdown to stop it.",
                    shared.name
                ),
                ShutdownMode::Restart => format!(
                    "Restart scheduled on {} in {delay}s. Use Cancel shutdown to stop it.",
                    shared.name
                ),
            };
            reply
        }
        HelperRequest::Cancel => {
            let mut inner = match shared.inner.lock() {
                Ok(inner) => inner,
                Err(_) => return error_reply("helper state is locked"),
            };
            let had = inner.pending.take();
            if had.is_some() {
                if let Err(e) = cancel_os_shutdown(shared.cfg.dry_run) {
                    inner.pending = had;
                    return error_reply(e);
                }
            }
            let mut reply = shared.base_reply(&inner);
            reply.message = if had.is_some() {
                format!("Pending shutdown cancelled on {}.", shared.name)
            } else {
                format!("No shutdown is pending on {}.", shared.name)
            };
            reply
        }
        HelperRequest::Prompt { prompt } => {
            let prompt = match validate_prompt(&prompt) {
                Ok(prompt) => prompt,
                Err(message) => return error_reply(message),
            };
            start_prompt_task(shared, &prompt)
        }
        HelperRequest::Task { task_id } => {
            let task = {
                let inner = match shared.inner.lock() {
                    Ok(inner) => inner,
                    Err(_) => return error_reply("helper state is locked"),
                };
                inner.tasks.get(&task_id).cloned()
            };
            let Some(task) = task else {
                return error_reply("Unknown task");
            };
            let (status, output, exit_code) = task.snapshot();
            let inner = match shared.inner.lock() {
                Ok(inner) => inner,
                Err(_) => return error_reply("helper state is locked"),
            };
            let mut reply = shared.base_reply(&inner);
            reply.message = format!("Task {} on {}: {status}", task.id, shared.name);
            reply.task_id = task.id.clone();
            reply.status = status;
            reply.output = output;
            reply.exit_code = exit_code;
            reply
        }
    }
}

fn serialize_reply(reply: &HelperReply) -> String {
    serde_json::to_string(reply)
        .unwrap_or_else(|_| r#"{"ok":false,"message":"could not encode helper reply"}"#.to_string())
}

fn dispatch_line(shared: &Arc<Shared>, line: &str) -> String {
    let call = match serde_json::from_str::<HelperCall>(line) {
        Ok(call) => call,
        Err(_) => return serialize_reply(&error_reply("Bad helper request")),
    };
    serialize_reply(&process_call(shared, call))
}

fn handle_conn(mut stream: TcpStream, shared: &Arc<Shared>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let Ok(read_side) = stream.try_clone() else {
        return;
    };
    let mut reader = std::io::BufReader::new(read_side.take(MAX_REQUEST_BYTES as u64 + 1));
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.is_empty() {
        return;
    }
    let reply = if line.len() > MAX_REQUEST_BYTES || !line.ends_with('\n') {
        serialize_reply(&error_reply("Helper request is too large"))
    } else {
        dispatch_line(shared, line.trim())
    };
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.write_all(b"\n");
    let _ = stream.flush();
}

fn serve_listener(listener: TcpListener, shared: Arc<Shared>) {
    let active = Arc::new(AtomicUsize::new(0));
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let used = active.fetch_add(1, Ordering::SeqCst);
                if used >= MAX_CONNECTIONS {
                    active.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let shared = Arc::clone(&shared);
                let worker_active = Arc::clone(&active);
                let worker = thread::Builder::new()
                    .name("helper-conn".into())
                    .spawn(move || {
                        handle_conn(stream, &shared);
                        worker_active.fetch_sub(1, Ordering::SeqCst);
                    });
                if worker.is_err() {
                    active.fetch_sub(1, Ordering::SeqCst);
                }
            }
            Err(e) => {
                log::warn!("helper accept: {e}");
                thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_shared(dry_run: bool, agent_cmd: &str) -> Arc<Shared> {
        Arc::new(Shared::new(
            HelperConfig {
                token: "testtoken".into(),
                agent_cmd: agent_cmd.into(),
                dry_run,
                ..HelperConfig::default()
            },
            std::env::temp_dir(),
        ))
    }

    fn call(shared: &Arc<Shared>, request: HelperRequest) -> HelperReply {
        process_call(
            shared,
            HelperCall {
                token: "testtoken".into(),
                request,
            },
        )
    }

    fn call_bad_token(shared: &Arc<Shared>, request: HelperRequest) -> HelperReply {
        process_call(
            shared,
            HelperCall {
                token: "wrongtoken".into(),
                request,
            },
        )
    }

    #[test]
    fn split_command_handles_quotes_and_windows_paths() {
        assert_eq!(
            split_command("omarchy agent prompt").unwrap(),
            ("omarchy".into(), vec!["agent".into(), "prompt".into()])
        );
        assert_eq!(
            split_command(r#""C:\Program Files\Buffy\buffy.exe" --fast"#).unwrap(),
            (
                r"C:\Program Files\Buffy\buffy.exe".into(),
                vec!["--fast".into()]
            )
        );
        assert_eq!(
            split_command("sh -c 'echo hi'").unwrap(),
            ("sh".into(), vec!["-c".into(), "echo hi".into()])
        );
        assert!(split_command("  ").is_err());
        assert!(split_command("'unclosed").is_err());
    }

    #[test]
    fn idle_parsers_work() {
        assert_eq!(parse_idle_hint("IdleHint=yes\n"), Some(true));
        assert_eq!(parse_idle_hint("IdleHint=no\n"), Some(false));
        assert_eq!(parse_idle_hint("IdleHint=maybe\n"), None);
        assert_eq!(parse_xprintidle("12345\n"), Some(12));
        assert_eq!(parse_xprintidle("bad"), None);
    }

    #[test]
    fn auto_shutdown_requires_every_safety_check() {
        assert!(auto_shutdown_allowed(true, 5, false, false, 0, Some(300)));
        assert!(!auto_shutdown_allowed(false, 5, false, false, 0, Some(300)));
        assert!(!auto_shutdown_allowed(true, 5, false, false, 0, Some(299)));
        assert!(!auto_shutdown_allowed(true, 5, true, false, 0, Some(300)));
        assert!(!auto_shutdown_allowed(true, 5, false, true, 0, Some(300)));
        assert!(!auto_shutdown_allowed(true, 5, false, false, 1, Some(300)));
        assert!(!auto_shutdown_allowed(true, 5, false, false, 0, None));
        assert!(!auto_shutdown_allowed(true, 0, false, false, 0, Some(300)));
    }

    #[test]
    fn helper_requires_token_and_reports_arm_state() {
        let shared = make_shared(true, "");
        let bad = call_bad_token(&shared, HelperRequest::Hello);
        assert!(!bad.ok);
        assert_eq!(bad.message, "Wrong token");
        let hello = call(&shared, HelperRequest::Hello);
        assert!(hello.ok);
        assert!(!hello.armed);
        assert_eq!(hello.tasks_running, 0);
        let armed = call(
            &shared,
            HelperRequest::Arm {
                auto_minutes: 5,
                never_shutdown: false,
                in_use: false,
            },
        );
        assert!(armed.ok);
        assert!(armed.armed);
        assert_eq!(armed.auto_minutes, 5);
        assert!(armed.message.contains("5 min"));
        let paused = call(
            &shared,
            HelperRequest::Arm {
                auto_minutes: 5,
                never_shutdown: false,
                in_use: true,
            },
        );
        assert!(paused.ok);
        assert!(paused.in_use);
        let disarmed = call(&shared, HelperRequest::Disarm);
        assert!(disarmed.ok);
        assert!(!disarmed.armed);
        assert_eq!(disarmed.auto_minutes, 0);
    }

    #[test]
    fn shutdown_and_cancel_are_dry_run_and_guard_tasks() {
        let shared = make_shared(true, "sh -c 'sleep 0.6; echo finished'");
        let prompt = call(
            &shared,
            HelperRequest::Prompt {
                prompt: "do the thing".into(),
            },
        );
        assert!(prompt.ok, "{}", prompt.message);
        assert_eq!(prompt.status, "running");
        let blocked = call(
            &shared,
            HelperRequest::Shutdown {
                mode: ShutdownMode::Poweroff,
                reason: "test".into(),
            },
        );
        assert!(!blocked.ok);
        assert!(blocked.message.contains("Buffy task"));
        assert_eq!(blocked.pending, None);
        let empty = call(
            &shared,
            HelperRequest::Prompt {
                prompt: "  ".into(),
            },
        );
        assert!(!empty.ok);
        // Wait for the task to finish and read its output.
        let mut last = HelperReply::default();
        for _ in 0..100 {
            thread::sleep(Duration::from_millis(30));
            last = call(
                &shared,
                HelperRequest::Task {
                    task_id: prompt.task_id.clone(),
                },
            );
            if last.ok && last.status == "done" {
                break;
            }
        }
        assert!(last.ok);
        assert_eq!(last.status, "done", "{}", last.message);
        assert!(
            last.output.contains("finished"),
            "output: {:?}",
            last.output
        );
        assert_eq!(last.exit_code, Some(0));
        let hello = call(&shared, HelperRequest::Hello);
        assert_eq!(hello.tasks_running, 0);
        let shutdown = call(
            &shared,
            HelperRequest::Shutdown {
                mode: ShutdownMode::Restart,
                reason: "test".into(),
            },
        );
        assert!(shutdown.ok, "{}", shutdown.message);
        assert_eq!(shutdown.pending.as_deref(), Some("manual"));
        assert!(shutdown.pending_secs.is_some());
        let again = call(
            &shared,
            HelperRequest::Shutdown {
                mode: ShutdownMode::Poweroff,
                reason: "test".into(),
            },
        );
        assert!(!again.ok);
        let cancel = call(&shared, HelperRequest::Cancel);
        assert!(cancel.ok, "{}", cancel.message);
        assert_eq!(cancel.pending, None);
        let none = call(&shared, HelperRequest::Cancel);
        assert!(none.ok);
        assert!(none.message.contains("No shutdown"));
    }

    #[test]
    fn prompt_reports_errors_and_unknown_tasks() {
        let shared = make_shared(true, "sh -c 'echo bad >&2; exit 3'");
        let prompt = call(
            &shared,
            HelperRequest::Prompt {
                prompt: "fail".into(),
            },
        );
        assert!(prompt.ok);
        let mut last = HelperReply::default();
        for _ in 0..80 {
            thread::sleep(Duration::from_millis(25));
            last = call(
                &shared,
                HelperRequest::Task {
                    task_id: prompt.task_id.clone(),
                },
            );
            if last.ok && last.status != "running" && last.status != "queued" {
                break;
            }
        }
        assert_eq!(last.status, "error");
        assert_eq!(last.exit_code, Some(3));
        assert!(last.output.contains("bad"));
        let unknown = call(
            &shared,
            HelperRequest::Task {
                task_id: "missing".into(),
            },
        );
        assert!(!unknown.ok);
        assert!(unknown.message.contains("Unknown task"));
        let empty_agent = make_shared(true, "");
        // With no configured command and no buffy/omarchy in the test PATH,
        // the helper still returns a clear failure rather than panicking.
        if find_in_path("buffy").is_none() {
            let reply = call(
                &empty_agent,
                HelperRequest::Prompt {
                    prompt: "hello".into(),
                },
            );
            if !reply.ok {
                assert!(reply.message.contains("No Buffy prompt command"));
            }
        }
    }

    #[test]
    fn tcp_roundtrip_uses_json_lines() {
        let shared = make_shared(true, "");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let serving = Arc::clone(&shared);
        thread::spawn(move || serve_listener(listener, serving));
        let reply = power::call(
            "127.0.0.1",
            port,
            "testtoken",
            &HelperRequest::Hello,
            Duration::from_secs(1),
        )
        .unwrap();
        assert!(reply.ok);
        assert!(reply.message.contains("Helper online"));
        let bad = power::call(
            "127.0.0.1",
            port,
            "nope-nope",
            &HelperRequest::Hello,
            Duration::from_secs(1),
        )
        .unwrap();
        assert!(!bad.ok);
        assert_eq!(bad.message, "Wrong token");
    }
}
