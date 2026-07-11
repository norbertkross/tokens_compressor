//! Opt-in user-level service for keeping the rewrite proxy alive across logins.
//!
//! Default install never registers this. Users must run
//! `tokens-compress proxy install-service` explicitly.

use std::fs;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(not(target_os = "windows"))]
use anyhow::bail;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::proxy::ProxyConfig;

#[cfg(target_os = "macos")]
const SERVICE_LABEL: &str = "com.tokenscompress.proxy";
#[cfg(target_os = "linux")]
const SYSTEMD_UNIT: &str = "tokens-compress-proxy.service";
#[cfg(target_os = "windows")]
const WINDOWS_TASK: &str = "TokensCompressProxy";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServiceConfig {
    pub exe: String,
    pub listen: String,
    pub upstream: String,
    pub rate: f64,
    pub min_chars: usize,
}

impl ServiceConfig {
    pub fn from_proxy(config: &ProxyConfig, exe: &Path) -> Self {
        Self {
            exe: exe.to_string_lossy().into_owned(),
            listen: config.listen.to_string(),
            upstream: config.upstream.clone(),
            rate: config.rate,
            min_chars: config.min_chars,
        }
    }

    fn proxy_args(&self) -> Vec<String> {
        vec![
            "proxy".into(),
            "--listen".into(),
            self.listen.clone(),
            "--upstream".into(),
            self.upstream.clone(),
            "--rate".into(),
            self.rate.to_string(),
            "--min-chars".into(),
            self.min_chars.to_string(),
        ]
    }
}

#[cfg(target_os = "macos")]
fn home_dir() -> Result<PathBuf> {
    dirs::home_dir().context("could not resolve home directory")
}

fn data_dir() -> Result<PathBuf> {
    dirs::data_dir()
        .map(|d| d.join("TokensCompressor"))
        .context("could not resolve data directory")
}

fn config_store_path() -> Result<PathBuf> {
    Ok(data_dir()?.join("proxy_service.json"))
}

fn log_dir() -> Result<PathBuf> {
    Ok(data_dir()?.join("logs"))
}

fn save_config(cfg: &ServiceConfig) -> Result<()> {
    let path = config_store_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(cfg)? + "\n";
    fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

fn load_config() -> Result<Option<ServiceConfig>> {
    let path = config_store_path()?;
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&path)?;
    Ok(Some(serde_json::from_str(&text)?))
}

fn remove_config() -> Result<()> {
    let path = config_store_path()?;
    if path.exists() {
        fs::remove_file(&path)?;
    }
    Ok(())
}

#[cfg(any(test, target_os = "linux"))]
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Install a user-level keep-alive service (opt-in). Starts it immediately.
pub fn install_service(config: &ProxyConfig) -> Result<()> {
    let exe = std::env::current_exe().context("resolve path to this executable")?;
    let svc = ServiceConfig::from_proxy(config, &exe);
    fs::create_dir_all(log_dir()?)?;

    #[cfg(target_os = "macos")]
    install_macos(&svc)?;
    #[cfg(target_os = "linux")]
    install_linux(&svc)?;
    #[cfg(target_os = "windows")]
    install_windows(&svc)?;
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    bail!("proxy install-service is not supported on this OS");

    save_config(&svc)?;
    term::ok("Proxy keep-alive service installed and started (opt-in).");
    term::info(&format!("Listening on http://{}", svc.listen));
    term::info(&format!("Upstream: {}", svc.upstream));
    term::info("Stop:    tokens-compress proxy stop");
    term::info("Remove:  tokens-compress proxy uninstall-service");
    term::info("Status:  tokens-compress proxy status");
    println!();
    Ok(())
}

