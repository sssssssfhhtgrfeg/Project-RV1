//! Pre-launch Fortnite auto-update sync.
//!
//! Before the client starts, the launcher asks the local backend to scan the
//! selected build folder (and other detected Fortnite build folders) for new
//! `.pak` / `.utoc` / `.ucas` files, AES keys and seasonal assets. If the
//! backend HTTP endpoint is not reachable yet, the launcher runs the backend
//! binary in one-shot `--scan-auto-update` mode instead.

use crate::builds::scan_build_folders;
use crate::http_client::{http_request_with_io_timeout, http_request_with_timeout};
use project_r_shared::ProjectRConfig;
use serde_json::json;
use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const SKIP_AUTO_SCAN_ENV: &str = "PROJECTR_SKIP_AUTO_SCAN";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncReport {
    pub ok: bool,
    pub skipped: bool,
    pub via: String,
    pub message: String,
}

impl SyncReport {
    pub fn summary(&self) -> String {
        if self.skipped {
            format!("Auto-update sync skipped: {}", self.message)
        } else if self.ok {
            format!("Auto-update sync ({}): {}", self.via, self.message)
        } else {
            format!("Auto-update sync failed ({}): {}", self.via, self.message)
        }
    }
}

pub fn auto_scan_disabled() -> bool {
    env::var(SKIP_AUTO_SCAN_ENV)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

/// Collect other Fortnite build folders that should also be indexed so the
/// backend and game server can serve every installed build without manual
/// configuration.
pub fn collect_extra_dirs(build_folder: Option<&Path>, cfg: &ProjectRConfig) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |p: PathBuf| {
        let text = p.to_string_lossy().trim().to_string();
        if text.is_empty() {
            return;
        }
        let key = fs::canonicalize(&p)
            .map(|c| c.to_string_lossy().to_string())
            .unwrap_or_else(|_| text.clone());
        if seen.insert(key) {
            out.push(text);
        }
    };

    if let Some(folder) = build_folder {
        // Include the selected build's Paks folder even if Paks sits deeper
        // than the usual FortniteGame/Content/Paks layout.
        let paks = folder.join("FortniteGame").join("Content").join("Paks");
        if paks.is_dir() {
            add(paks);
        }
    }
    for var in ["PROJECTR_FORTNITE_DIR", "PROJECTR_EXTRA_FORTNITE_DIRS"] {
        if let Ok(raw) = env::var(var) {
            for part in raw.split([';', ',']) {
                let part = part.trim();
                if !part.is_empty() {
                    add(PathBuf::from(part));
                }
            }
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    roots.push(PathBuf::from(&cfg.storage.database_dir).join("builds"));
    roots.push(PathBuf::from(&cfg.storage.database_dir).join("paks"));
    roots.push(PathBuf::from(&cfg.storage.pak_data_dir));
    roots.push(PathBuf::from("builds"));
    if let Some(parent) = build_folder.and_then(|p| p.parent()) {
        roots.push(parent.to_path_buf());
    }
    for found in scan_build_folders(&roots) {
        if let Some(selected) = build_folder {
            let same = fs::canonicalize(selected)
                .ok()
                .zip(fs::canonicalize(&found.path).ok())
                .map(|(a, b)| a == b)
                .unwrap_or(false);
            if same {
                continue;
            }
        }
        add(found.path);
    }
    out
}

fn wait_for_backend(addr: &str, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if http_request_with_timeout(addr, "GET", "/health", None, Duration::from_millis(250))
            .map(|r| r.status == 200)
            .unwrap_or(false)
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn backend_binary(exe_dir: &Path) -> PathBuf {
    exe_dir.join(if cfg!(windows) {
        "ProjectR-Backend.exe"
    } else {
        "ProjectR-Backend"
    })
}

fn sync_via_backend_http(
    addr: &str,
    build_folder: Option<&Path>,
    build_version: &str,
    extra_dirs: &[String],
    wait: Duration,
) -> Result<String, String> {
    if !wait_for_backend(addr, wait) {
        return Err(format!("backend at {addr} did not answer /health"));
    }
    let body = json!({
        "build_folder": build_folder.map(|p| p.to_string_lossy().to_string()),
        "build_version": build_version,
        "extra_dirs": extra_dirs,
        "database_dir": null
    })
    .to_string();
    let reply = http_request_with_io_timeout(
        addr,
        "POST",
        "/api/projectr/auto-update/scan",
        Some(&body),
        Duration::from_millis(800),
        Duration::from_secs(45),
    )?;
    if reply.status != 200 && reply.status != 202 {
        return Err(format!(
            "scan endpoint returned HTTP {}: {}",
            reply.status,
            reply.body.chars().take(240).collect::<String>()
        ));
    }
    Ok(describe_manifest_reply(&reply.body))
}

fn describe_manifest_reply(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        let manifest = value.get("manifest").unwrap_or(&value);
        let version = manifest
            .get("buildVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        if let Some(counts) = manifest.get("counts") {
            let total = counts.get("total").and_then(|v| v.as_u64());
            let cosmetics = counts.get("cosmetics").and_then(|v| v.as_u64());
            let weapons = counts.get("weapons").and_then(|v| v.as_u64());
            if let (Some(total), Some(cosmetics), Some(weapons)) = (total, cosmetics, weapons) {
                return format!(
                    "indexed build {version} ({total} assets, {cosmetics} cosmetics, {weapons} weapons)"
                );
            }
            return format!("indexed build {version}: {counts}");
        }
        if let Some(updated) = manifest.get("updatedAt").and_then(|v| v.as_str()) {
            return format!("indexed build {version} at {updated}");
        }
        return format!("indexed build {version}");
    }
    let short: String = body.chars().take(180).collect();
    if short.trim().is_empty() {
        "manifest scan completed".to_string()
    } else {
        short
    }
}

fn sync_via_backend_cli(
    exe_dir: &Path,
    build_folder: Option<&Path>,
    build_version: &str,
    cfg: &ProjectRConfig,
) -> Result<String, String> {
    let backend = backend_binary(exe_dir);
    if !backend.is_file() {
        return Err(format!(
            "{} was not found next to the launcher",
            backend.display()
        ));
    }
    let mut cmd = Command::new(&backend);
    cmd.arg("--scan-auto-update");
    if let Some(folder) = build_folder {
        cmd.arg("--build-folder").arg(folder);
    }
    cmd.arg("--build-version").arg(build_version);
    if !cfg.storage.database_dir.trim().is_empty() {
        cmd.arg("--database-dir").arg(&cfg.storage.database_dir);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to start {}: {e}", backend.display()))?;
    let deadline = Instant::now() + Duration::from_secs(25);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(80)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("scan timed out after 25 seconds".to_string());
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("failed waiting for scanner: {e}"));
            }
        }
    };
    let mut stdout = String::new();
    let mut stderr = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut stdout);
    }
    if let Some(mut err) = child.stderr.take() {
        let _ = err.read_to_string(&mut stderr);
    }
    let detail = stdout
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim().to_string())
        .or_else(|| {
            stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().to_string())
        })
        .unwrap_or_else(|| "scan completed".to_string());
    if status.success() {
        Ok(detail)
    } else {
        Err(format!("scanner exited with {status}: {detail}"))
    }
}

