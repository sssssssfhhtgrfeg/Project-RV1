//! Auto-updater: checks a configurable manifest URL, verifies the SHA-256 of
//! the downloaded launcher and stages the replacement.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const UPDATE_FILE_NAME: &str = "ProjectR-Launcher.update";
pub const MANIFEST_URL_ENV: &str = "PROJECTR_UPDATE_MANIFEST_URL";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdateManifest {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default, alias = "download_url", alias = "downloadUrl")]
    pub url: String,
    #[serde(default)]
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub available: bool,
    pub latest_version: String,
    pub notes: String,
    pub download_url: String,
    pub sha256: String,
    pub current_version: String,
}

pub fn manifest_url_for_port(port: u16) -> String {
    std::env::var(MANIFEST_URL_ENV)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("http://127.0.0.1:{port}/api/projectr/updates/manifest"))
}

fn numeric_parts(version: &str) -> Vec<u64> {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    trimmed
        .split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u64>().unwrap_or(0)
        })
        .collect()
}

/// True when `latest` is strictly newer than `current` using dotted numeric
/// comparison (for example 0.31.40 → 0.32.0 is newer, 0.31.40 → 0.31.4 is not).
pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let a = numeric_parts(latest);
    let b = numeric_parts(current);
    let len = a.len().max(b.len());
    for i in 0..len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

pub fn parse_manifest(body: &str) -> Result<UpdateManifest, String> {
    let manifest: UpdateManifest =
        serde_json::from_str(body).map_err(|e| format!("Invalid update manifest JSON: {e}"))?;
    if manifest.version.trim().is_empty() {
        return Err("Update manifest is missing 'version'.".to_string());
    }
    Ok(manifest)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn http_get_bytes(url: &str, timeout: Duration, max_bytes: usize) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new().timeout(timeout).build();
    let response = agent
        .get(url)
        .call()
        .map_err(|e| format!("Update request to {url} failed: {e}"))?;
    let mut bytes: Vec<u8> = Vec::new();
    response
        .into_reader()
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Failed reading update response: {e}"))?;
    if bytes.len() > max_bytes {
        return Err(format!("Update response exceeds {max_bytes} bytes."));
    }
    Ok(bytes)
}

/// Fetch the manifest (http or https) and compare it with `current_version`.
pub fn check_for_update(manifest_url: &str, current_version: &str) -> Result<UpdateInfo, String> {
    let url = manifest_url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Manifest URL must start with http:// or https://.".to_string());
    }
    let bytes = http_get_bytes(url, Duration::from_secs(6), 256 * 1024)?;
    let body = String::from_utf8(bytes).map_err(|e| format!("Manifest is not UTF-8: {e}"))?;
    let manifest = parse_manifest(&body)?;
    let latest = manifest
        .version
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let available = is_newer_version(&latest, current_version);
    Ok(UpdateInfo {
        available,
        latest_version: latest,
        notes: manifest.notes,
        download_url: manifest.url,
        sha256: manifest.sha256,
        current_version: current_version.to_string(),
    })
}

/// Download the update file into `dest_dir` as `ProjectR-Launcher.update` and
/// verify its SHA-256 when the manifest provides one.
pub fn download_update(info: &UpdateInfo, dest_dir: &Path) -> Result<PathBuf, String> {
    if !(info.download_url.starts_with("http://") || info.download_url.starts_with("https://")) {
        return Err("Update manifest has no valid http(s) download URL.".to_string());
    }
    let bytes = http_get_bytes(
        &info.download_url,
        Duration::from_secs(120),
        128 * 1024 * 1024,
    )?;
    if bytes.is_empty() {
        return Err("Downloaded update file is empty.".to_string());
    }
    let expected = info.sha256.trim().to_ascii_lowercase();
    if !expected.is_empty() {
        let actual = sha256_hex(&bytes);
        if actual != expected {
            return Err(format!(
                "SHA-256 mismatch: expected {expected}, got {actual}. The update was not saved."
            ));
        }
    }
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed creating {}: {e}", dest_dir.display()))?;
    let dest = dest_dir.join(UPDATE_FILE_NAME);
    fs::write(&dest, &bytes).map_err(|e| format!("Failed writing {}: {e}", dest.display()))?;
    Ok(dest)
}