/// Remove the keep-alive service and stop it.
pub fn uninstall_service() -> Result<()> {
    let _ = stop_service();

    #[cfg(target_os = "macos")]
    uninstall_macos()?;
    #[cfg(target_os = "linux")]
    uninstall_linux()?;
    #[cfg(target_os = "windows")]
    uninstall_windows()?;
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    bail!("proxy uninstall-service is not supported on this OS");

    remove_config()?;
    term::ok("Proxy keep-alive service removed.");
    println!();
    Ok(())
}

/// Stop the service without uninstalling (it will start again at next login / enable).
pub fn stop_service() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let plist = macos_plist_path()?;
        if plist.exists() {
            let uid = user_id()?;
            let _ = Command::new("launchctl")
                .args(["bootout", &format!("gui/{uid}/{SERVICE_LABEL}")])
                .status();
        }
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("systemctl")
            .args(["--user", "stop", SYSTEMD_UNIT])
            .status();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("schtasks")
            .args(["/End", "/TN", WINDOWS_TASK])
            .status();
    }
    term::ok("Proxy service stopped (still installed; use uninstall-service to remove).");
    println!();
    Ok(())
}

/// Print whether the service is installed and, when possible, if it looks running.
pub fn status_service() -> Result<()> {
    let cfg = load_config()?;
    let installed = service_unit_installed()?;

    if let Some(cfg) = &cfg {
        term::info(&format!("Config:  {}", config_store_path()?.display()));
        term::info(&format!("Binary:  {}", cfg.exe));
        term::info(&format!("Listen:  http://{}", cfg.listen));
        term::info(&format!("Upstream: {}", cfg.upstream));
    } else {
        term::info("No saved proxy_service.json (service may still be registered).");
    }

    if installed {
        term::ok("Service unit: installed");
    } else {
        term::warn("Service unit: not installed");
    }

    match health_check(cfg.as_ref()) {
        Ok(true) => term::ok("Health:   proxy responding on /health"),
        Ok(false) => term::warn("Health:   not responding (stopped or not started)"),
        Err(e) => term::warn(&format!("Health:   check failed ({e})")),
    }
    println!();
    Ok(())
}

fn health_check(cfg: Option<&ServiceConfig>) -> Result<bool> {
    let listen = cfg.map(|c| c.listen.as_str()).unwrap_or("127.0.0.1:8787");
    let url = format!("http://{listen}/health");
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()?;
    match client.get(&url).send() {
        Ok(resp) => Ok(resp.status().is_success()),
        Err(_) => Ok(false),
    }
}

fn service_unit_installed() -> Result<bool> {
    #[cfg(target_os = "macos")]
    {
        Ok(macos_plist_path()?.exists())
    }
    #[cfg(target_os = "linux")]
    {
        Ok(linux_unit_path()?.exists())
    }
    #[cfg(target_os = "windows")]
    {
        let out = Command::new("schtasks")
            .args(["/Query", "/TN", WINDOWS_TASK])
            .output();
        Ok(out.map(|o| o.status.success()).unwrap_or(false))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        Ok(false)
    }
}