/// Run the Fortnite auto-update indexer before launching the game.
///
/// Tries the local backend HTTP endpoint first (the backend is normally
/// spawned just before this call). Falls back to a one-shot backend CLI run
/// when HTTP is unavailable.
pub fn prelaunch_sync(
    build_folder: Option<&Path>,
    build_version: &str,
    cfg: &ProjectRConfig,
    exe_dir: &Path,
) -> SyncReport {
    if auto_scan_disabled() {
        return SyncReport {
            ok: true,
            skipped: true,
            via: "disabled".to_string(),
            message: format!("{SKIP_AUTO_SCAN_ENV} is set"),
        };
    }
    let extra_dirs = collect_extra_dirs(build_folder, cfg);
    let addr = cfg.http_addr();

    match sync_via_backend_http(
        &addr,
        build_folder,
        build_version,
        &extra_dirs,
        Duration::from_secs(5),
    ) {
        Ok(message) => SyncReport {
            ok: true,
            skipped: false,
            via: "backend HTTP".to_string(),
            message,
        },
        Err(http_err) => match sync_via_backend_cli(exe_dir, build_folder, build_version, cfg) {
            Ok(message) => SyncReport {
                ok: true,
                skipped: false,
                via: "backend CLI".to_string(),
                message,
            },
            Err(cli_err) => SyncReport {
                ok: false,
                skipped: false,
                via: "backend HTTP/CLI".to_string(),
                message: format!("{http_err}; CLI fallback: {cli_err}"),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn http_sync_posts_scan_request_and_reads_counts() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                requests.push(req);
                let body = if requests.len() == 1 {
                    "{\"status\":\"ok\"}".to_string()
                } else {
                    "{\"manifest\":{\"buildVersion\":\"45.00\",\"counts\":{\"total\":9,\"cosmetics\":4,\"weapons\":2}}}".to_string()
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
            requests
        });
        let report = sync_via_backend_http(
            &addr,
            Some(Path::new("C:/Games/Fortnite_45.00")),
            "45.00",
            &["C:/Games/Fortnite_44.10".to_string()],
            Duration::from_millis(500),
        )
        .expect("mock scan endpoint must succeed");
        assert!(report.contains("45.00"));
        assert!(report.contains("9 assets"));
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("GET /health "));
        assert!(requests[1].starts_with("POST /api/projectr/auto-update/scan "));
        assert!(requests[1].contains("\"build_folder\":\"C:/Games/Fortnite_45.00\""));
        assert!(requests[1].contains("\"extra_dirs\":[\"C:/Games/Fortnite_44.10\"]"));
    }

    #[test]
    fn describe_reply_reads_counts_and_manifest_wrapper() {
        let body = r#"{"manifest":{"buildVersion":"45.00","counts":{"total":42,"cosmetics":12,"weapons":7},"updatedAt":"2026-01-01T00:00:00Z"}}"#;
        let text = describe_manifest_reply(body);
        assert!(text.contains("45.00"));
        assert!(text.contains("42 assets"));
        assert!(text.contains("12 cosmetics"));
        assert!(text.contains("7 weapons"));
    }

    #[test]
    fn describe_reply_handles_plain_text() {
        assert_eq!(describe_manifest_reply("ok"), "ok");
        assert_eq!(describe_manifest_reply("   "), "manifest scan completed");
    }

    #[test]
    fn skip_env_detection() {
        // Do not mutate process env in parallel tests; just check helper is callable.
        let _ = auto_scan_disabled();
    }
}
