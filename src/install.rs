//! One-click setup: find a PC on the LAN, copy the Lan Mouse binary over an
//! admin channel (SSH for Linux, WinRM for Windows), install the units, and
//! pair both PCs both ways. Linux mouse sharing starts at graphical login;
//! Windows stays manual. Safe to run again.
//!
//! Other apps (for example BuffDeck) use the same CLI:
//!   lan-mouse discover --json
//!   lan-mouse install-on <pc> --edge left --json
//!   lan-mouse update-on <pc> --json

use std::{
    io::Write,
    net::{IpAddr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    str::FromStr,
    time::Duration,
};

use lan_mouse_ipc::{MAX_PEERS, Position};
use serde::{Deserialize, Serialize};

use crate::config::{Config, InstallArgs};
use crate::discover::{self, Pc};
use crate::handoff::{self, HandoffConfig};

const LINUX_UNIT_MOUSE: &str = r#"[Unit]
Description=Lan Mouse
# lan mouse needs an active graphical session
After=graphical-session.target
# make sure the service terminates with the graphical session
BindsTo=graphical-session.target

[Service]
ExecStart=%h/.local/bin/lan-mouse daemon
# No automatic restart: an idle shutdown stays off until the next login.
Restart=no

[Install]
WantedBy=graphical-session.target
"#;

const LINUX_UNIT_HANDOFF: &str = r#"[Unit]
Description=Lan Mouse Window Handoff
After=graphical-session.target
BindsTo=graphical-session.target

[Service]
ExecStart=%h/.local/bin/lan-mouse handoff daemon
# Only runs while extras / handoff are turned on; never enabled at login.
Restart=no
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallReport {
    pub ok: bool,
    pub action: String,
    pub target: String,
    pub ip: String,
    pub os: String,
    pub transport: String,
    pub installed: bool,
    pub paired: bool,
    pub message: String,
    pub steps: Vec<String>,
}

/// A remote admin channel.
pub trait Transport {
    fn name(&self) -> &'static str;
    fn run(&self, cmd: &str) -> Result<String, String>;
    fn put(&self, local: &Path, remote: &str) -> Result<(), String>;
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

fn win_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\\\""))
}

pub struct SshTransport {
    user: Option<String>,
    host: String,
}

impl SshTransport {
    fn dest(&self) -> String {
        match &self.user {
            Some(u) if !u.is_empty() => format!("{u}@{}", self.host),
            _ => self.host.clone(),
        }
    }
    fn ssh(&self) -> Command {
        let mut c = Command::new("ssh");
        c.args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=6",
            "-o",
            "StrictHostKeyChecking=accept-new",
        ]);
        c
    }
}