#[cfg(target_os = "macos")]
fn macos_plist_path() -> Result<PathBuf> {
    Ok(home_dir()?
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{SERVICE_LABEL}.plist")))
}

#[cfg(target_os = "macos")]
fn user_id() -> Result<u32> {
    let out = Command::new("id").arg("-u").output().context("run id -u")?;
    if !out.status.success() {
        bail!("id -u failed");
    }
    let s = String::from_utf8_lossy(&out.stdout);
    s.trim().parse().context("parse uid")
}

#[cfg(target_os = "macos")]
fn install_macos(svc: &ServiceConfig) -> Result<()> {
    let plist_path = macos_plist_path()?;
    if let Some(parent) = plist_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let log = log_dir()?;
    let stdout = log.join("proxy.stdout.log");
    let stderr = log.join("proxy.stderr.log");

    let args_xml: String = svc
        .proxy_args()
        .iter()
        .map(|a| format!("    <string>{}</string>", xml_escape(a)))
        .collect::<Vec<_>>()
        .join("\n");

    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{SERVICE_LABEL}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
{args}
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>ThrottleInterval</key>
  <integer>10</integer>
  <key>StandardOutPath</key>
  <string>{stdout}</string>
  <key>StandardErrorPath</key>
  <string>{stderr}</string>
</dict>
</plist>
"#,
        exe = xml_escape(&svc.exe),
        args = args_xml,
        stdout = xml_escape(&stdout.to_string_lossy()),
        stderr = xml_escape(&stderr.to_string_lossy()),
    );

    // Replace any existing job
    let uid = user_id()?;
    let domain = format!("gui/{uid}");
    let _ = Command::new("launchctl")
        .args(["bootout", &format!("{domain}/{SERVICE_LABEL}")])
        .status();

    fs::write(&plist_path, plist).with_context(|| format!("write {}", plist_path.display()))?;

    let status = Command::new("launchctl")
        .args(["bootstrap", &domain, &plist_path.to_string_lossy()])
        .status()
        .context("launchctl bootstrap")?;
    if !status.success() {
        // Older macOS: load
        let status = Command::new("launchctl")
            .args(["load", "-w", &plist_path.to_string_lossy()])
            .status()
            .context("launchctl load")?;
        if !status.success() {
            bail!("failed to load LaunchAgent {}", plist_path.display());
        }
    }

    let _ = Command::new("launchctl")
        .args(["kickstart", "-k", &format!("{domain}/{SERVICE_LABEL}")])
        .status();

    term::ok(&format!("LaunchAgent: {}", plist_path.display()));
    Ok(())
}

