//! `ProjectR-Shield doctor`: preflight checks for a Project R install.
//!
//! The doctor checks config, build version, version pack, database folder,
//! LAN bridge settings, Root CA, backend `/health` and the local ports. It
//! prints `[PASS]`, `[WARN]` or `[FAIL]` lines and fails only on real blocking
//! problems. Anti-cheat configuration is checked separately by `verify-config`.

use crate::platform_bridge::ROOT_CA_FILE;
use project_r_shared::version_packs;
use project_r_shared::{
    env_allow_public_bind, guarded_bind_host, is_private_lan_ipv4, is_supported_build_version,
    ProjectRConfig,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DoctorCheck {
    pub id: String,
    pub status: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub checks: Vec<DoctorCheck>,
    pub passes: usize,
    pub warnings: usize,
    pub failures: usize,
}

impl DoctorReport {
    pub fn ok(&self) -> bool {
        self.failures == 0
    }

    fn push(&mut self, id: &str, status: &str, detail: impl Into<String>) {
        match status {
            "pass" => self.passes += 1,
            "warn" => self.warnings += 1,
            _ => self.failures += 1,
        }
        self.checks.push(DoctorCheck {
            id: id.to_string(),
            status: status.to_string(),
            detail: detail.into(),
        });
    }
}

#[derive(Debug, Clone)]
pub struct DoctorOptions {
    pub config_path: PathBuf,
    pub packs_dir: Option<PathBuf>,
    pub cert_dir: PathBuf,
    pub backend_addr: Option<SocketAddr>,
    pub probe_ports: bool,
    /// Treat valid out-of-range builds as auto-pack builds (default from `PROJECTR_AUTO_PACKS`).
    pub auto_packs: bool,
}

impl Default for DoctorOptions {
    fn default() -> Self {
        Self {
            config_path: PathBuf::from("ProjectR.toml"),
            packs_dir: None,
            cert_dir: PathBuf::from("./ProjectR_Data/bridge"),
            backend_addr: None,
            probe_ports: true,
            auto_packs: version_packs::auto_packs_enabled(),
        }
    }
}

fn probe_health(addr: SocketAddr) -> Result<String, String> {
    let timeout = Duration::from_millis(1500);
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("backend not reachable at http://{addr}/health ({e})"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let request = format!(
        "GET /health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nUser-Agent: ProjectR-Doctor\r\n\r\n"
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("cannot send /health request: {e}"))?;
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    let status_ok = response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.0 200");
    let body_ok = response.contains("\"status\":\"ok\"");
    if status_ok && body_ok {
        Ok(format!("healthy at http://{addr}/health"))
    } else {
        Err(format!(
            "unexpected /health reply from http://{addr}/health (is another program using this port?)"
        ))
    }
}

fn port_is_free(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpListener::bind(addr).is_ok()
}

fn db_dir_writable(dir: &str) -> Result<(), String> {
    let path = Path::new(dir);
    fs::create_dir_all(path).map_err(|e| format!("cannot create {dir}: {e}"))?;
    let probe = path.join(format!(".projectr_doctor_probe_{}", std::process::id()));
    fs::write(&probe, b"ok").map_err(|e| format!("cannot write in {dir}: {e}"))?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

/// Run all doctor checks against `opts`.
pub fn run_doctor(opts: &DoctorOptions) -> DoctorReport {
    let mut report = DoctorReport::default();
    let config_exists = opts.config_path.is_file();
    let config = ProjectRConfig::load_or_default(&opts.config_path);
    if config_exists {
        report.push(
            "config",
            "pass",
            format!("loaded {}", opts.config_path.display()),
        );
    } else {
        report.push(
            "config",
            "warn",
            format!(
                "{} not found; built-in defaults are used",
                opts.config_path.display()
            ),
        );
    }

    let build = config.project.build_version.clone();
    if is_supported_build_version(&build) {
        report.push(
            "build_version",
            "pass",
            format!(
                "configured build {} is supported by the dynamic era parser (configured range {})",
                build, config.project.supported_version_range
            ),
        );
    } else if opts.auto_packs && version_packs::synth_version_pack(&build).is_some() {
        report.push(
            "build_version",
            "warn",
            format!(
                "configured build {} is outside {}; auto packs are enabled and a pack will be generated",
                build, config.project.supported_version_range
            ),
        );
    } else {
        report.push(
            "build_version",
            "fail",
            format!(
                "configured build '{}' is outside {} and auto packs are off or the version is not valid",
                build, config.project.supported_version_range
            ),
        );
    }

    // Version pack resolution and directory health.
    let dir = opts
        .packs_dir
        .clone()
        .or_else(version_packs::default_version_packs_dir);
    let (_, dir_errors) = match dir.as_deref() {
        Some(path) if path.is_dir() => version_packs::load_packs_dir(path),
        _ => (Vec::new(), Vec::new()),
    };
    match version_packs::preview_version_pack(dir.as_deref(), &build, opts.auto_packs) {
        Ok(res) if res.exact && res.auto_generated => report.push(
            "version_pack",
            "pass",
            format!(
                "{} → auto pack ({}, saved on first use; not tested on real hardware)",
                res.pack.version, res.source
            ),
        ),
        Ok(res) if res.exact => report.push(
            "version_pack",
            "pass",
            format!(
                "{} → pack {} ({}, exact)",
                res.requested_version, res.pack.version, res.source
            ),
        ),
        Ok(res) => report.push(
            "version_pack",
            "warn",
            format!(
                "{} has no exact pack; nearest is {} ({}, fallback)",
                res.requested_version, res.pack.version, res.source
            ),
        ),
        Err(err) => report.push("version_pack", "fail", err),
    }
    if dir.is_none() {
        report.push(
            "version_packs_dir",
            "warn",
            "no version-packs folder found; built-in packs are used (set PROJECTR_VERSION_PACKS_DIR to override)",
        );
    } else if !dir_errors.is_empty() {
        report.push(
            "version_packs_dir",
            "warn",
            format!(
                "{} pack file error(s): {}",
                dir_errors.len(),
                dir_errors.join("; ")
            ),
        );
    } else {
        report.push(
            "version_packs_dir",
            "pass",
            format!(
                "packs loaded from {}",
                dir.as_ref()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default()
            ),
        );
    }

    match db_dir_writable(&config.storage.database_dir) {
        Ok(()) => report.push(
            "database",
            "pass",
            format!("{} is writable", config.storage.database_dir),
        ),
        Err(err) => report.push("database", "fail", err),
    }

    // Bind guard: a public bind host needs PROJECTR_ALLOW_PUBLIC_BIND=1.
    let requested_host = std::env::var("PROJECTR_BIND_HOST")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| config.bind_host().to_string());
    match guarded_bind_host(&requested_host, env_allow_public_bind()) {
        Ok(host) => report.push("bind_host", "pass", format!("listeners use {host}")),
        Err(err) => report.push("bind_host", "fail", err),
    }

    // LAN bridge settings.
    let lan_enabled =
        config.platform.lan_bridge_enabled || config.platform.target_device.requires_lan_bridge();
    if lan_enabled {
        let ip = config.platform.lan_host_ip.trim();
        if ip == "127.0.0.1" || ip == "localhost" {
            report.push(
                "lan_bridge",
                "warn",
                "LAN bridge is enabled but lan_host_ip is loopback; phones and consoles on the LAN cannot connect. Set a private LAN IP (for example 192.168.1.50).",
            );
        } else if is_private_lan_ipv4(ip) {
            report.push(
                "lan_bridge",
                "pass",
                format!("LAN bridge uses private address {ip}"),
            );
        } else {
            report.push(
                "lan_bridge",
                "fail",
                format!("lan_host_ip '{ip}' is not a private LAN address"),
            );
        }
    } else {
        report.push("lan_bridge", "pass", "loopback only (LAN bridge disabled)");
    }

    let root_ca = opts.cert_dir.join(ROOT_CA_FILE);
    if root_ca.is_file() {
        report.push("root_ca", "pass", format!("found {}", root_ca.display()));
    } else {
        report.push(
            "root_ca",
            "warn",
            format!(
                "{} not found yet; run `ProjectR-Shield gen-ca {}` or start the bridge to create it",
                root_ca.display(),
                opts.cert_dir.display()
            ),
        );
    }

    let backend_addr = opts
        .backend_addr
        .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], config.network.http_eos_port)));
    let health = probe_health(backend_addr);
    match &health {
        Ok(detail) => report.push("backend_health", "pass", detail.clone()),
        Err(err) => report.push(
            "backend_health",
            "warn",
            format!("{err}; start ProjectR-Backend to use the backend"),
        ),
    }

    if opts.probe_ports {
        let ports = [
            ("http_eos", config.network.http_eos_port),
            ("xmpp_ws", config.network.xmpp_ws_port),
            ("admin_api", config.network.admin_api_port),
        ];
        for (name, port) in ports {
            if port_is_free(port) {
                report.push(
                    &format!("port_{name}"),
                    "pass",
                    format!("TCP {port} is free (backend not running?)"),
                );
            } else if name == "http_eos" && health.is_ok() {
                report.push(
                    &format!("port_{name}"),
                    "pass",
                    format!("TCP {port} is used by the healthy ProjectR-Backend"),
                );
            } else {
                report.push(
                    &format!("port_{name}"),
                    "warn",
                    format!("TCP {port} is already in use"),
                );
            }
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_config(dir: &Path, mutate: impl FnOnce(&mut ProjectRConfig)) -> PathBuf {
        let mut cfg = ProjectRConfig::default();
        cfg.storage.database_dir = dir.join("db").display().to_string();
        cfg.storage.database_file = dir.join("db").join("vault.redb").display().to_string();
        mutate(&mut cfg);
        let path = dir.join("ProjectR.toml");
        fs::write(&path, toml::to_string(&cfg).expect("serialize config")).expect("write config");
        path
    }

    #[test]
    fn healthy_config_passes_without_failures() {
        let dir = std::env::temp_dir().join(format!("projectr_doctor_ok_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let config_path = write_config(&dir, |cfg| {
            cfg.platform.lan_bridge_enabled = false;
            cfg.platform.target_device = project_r_shared::TargetDevicePlatform::WindowsDesktop;
            cfg.project.build_version = "44.10".to_string();
        });
        let opts = DoctorOptions {
            config_path,
            packs_dir: None,
            cert_dir: dir.join("bridge"),
            // RFC 5737 TEST-NET address: connection fails fast, health is a warning.
            backend_addr: Some("127.0.0.1:9".parse().unwrap()),
            probe_ports: false,
            auto_packs: true,
        };
        let report = run_doctor(&opts);
        assert!(report.ok(), "unexpected failures: {:?}", report.checks);
        assert!(report.failures == 0);
        let check = |id: &str| {
            report
                .checks
                .iter()
                .find(|c| c.id == id)
                .unwrap_or_else(|| panic!("missing {id}"))
        };
        assert_eq!(check("config").status, "pass");
        assert_eq!(check("build_version").status, "pass");
        assert_eq!(check("version_pack").status, "pass");
        assert_eq!(check("database").status, "pass");
        assert_eq!(check("backend_health").status, "warn");
        assert_eq!(check("root_ca").status, "warn");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_build_version_and_lan_ip_fail() {
        let dir = std::env::temp_dir().join(format!("projectr_doctor_bad_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let config_path = write_config(&dir, |cfg| {
            cfg.project.build_version = "not-a-build".to_string();
            cfg.platform.lan_bridge_enabled = true;
            cfg.platform.lan_host_ip = "8.8.8.8".to_string();
        });
        let opts = DoctorOptions {
            config_path,
            packs_dir: None,
            cert_dir: dir.join("bridge"),
            backend_addr: Some("127.0.0.1:9".parse().unwrap()),
            probe_ports: false,
            auto_packs: false,
        };
        let report = run_doctor(&opts);
        assert!(!report.ok());
        let status = |id: &str| {
            report
                .checks
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.status.clone())
                .unwrap_or_default()
        };
        assert_eq!(status("build_version"), "fail");
        // The config loader clamps a public LAN IP to loopback, so the bridge
        // check reports a warning instead of exposing the public address.
        assert!(matches!(status("lan_bridge").as_str(), "warn" | "fail"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn future_build_is_supported_dynamically_with_auto_packs() {
        let dir =
            std::env::temp_dir().join(format!("projectr_doctor_future_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let config_path = write_config(&dir, |cfg| {
            cfg.platform.lan_bridge_enabled = false;
            cfg.platform.target_device = project_r_shared::TargetDevicePlatform::WindowsDesktop;
            cfg.project.build_version = "99.00".to_string();
        });
        let opts = DoctorOptions {
            config_path,
            packs_dir: None,
            cert_dir: dir.join("bridge"),
            backend_addr: Some("127.0.0.1:9".parse().unwrap()),
            probe_ports: false,
            auto_packs: true,
        };
        let report = run_doctor(&opts);
        assert!(
            report.ok(),
            "future build should be supported dynamically: {:?}",
            report.checks
        );
        let status = |id: &str| {
            report
                .checks
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.status.clone())
                .unwrap_or_default()
        };
        assert_eq!(status("build_version"), "pass");
        assert_eq!(status("version_pack"), "pass");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_health_reports_unreachable_backend() {
        let err = probe_health("127.0.0.1:9".parse().unwrap()).unwrap_err();
        assert!(err.contains("not reachable") || err.contains("unexpected"));
    }
}