/// Replace the running launcher with the staged update.
/// On Windows a detached `cmd` helper waits for this process to exit, swaps
/// the executable and restarts it. On other platforms the file is staged only.
pub fn apply_update_windows(update_file: &Path) -> Result<String, String> {
    if !update_file.is_file() {
        return Err(format!(
            "Staged update {} does not exist.",
            update_file.display()
        ));
    }
    let current_exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;

    #[cfg(windows)]
    {
        let pid = std::process::id();
        let helper = std::env::temp_dir().join(format!("projectr_launcher_update_{pid}.cmd"));
        let script = format!(
            "@echo off\r\n:wait\r\ntasklist /FI \"PID eq {pid}\" 2>nul | find \"{pid}\" >nul\r\nif not errorlevel 1 (\r\n  ping -n 2 127.0.0.1 >nul\r\n  goto wait\r\n)\r\nmove /Y \"{}\" \"{}\" >nul\r\nstart \"\" \"{}\"\r\n",
            update_file.display(),
            current_exe.display(),
            current_exe.display()
        );
        fs::write(&helper, script).map_err(|e| format!("Failed writing update helper: {e}"))?;
        std::process::Command::new("cmd")
            .arg("/C")
            .arg(&helper)
            .spawn()
            .map_err(|e| format!("Failed starting update helper: {e}"))?;
        Ok(format!(
            "Update staged. The launcher will exit, replace {} and restart.",
            current_exe.display()
        ))
    }

    #[cfg(not(windows))]
    {
        Ok(format!(
            "Update staged at {}. Close the launcher and replace {} with it.",
            update_file.display(),
            current_exe.display()
        ))
    }
}

/// Result of a one-call auto-update run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoUpdateReport {
    pub update_available: bool,
    pub latest_version: String,
    pub staged_path: Option<String>,
    pub message: String,
}