#[cfg(target_os = "macos")]
fn uninstall_macos() -> Result<()> {
    let plist_path = macos_plist_path()?;
    if plist_path.exists() {
        let uid = user_id()?;
        let _ = Command::new("launchctl")
            .args(["bootout", &format!("gui/{uid}/{SERVICE_LABEL}")])
            .status();
        let _ = Command::new("launchctl")
            .args(["unload", "-w", &plist_path.to_string_lossy()])
            .status();
        fs::remove_file(&plist_path)?;
        term::ok(&format!("Removed {}", plist_path.display()));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(target_os = "linux")]
fn linux_unit_path() -> Result<PathBuf> {
    let config = dirs::config_dir().context("resolve XDG config dir")?;
    Ok(config.join("systemd").join("user").join(SYSTEMD_UNIT))
}

#[cfg(target_os = "linux")]
fn install_linux(svc: &ServiceConfig) -> Result<()> {
    let unit_path = linux_unit_path()?;
    if let Some(parent) = unit_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let log = log_dir()?;
    let exec = format!(
        "{} {}",
        shell_quote(&svc.exe),
        svc.proxy_args()
            .iter()
            .map(|a| shell_quote(a))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let unit = format!(
        r#"[Unit]
Description=TokensCompressor LLM rewrite proxy
After=network.target

[Service]
Type=simple
ExecStart={exec}
Restart=on-failure
RestartSec=10
StandardOutput=append:{stdout}
StandardError=append:{stderr}

[Install]
WantedBy=default.target
"#,
        exec = exec,
        stdout = log.join("proxy.stdout.log").display(),
        stderr = log.join("proxy.stderr.log").display(),
    );
    fs::write(&unit_path, unit).with_context(|| format!("write {}", unit_path.display()))?;

    let _ = Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .status();
    let status = Command::new("systemctl")
        .args(["--user", "enable", "--now", SYSTEMD_UNIT])
        .status()
        .context("systemctl enable")?;
    if !status.success() {
        bail!(
            "systemctl --user enable --now {SYSTEMD_UNIT} failed \
             (is lingering enabled? try: loginctl enable-linger $USER)"
        );
    }
    term::ok(&format!("systemd user unit: {}", unit_path.display()));
    Ok(())
}

#[cfg(target_os = "linux")]
fn uninstall_linux() -> Result<()> {
    let _ = Command::new("systemctl")
        .args(["--user", "disable", "--now", SYSTEMD_UNIT])
        .status();
    let unit_path = linux_unit_path()?;
    if unit_path.exists() {
        fs::remove_file(&unit_path)?;
        term::ok(&format!("Removed {}", unit_path.display()));
    }
    let _ = Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .status();
    Ok(())
}

#[cfg(target_os = "windows")]
fn install_windows(svc: &ServiceConfig) -> Result<()> {
    let _ = Command::new("schtasks")
        .args(["/Delete", "/TN", WINDOWS_TASK, "/F"])
        .status();

    let tr = format!(
        "\"{}\" proxy --listen {} --upstream {} --rate {} --min-chars {}",
        svc.exe, svc.listen, svc.upstream, svc.rate, svc.min_chars
    );
    let status = Command::new("schtasks")
        .args([
            "/Create",
            "/TN",
            WINDOWS_TASK,
            "/SC",
            "ONLOGON",
            "/RL",
            "LIMITED",
            "/F",
            "/TR",
            &tr,
        ])
        .status()
        .context("schtasks /Create")?;
    if !status.success() {
        let startup = windows_startup_cmd_path()?;
        if let Some(parent) = startup.parent() {
            fs::create_dir_all(parent)?;
        }
        let cmd = format!(
            "@echo off\r\nstart \"\" /B \"{}\" proxy --listen {} --upstream {} --rate {} --min-chars {}\r\n",
            svc.exe, svc.listen, svc.upstream, svc.rate, svc.min_chars
        );
        fs::write(&startup, cmd)?;
        term::ok(&format!("Startup script: {}", startup.display()));
        let _ = Command::new(&svc.exe).args(svc.proxy_args()).spawn();
        return Ok(());
    }

    let _ = Command::new("schtasks")
        .args(["/Run", "/TN", WINDOWS_TASK])
        .status();
    term::ok(&format!("Scheduled task: {WINDOWS_TASK}"));
    Ok(())
}

#[cfg(target_os = "windows")]
fn windows_startup_cmd_path() -> Result<PathBuf> {
    let appdata = std::env::var("APPDATA").context("APPDATA not set")?;
    Ok(PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Startup")
        .join("tokens-compress-proxy.cmd"))
}

#[cfg(target_os = "windows")]
fn uninstall_windows() -> Result<()> {
    let _ = Command::new("schtasks")
        .args(["/Delete", "/TN", WINDOWS_TASK, "/F"])
        .status();
    if let Ok(path) = windows_startup_cmd_path() {
        if path.exists() {
            fs::remove_file(&path)?;
            term::ok(&format!("Removed {}", path.display()));
        }
    }
    Ok(())
}

mod term {
    use super::*;

    fn tty() -> bool {
        io::stdout().is_terminal()
    }

    pub fn ok(msg: &str) {
        if tty() {
            println!("\x1b[32m  ✓ \x1b[0m{msg}");
        } else {
            println!("  OK {msg}");
        }
    }

    pub fn warn(msg: &str) {
        if tty() {
            println!("\x1b[33m  ! \x1b[0m{msg}");
        } else {
            println!("  WARN {msg}");
        }
    }

    pub fn info(msg: &str) {
        println!("    {msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;

    #[test]
    fn service_config_args_include_proxy() {
        let listen: SocketAddr = "127.0.0.1:8787".parse().unwrap();
        let cfg = ServiceConfig::from_proxy(
            &ProxyConfig {
                listen,
                upstream: "https://api.openai.com".into(),
                rate: 0.5,
                min_chars: 800,
            },
            Path::new("/usr/local/bin/tokens-compress"),
        );
        let args = cfg.proxy_args();
        assert_eq!(args[0], "proxy");
        assert!(args.contains(&"--listen".into()));
        assert!(args.contains(&"127.0.0.1:8787".into()));
    }

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(shell_quote("a'b"), "'a'\\''b'");
    }
}