impl Transport for SshTransport {
    fn name(&self) -> &'static str {
        "ssh"
    }
    fn run(&self, cmd: &str) -> Result<String, String> {
        let out = self
            .ssh()
            .arg(self.dest())
            .arg(format!("sh -c {}", sh_quote(cmd)))
            .output()
            .map_err(|e| format!("ssh: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "ssh {} failed: {}",
                self.host,
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
    fn put(&self, local: &Path, remote: &str) -> Result<(), String> {
        let data = std::fs::read(local).map_err(|e| format!("read {}: {e}", local.display()))?;
        let script = format!(
            "mkdir -p \"$(dirname \"{remote}\")\" && cat > \"{remote}\" && chmod +x \"{remote}\""
        );
        let mut child = self
            .ssh()
            .arg(self.dest())
            .arg(format!("sh -c {}", sh_quote(&script)))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("ssh: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(&data)
                .map_err(|e| format!("ssh upload: {e}"))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("ssh upload: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "ssh upload to {} failed: {}",
                self.host,
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(())
    }
}

pub struct WinRmTransport {
    host: String,
}

impl WinRmTransport {
    fn pwsh(&self, script: &str) -> Result<String, String> {
        let out = Command::new("pwsh")
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                script,
            ])
            .output()
            .map_err(|e| format!("WinRM needs pwsh (PowerShell 7) on the manager PC: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "WinRM to {} failed: {}",
                self.host,
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

impl Transport for WinRmTransport {
    fn name(&self) -> &'static str {
        "winrm"
    }
    fn run(&self, cmd: &str) -> Result<String, String> {
        let script = format!(
            "Invoke-Command -ComputerName '{}' -ScriptBlock {{ param($c) cmd /c $c }} -ArgumentList '{}'",
            ps_quote(&self.host),
            ps_quote(cmd)
        );
        self.pwsh(&script)
    }
    fn put(&self, local: &Path, remote: &str) -> Result<(), String> {
        let script = format!(
            "$s=New-PSSession -ComputerName '{}'; Copy-Item -LiteralPath '{}' -Destination '{}' -ToSession $s -Force; Remove-PSSession $s",
            ps_quote(&self.host),
            ps_quote(&local.display().to_string()),
            ps_quote(remote)
        );
        self.pwsh(&script).map(|_| ())
    }
}

fn tcp_open(ip: IpAddr, port: u16) -> bool {
    TcpStream::connect_timeout(&SocketAddr::new(ip, port), Duration::from_millis(250)).is_ok()
}

fn pwsh_available() -> bool {
    Command::new("pwsh")
        .arg("-v")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// WinRM uses WSMan. PowerShell 7 on Linux has no WSMan client library.
fn wsman_available() -> bool {
    Command::new("pwsh")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "if ([System.Management.Automation.PSObject].Assembly.GetType('System.Management.Automation.WSManClientSessionTransportManager')) { exit 0 } else { exit 1 }",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn transport_for(
    pc: &Pc,
    user: Option<String>,
    choice: Option<&str>,
) -> Result<Box<dyn Transport>, String> {
    let ip: IpAddr = pc.ip.parse().map_err(|_| format!("bad IP: {}", pc.ip))?;
    let choice = choice.unwrap_or("auto").to_lowercase();
    let want_ssh = choice == "ssh" || (choice == "auto" && tcp_open(ip, 22));
    if want_ssh {
        if !tcp_open(ip, 22) {
            return Err(format!(
                "SSH port 22 is closed on {}. Open SSH there or use a copy command.",
                pc.ip
            ));
        }
        return Ok(Box::new(SshTransport {
            user,
            host: pc.ip.clone(),
        }));
    }
    let want_winrm = choice == "winrm" || (choice == "auto" && tcp_open(ip, 5985));
    if want_winrm {
        if !tcp_open(ip, 5985) {
            return Err(format!(
                "WinRM port 5985 is closed on {}. Open WinRM there or use a copy command.",
                pc.ip
            ));
        }
        if !pwsh_available() {
            return Err(format!(
                "WinRM to {} needs pwsh (PowerShell 7) on this PC. Install pwsh, or add this PC's SSH key to the Windows PC (OpenSSH), then run the command again.",
                pc.ip
            ));
        }
        if !wsman_available() {
            return Err(format!(
                "WinRM to {} needs a WSMan client, and this PowerShell has none (PowerShell 7 on Linux does not include one). Run this command from a Windows PC, or turn on OpenSSH (port 22) on the Windows PC and run it again.",
                pc.ip
            ));
        }
        return Ok(Box::new(WinRmTransport {
            host: pc.ip.clone(),
        }));
    }
    Err(format!(
        "no admin channel to {}. SSH 22 is closed and WinRM 5985 is closed. Turn one on, or copy the binary by hand.",
        pc.ip
    ))
}

fn dist_file(name: &str) -> Result<PathBuf, String> {
    let exe = crate::current_exe().ok();
    let mut candidates = vec![
        PathBuf::from("dist").join(name),
        PathBuf::from("target/release").join(name),
    ];
    if let Some(dir) = exe.as_ref().and_then(|p| p.parent()) {
        candidates.push(dir.join(name));
        candidates.push(dir.join("dist").join(name));
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("dist").join(name));
        }
    }
    for c in &candidates {
        if c.is_file() {
            return Ok(c.clone());
        }
    }
    Err(format!("build file not found: {name} (looked in dist/)"))
}

/// Tiny CLI runner so the pairing steps can be tested with a fake daemon.
pub trait CliRunner {
    fn cli(&self, args: &[&str]) -> Result<String, String>;
}

struct LocalCli {
    exe: PathBuf,
}

impl CliRunner for LocalCli {
    fn cli(&self, args: &[&str]) -> Result<String, String> {
        let out = Command::new(&self.exe)
            .arg("cli")
            .args(args)
            .output()
            .map_err(|e| format!("lan-mouse cli: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "lan-mouse cli {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

struct RemoteCli<'a> {
    transport: &'a dyn Transport,
    os: &'a str,
}

impl<'a> CliRunner for RemoteCli<'a> {
    fn cli(&self, args: &[&str]) -> Result<String, String> {
        let parts: Vec<String> = args
            .iter()
            .map(|a| {
                if self.os == "windows" {
                    win_quote(a)
                } else {
                    sh_quote(a)
                }
            })
            .collect();
        let exe = if self.os == "windows" {
            "\"C:\\Apps\\Lan Mouse\\lan-mouse.exe\""
        } else {
            "\"$HOME/.local/bin/lan-mouse\""
        };
        self.transport
            .run(&format!("{exe} cli {}", parts.join(" ")))
    }
}

fn parse_clients(list: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    for line in list.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("id ") else {
            continue;
        };
        let Some((id, tail)) = rest.split_once(": ") else {
            continue;
        };
        let Ok(id) = id.trim().parse::<u64>() else {
            continue;
        };
        let host = tail.split(':').next().unwrap_or("").trim().to_string();
        out.push((id, host));
    }
    out
}

fn find_client(list: &str, hostname: &str, ip: &str) -> Option<u64> {
    let clients = parse_clients(list);
    clients
        .iter()
        .find(|(_, h)| h.eq_ignore_ascii_case(hostname))
        .or_else(|| clients.iter().find(|(_, h)| h == ip))
        .map(|(id, _)| *id)
}

/// Authorize the peer key, add or update the client, set the edge, activate
/// and save. Runs against the local daemon or a remote daemon.
pub fn ensure_client(
    runner: &dyn CliRunner,
    hostname: &str,
    ip: &str,
    port: u16,
    pos: Position,
    peer_fp: Option<(&str, &str)>,
) -> Result<u64, String> {
    if let Some((desc, fp)) = peer_fp {
        if !fp.is_empty() {
            runner.cli(&["authorize-key", desc, fp])?;
        }
    }
    let list = runner.cli(&["list"])?;
    let port_s = port.to_string();
    let pos_s = pos.to_string();
    let id = if let Some(id) = find_client(&list, hostname, ip) {
        runner.cli(&["set-host", &id.to_string(), hostname])?;
        runner.cli(&["set-ips", &id.to_string(), ip])?;
        runner.cli(&["set-port", &id.to_string(), &port_s])?;
        id
    } else {
        runner.cli(&[
            "add-client",
            "--hostname",
            hostname,
            "--port",
            &port_s,
            "--ips",
            ip,
        ])?;
        let list = runner.cli(&["list"])?;
        find_client(&list, hostname, ip)
            .ok_or_else(|| format!("client {hostname} did not appear after add-client"))?
    };
    runner.cli(&["set-position", &id.to_string(), &pos_s])?;
    runner.cli(&["activate", &id.to_string()])?;
    runner.cli(&["save-config"])?;
    Ok(id)
}

fn linux_install_script() -> String {
    format!(
        r#"set -e
mkdir -p "$HOME/.local/bin" "$HOME/.config/systemd/user" "$HOME/.local/share/applications"
cat > "$HOME/.local/bin/lan-mouse-start" <<'LM_START'
#!/bin/sh
exec "$HOME/.local/bin/lan-mouse" handoff ensure
LM_START
chmod +x "$HOME/.local/bin/lan-mouse-start"
cat > "$HOME/.local/share/applications/lan-mouse-start.desktop" <<LM_DESKTOP
[Desktop Entry]
Type=Application
Name=Start Lan Mouse
Comment=Start mouse and keyboard sharing. Tap F1: lock mouse to this PC. Hold F1: Transfer mode. Hold longer: Options.
Exec=$HOME/.local/bin/lan-mouse-start
Icon=input-mouse
Terminal=false
Categories=Utility;Network;
StartupNotify=false
LM_DESKTOP
cat > "$HOME/.config/systemd/user/lan-mouse.service" <<'LM_EOF'
{LINUX_UNIT_MOUSE}LM_EOF
cat > "$HOME/.config/systemd/user/lan-mouse-handoff.service" <<'LM_EOF'
{LINUX_UNIT_HANDOFF}LM_EOF
mkdir -p "$HOME/.config/systemd/user/graphical-session.target.wants"
# Linux mouse sharing starts at graphical login; handoff stays off until extras are on.
ln -sfn "$HOME/.config/systemd/user/lan-mouse.service" "$HOME/.config/systemd/user/graphical-session.target.wants/lan-mouse.service"
rm -f "$HOME/.config/systemd/user/graphical-session.target.wants/lan-mouse-handoff.service"
rm -f "$HOME/.config/systemd/user/default.target.wants/lan-mouse.service" "$HOME/.config/systemd/user/default.target.wants/lan-mouse-handoff.service"
systemctl --user daemon-reload >/dev/null 2>&1 || true
systemctl --user disable lan-mouse-handoff.service >/dev/null 2>&1 || true
systemctl --user start lan-mouse.service >/dev/null 2>&1 || true
systemctl --user stop lan-mouse-handoff.service >/dev/null 2>&1 || true
# firewall: add only the two Lan Mouse ports when ufw is active
if command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -q "Status: active"; then
  for rule in "4242/udp" "4242/tcp" "4243/udp" "4243/tcp"; do
    sudo -n ufw allow "$rule" >/dev/null 2>&1 || echo "firewall needs one manual rule: ufw allow $rule"
  done
fi
echo "ok"
"#
    )
}

fn windows_install_cmd() -> String {
    // Remove any old login entry. Do not start the daemons; the user starts
    // Lan Mouse by hand.
    "reg delete \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\" /v LanMouse /f >nul 2>&1 & echo ok".into()
}

fn target_os(pc: &Pc) -> &'static str {
    match pc.os.as_str() {
        "windows" => "windows",
        "linux" => "linux",
        _ => {
            if pc.winrm && !pc.ssh {
                "windows"
            } else {
                "linux"
            }
        }
    }
}

fn print_report(report: &InstallReport, json: bool) {
    if json {
        if let Ok(text) = serde_json::to_string(report) {
            println!("{text}");
        }
    } else {
        println!(
            "{} {}: {}",
            if report.ok { "OK" } else { "FAILED" },
            report.action,
            report.message
        );
        for step in &report.steps {
            println!("  - {step}");
        }
    }
}

pub fn run_install(config: &Config, args: InstallArgs, update: bool) -> Result<(), String> {
    let action = if update { "update" } else { "install" };
    let handoff_cfg: HandoffConfig = handoff::load_config(config);
    let timeout = Duration::from_millis(1200);
    let pc = discover::find_pc(config, &args.target, handoff_cfg.offer_port, timeout)
        .ok_or_else(|| format!("PC not found on the network: {}", args.target))?;
    let _ip: IpAddr = pc
        .ip
        .parse()
        .map_err(|_| format!("bad IP address: {}", pc.ip))?;
    let os = target_os(&pc);
    let mut steps: Vec<String> = Vec::new();
    let mut report = InstallReport {
        ok: false,
        action: action.into(),
        target: if pc.name.is_empty() {
            pc.ip.clone()
        } else {
            pc.name.clone()
        },
        ip: pc.ip.clone(),
        os: os.into(),
        transport: String::new(),
        installed: false,
        paired: false,
        message: String::new(),
        steps: Vec::new(),
    };

    let finish = |mut report: InstallReport,
                  steps: Vec<String>,
                  json: bool,
                  err: Option<String>|
     -> Result<(), String> {
        report.steps = steps;
        match err {
            Some(e) => {
                report.ok = false;
                report.message = e.clone();
                print_report(&report, json);
                Err(e)
            }
            None => {
                report.ok = true;
                print_report(&report, json);
                Ok(())
            }
        }
    };

    let existing = config.clients().into_iter().any(|c| {
        c.hostname
            .as_deref()
            .is_some_and(|h| !pc.name.is_empty() && h.eq_ignore_ascii_case(&pc.name))
            || c.ips.iter().any(|ip| ip.to_string() == pc.ip)
    });
    if !existing && config.clients().len() >= MAX_PEERS {
        return finish(
            report,
            steps,
            args.json,
            Some("Lan Mouse works with up to 3 PCs.".into()),
        );
    }

    let transport = match transport_for(&pc, args.user.clone(), args.transport.as_deref()) {
        Ok(t) => t,
        Err(e) => return finish(report, steps, args.json, Some(e)),
    };
    report.transport = transport.name().into();
    steps.push(format!("admin channel: {} to {}", transport.name(), pc.ip));

    if os == "linux" {
        let local = match dist_file("lan-mouse-linux-x86_64")
            .or_else(|_| crate::current_exe().map_err(|e| e.to_string()))
        {
            Ok(p) => p,
            Err(e) => return finish(report, steps, args.json, Some(e)),
        };
        if let Err(e) = transport.put(&local, "$HOME/.local/bin/lan-mouse") {
            return finish(report, steps, args.json, Some(e));
        }
        steps.push("copied lan-mouse to ~/.local/bin/lan-mouse".into());
        match transport.run(&linux_install_script()) {
            Ok(out) => {
                if out.contains("firewall needs") {
                    for line in out.lines().filter(|l| l.contains("firewall needs")) {
                        steps.push(line.trim().to_string());
                    }
                }
                steps.push(
                    "wrote systemd units (Linux mouse starts at login; handoff starts only with extras)"
                        .into(),
                );
            }
            Err(e) => return finish(report, steps, args.json, Some(e)),
        }
    } else {
        let exe = match dist_file("lan-mouse-windows-x86_64.exe") {
            Ok(p) => p,
            Err(e) => return finish(report, steps, args.json, Some(e)),
        };
        if let Err(e) = transport.put(&exe, "C:\\Apps\\Lan Mouse\\lan-mouse.exe") {
            return finish(report, steps, args.json, Some(e));
        }
        if let Err(e) = transport.put(&exe, "C:\\Apps\\Lan Mouse\\lan-mouse-handoff.exe") {
            return finish(report, steps, args.json, Some(e));
        }
        steps.push("copied lan-mouse.exe and lan-mouse-handoff.exe to C:\\Apps\\Lan Mouse".into());
        match transport.run(&windows_install_cmd()) {
            Ok(_) => steps.push("removed any old autostart entry (start Lan Mouse by hand)".into()),
            Err(e) => return finish(report, steps, args.json, Some(e)),
        }
        // firewall: add only the two Lan Mouse ports on the private profile
        let _ = transport.run(
            "netsh advfirewall firewall add rule name=\"Lan Mouse UDP 4242\" dir=in action=allow protocol=UDP localport=4242 profile=private >nul & netsh advfirewall firewall add rule name=\"Lan Mouse TCP 4242\" dir=in action=allow protocol=TCP localport=4242 profile=private >nul & netsh advfirewall firewall add rule name=\"Lan Mouse UDP 4243\" dir=in action=allow protocol=UDP localport=4243 profile=private >nul & netsh advfirewall firewall add rule name=\"Lan Mouse TCP 4243\" dir=in action=allow protocol=TCP localport=4243 profile=private >nul",
        );
        steps.push("checked firewall rules for 4242 and 4243".into());
    }
    report.installed = true;
    steps.push("binary installed on the target".into());

    if args.no_pair {
        report.message = format!("Lan Mouse {action} done on {}", report.target);
        return finish(report, steps, args.json, None);
    }

    // Wait for the target handoff daemon to answer discovery with its fingerprint.
    let mut pc_now = pc.clone();
    if pc_now.fingerprint.is_none() || pc_now.fingerprint.as_deref() == Some("") {
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(500));
            if let Some(found) = discover::find_pc(
                config,
                &pc.ip,
                handoff_cfg.offer_port,
                Duration::from_millis(700),
            ) {
                if found.installed {
                    pc_now = found;
                    if pc_now.fingerprint.is_some() {
                        break;
                    }
                }
            }
        }
    }
    let target_fp = pc_now.fingerprint.clone().unwrap_or_default();
    let local_fp = discover::cert_fingerprint(config.config_path());
    let local_name = handoff::local_name();
    let local_ip = discover::local_ip()
        .map(|i| i.to_string())
        .unwrap_or_default();
    let edge = parse_edge(args.edge.as_deref(), config).unwrap_or(Position::Left);
    let opposite = edge.opposite();

    let local_cli = LocalCli {
        exe: crate::current_exe().map_err(|e| e.to_string())?,
    };
    let target_label = if pc_now.name.is_empty() {
        pc_now.ip.clone()
    } else {
        pc_now.name.clone()
    };
    if !target_fp.is_empty() {
        match ensure_client(
            &local_cli,
            &target_label,
            &pc.ip,
            4242,
            edge,
            Some(("Lan Mouse peer", &target_fp)),
        ) {
            Ok(id) => steps.push(format!("paired on this PC (client {id}, edge {edge})")),
            Err(e) => steps.push(format!("local pair failed: {e}")),
        }
    } else {
        steps.push(
            "target fingerprint not seen yet (old build or daemon not up); pair skipped".into(),
        );
    }

    let remote_cli = RemoteCli {
        transport: transport.as_ref(),
        os,
    };
    if !local_fp.is_empty() && !local_ip.is_empty() {
        match ensure_client(
            &remote_cli,
            &local_name,
            &local_ip,
            4242,
            opposite,
            Some(("Lan Mouse peer", &local_fp)),
        ) {
            Ok(id) => {
                report.paired = true;
                steps.push(format!(
                    "paired on {} (client {id}, edge {opposite})",
                    report.target
                ));
            }
            Err(e) => steps.push(format!("remote pair failed: {e}")),
        }
    } else {
        steps.push("local IP or fingerprint missing; remote pair skipped".into());
    }

    if report.paired {
        report.message = format!("Lan Mouse {action} and pair done on {}", report.target);
    } else {
        report.message = format!(
            "Lan Mouse {action} done on {}; pair needs a check",
            report.target
        );
    }
    finish(report, steps, args.json, None)
}

fn parse_edge(edge: Option<&str>, config: &Config) -> Option<Position> {
    if let Some(e) = edge {
        if let Ok(p) = Position::from_str(&e.trim().to_lowercase()) {
            return Some(p);
        }
    }
    config.clients().into_iter().next().map(|c| c.pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeCli {
        list: std::cell::RefCell<String>,
        calls: std::cell::RefCell<Vec<Vec<String>>>,
    }

    impl CliRunner for FakeCli {
        fn cli(&self, args: &[&str]) -> Result<String, String> {
            self.calls
                .borrow_mut()
                .push(args.iter().map(|s| s.to_string()).collect());
            if args.first() == Some(&"list") {
                return Ok(self.list.borrow().clone());
            }
            if args.first() == Some(&"add-client") {
                let host = args
                    .iter()
                    .position(|a| *a == "--hostname")
                    .and_then(|i| args.get(i + 1))
                    .copied()
                    .unwrap_or("unknown");
                self.list.borrow_mut().push_str(&format!(
                    "id 7: {host}:4242 (left) active: true, ips: {{}}\n"
                ));
            }
            Ok(String::new())
        }
    }

    #[test]
    fn pair_adds_client_once() {
        let fake = FakeCli {
            list: std::cell::RefCell::new(String::new()),
            calls: std::cell::RefCell::new(Vec::new()),
        };
        let id = ensure_client(
            &fake,
            "ASUS-TUF-Z790",
            "10.0.0.184",
            4242,
            Position::Left,
            Some(("Lan Mouse peer", "aa:bb")),
        )
        .unwrap();
        assert_eq!(id, 7);
        let calls = fake.calls.borrow();
        let flat: Vec<String> = calls.iter().map(|c| c.join(" ")).collect();
        assert!(flat.iter().any(|c| c.starts_with("authorize-key")));
        assert!(flat.iter().any(|c| c.starts_with("add-client")));
        assert!(flat.iter().any(|c| c == "set-position 7 left"));
        assert!(flat.iter().any(|c| c == "activate 7"));
        assert!(flat.iter().any(|c| c == "save-config"));
    }

    #[test]
    fn pair_updates_existing_client_without_duplicate() {
        let fake = FakeCli {
            list: std::cell::RefCell::new(
                "id 3: ASUS-TUF-Z790:4242 (left) active: true, ips: {10.0.0.184}\n".into(),
            ),
            calls: std::cell::RefCell::new(Vec::new()),
        };
        let id = ensure_client(
            &fake,
            "ASUS-TUF-Z790",
            "10.0.0.184",
            4242,
            Position::Right,
            None,
        )
        .unwrap();
        assert_eq!(id, 3);
        let calls = fake.calls.borrow();
        let flat: Vec<String> = calls.iter().map(|c| c.join(" ")).collect();
        assert!(!flat.iter().any(|c| c.starts_with("add-client")));
        assert!(flat.iter().any(|c| c == "set-position 3 right"));
    }

    #[test]
    fn parse_cli_list_output() {
        let list = "id 0: ASUS-TUF-Z790:4242 (left) active: true, ips: {10.0.0.184}\nid 12: other:4242 (right) active: false, ips: {}\n";
        let parsed = parse_clients(list);
        assert_eq!(
            parsed,
            vec![(0, "ASUS-TUF-Z790".into()), (12, "other".into())]
        );
    }

    #[test]
    fn transport_quotes_shell_arguments() {
        assert_eq!(sh_quote("a'b"), "'a'\\''b'");
        assert_eq!(win_quote("a b"), "\"a b\"");
    }
}