/// Check the manifest, download and verify a newer launcher, then apply or
/// stage it. Returns `Ok` with `update_available = false` when current.
pub fn auto_update_launcher(
    manifest_url: &str,
    current_version: &str,
    dest_dir: &Path,
) -> Result<AutoUpdateReport, String> {
    let info = check_for_update(manifest_url, current_version)?;
    if !info.available {
        return Ok(AutoUpdateReport {
            update_available: false,
            latest_version: info.latest_version.clone(),
            staged_path: None,
            message: format!(
                "Launcher is up to date (current {}, latest {}).",
                info.current_version, info.latest_version
            ),
        });
    }
    if info.download_url.trim().is_empty() {
        return Err(format!(
            "Update {} is available, but the manifest has no download URL.",
            info.latest_version
        ));
    }
    let hash = info.sha256.trim();
    if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Update manifest has no valid SHA-256; refusing to auto-update.".to_string());
    }
    let staged = download_update(&info, dest_dir)?;
    let message = apply_update_windows(&staged)?;
    Ok(AutoUpdateReport {
        update_available: true,
        latest_version: info.latest_version.clone(),
        staged_path: Some(staged.display().to_string()),
        message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn version_comparison_is_numeric_per_segment() {
        assert!(is_newer_version("0.32.0", "0.31.40"));
        assert!(is_newer_version("0.31.41", "0.31.40"));
        assert!(is_newer_version("1.0.0", "0.99.99"));
        assert!(is_newer_version("v0.32.0", "0.31.40"));
        assert!(!is_newer_version("0.31.40", "0.31.40"));
        assert!(!is_newer_version("0.31.4", "0.31.40"));
        assert!(!is_newer_version("0.30.99", "0.31.40"));
        assert!(is_newer_version("0.31.40.1", "0.31.40"));
    }

    #[test]
    fn manifest_json_parsing() {
        let body = r#"{"version":"0.32.0","notes":"Shield + orchestrator","url":"https://example.invalid/ProjectR-Launcher.exe","sha256":"ABCDEF"}"#;
        let m = parse_manifest(body).unwrap();
        assert_eq!(m.version, "0.32.0");
        assert_eq!(m.notes, "Shield + orchestrator");
        assert_eq!(m.url, "https://example.invalid/ProjectR-Launcher.exe");
        assert_eq!(m.sha256.to_ascii_lowercase(), "abcdef");
        // Missing optional fields are allowed when version exists.
        let minimal = parse_manifest(r#"{"version":"1.2.3"}"#).unwrap();
        assert_eq!(minimal.notes, "");
        assert!(parse_manifest("{}").is_err());
        assert!(parse_manifest("not json").is_err());
        // snake_case download_url alias.
        let alias = parse_manifest(r#"{"version":"2.0.0","download_url":"http://x/y"}"#).unwrap();
        assert_eq!(alias.url, "http://x/y");
    }

    #[test]
    fn sha256_hex_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    fn spawn_http_server(body: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn check_download_and_verify_sha256_over_http() {
        let payload = b"fake-launcher-binary-payload".to_vec();
        let (exe_url, exe_handle) = spawn_http_server(payload.clone());
        let sha = sha256_hex(&payload);
        let manifest = format!(
            r#"{{"version":"9.9.9","notes":"test","url":"{exe_url}/ProjectR-Launcher.exe","sha256":"{sha}"}}"#
        );
        let (manifest_url, manifest_handle) = spawn_http_server(manifest.into_bytes());

        let info = check_for_update(&format!("{manifest_url}/manifest.json"), "0.31.40").unwrap();
        assert!(info.available);
        assert_eq!(info.latest_version, "9.9.9");
        assert_eq!(info.current_version, "0.31.40");

        let dir = std::env::temp_dir().join(format!(
            "projectr_launcher_update_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let staged = download_update(&info, &dir).unwrap();
        assert_eq!(staged.file_name().unwrap(), UPDATE_FILE_NAME);
        assert_eq!(fs::read(&staged).unwrap(), payload);

        // Wrong checksum must fail and not leave a file behind.
        let bad_dir = dir.join("bad");
        let mut bad = info.clone();
        bad.sha256 = "0".repeat(64);
        assert!(download_update(&bad, &bad_dir).is_err());
        assert!(!bad_dir.join(UPDATE_FILE_NAME).exists());

        // Non-Windows staging path returns a message mentioning the file.
        let staged_msg = apply_update_windows(&staged).unwrap();
        assert!(staged_msg.contains("ProjectR-Launcher.update"));

        let _ = fs::remove_dir_all(&dir);
        drop(manifest_handle);
        drop(exe_handle);
    }

    #[test]
    fn auto_update_launcher_reports_current_and_stages_newer_build() {
        let manifest = r#"{"version":"0.31.40","notes":"","url":"http://127.0.0.1/x","sha256":""}"#;
        let (manifest_url, handle) = spawn_http_server(manifest.as_bytes().to_vec());
        let dir =
            std::env::temp_dir().join(format!("projectr_launcher_auto_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let report = auto_update_launcher(&manifest_url, "0.31.40", &dir).unwrap();
        assert!(!report.update_available);
        assert!(report.staged_path.is_none());
        drop(handle);

        let payload = b"fake-launcher-binary-payload-2".to_vec();
        let (exe_url, exe_handle) = spawn_http_server(payload.clone());
        let sha = sha256_hex(&payload);
        let manifest = format!(
            r#"{{"version":"9.9.9","notes":"test","url":"{exe_url}/ProjectR-Launcher.exe","sha256":"{sha}"}}"#
        );
        let (manifest_url, manifest_handle) = spawn_http_server(manifest.into_bytes());
        let report =
            auto_update_launcher(&format!("{manifest_url}/manifest.json"), "0.31.40", &dir)
                .unwrap();
        assert!(report.update_available);
        assert_eq!(report.latest_version, "9.9.9");
        let staged = report.staged_path.expect("staged path");
        assert_eq!(fs::read(&staged).unwrap(), payload);
        assert!(report.message.contains("Update staged"));
        let _ = fs::remove_dir_all(&dir);
        drop(manifest_handle);
        drop(exe_handle);
    }

    #[test]
    fn auto_update_rejects_missing_url_and_missing_or_invalid_sha256() {
        let dir = std::env::temp_dir().join(format!(
            "projectr_launcher_auto_reject_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);

        let no_url = r#"{"version":"9.9.9","notes":"","sha256":""}"#;
        let (url, _handle) = spawn_http_server(no_url.as_bytes().to_vec());
        let err = auto_update_launcher(&url, "0.31.40", &dir).unwrap_err();
        assert!(err.contains("download URL"), "{err}");

        let no_sha = r#"{"version":"9.9.9","notes":"","url":"http://127.0.0.1:1/ProjectR-Launcher.exe","sha256":""}"#;
        let (url, _handle) = spawn_http_server(no_sha.as_bytes().to_vec());
        let err = auto_update_launcher(&url, "0.31.40", &dir).unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");

        let short_sha = r#"{"version":"9.9.9","notes":"","url":"http://127.0.0.1:1/ProjectR-Launcher.exe","sha256":"ABCDEF"}"#;
        let (url, _handle) = spawn_http_server(short_sha.as_bytes().to_vec());
        let err = auto_update_launcher(&url, "0.31.40", &dir).unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn current_version_is_not_an_update() {
        let manifest = r#"{"version":"0.31.40","notes":"","url":"http://127.0.0.1/x","sha256":""}"#;
        let (manifest_url, handle) = spawn_http_server(manifest.as_bytes().to_vec());
        let info = check_for_update(&manifest_url, "0.31.40").unwrap();
        assert!(!info.available);
        drop(handle);
        assert!(check_for_update("ftp://example.com/x", "0.31.40").is_err());
    }
}
