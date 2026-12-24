//! Auto-updater: checks a configurable manifest URL (published GitHub release
//! first, local backend second), selects the asset for this OS/architecture,
//! verifies a real SHA-256 and installs/stages the replacement.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const UPDATE_FILE_NAME: &str = "ProjectR-Launcher.update";
pub const PACKAGE_FILE_PREFIX: &str = "ProjectR-Package.update";
pub const MANIFEST_URL_ENV: &str = "PROJECTR_UPDATE_MANIFEST_URL";
pub const DEFAULT_REMOTE_MANIFEST_URL: &str =
    "https://github.com/sssssssfhhtgrfeg/Project-RV1/releases/latest/download/latest.json";

const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_DOWNLOAD_BYTES: usize = 512 * 1024 * 1024;

/// One downloadable asset for a specific platform/architecture.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UpdatePlatformAsset {
    #[serde(default, alias = "download_url", alias = "downloadUrl")]
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default, alias = "fileName", alias = "filename")]
    pub file_name: Option<String>,
}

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
    #[serde(default)]
    pub platforms: BTreeMap<String, UpdatePlatformAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub available: bool,
    pub latest_version: String,
    pub notes: String,
    pub download_url: String,
    pub sha256: String,
    pub current_version: String,
    #[serde(default)]
    pub platform: String,
}

/// Normalize platform aliases to the six canonical desktop keys used by the
/// release manifest: windows-x64, windows-arm64, linux-x64, linux-arm64,
/// macos-arm64, macos-x64.
pub fn canonical_platform_key(raw: &str) -> Option<String> {
    let key = raw.trim().to_ascii_lowercase().replace('_', "-");
    let canonical = match key.as_str() {
        "windows-x64" | "windows-x86-64" | "windows-amd64" | "win64" | "win-x64" | "windows" => {
            "windows-x64"
        }
        "windows-arm64" | "windows-aarch64" | "win-arm64" | "windows-arm" => "windows-arm64",
        "linux-x64" | "linux-x86-64" | "linux-amd64" | "linux" => "linux-x64",
        "linux-arm64" | "linux-aarch64" | "linux-arm" => "linux-arm64",
        "macos-arm64" | "macos-aarch64" | "darwin-arm64" | "osx-arm64" | "macos" => "macos-arm64",
        "macos-x64" | "macos-x86-64" | "darwin-x64" | "darwin-amd64" | "osx-x64"
        | "macos-intel" => "macos-x64",
        _ => return None,
    };
    Some(canonical.to_string())
}

/// Map Rust's `std::env::consts::{OS, ARCH}` values (or common aliases) to a
/// canonical manifest platform key.
pub fn platform_key_for(os: &str, arch: &str) -> Option<String> {
    let os = os.trim().to_ascii_lowercase();
    let arch = arch.trim().to_ascii_lowercase().replace('-', "_");
    let os = match os.as_str() {
        "windows" | "win32" | "windows_nt" => "windows",
        "macos" | "darwin" | "osx" | "mac" => "macos",
        "linux" => "linux",
        _ => return None,
    };
    let arch = match arch.as_str() {
        "x86_64" | "amd64" | "x64" => "x64",
        "aarch64" | "arm64" => "arm64",
        _ => return None,
    };
    canonical_platform_key(&format!("{os}-{arch}"))
}

pub fn current_platform_key() -> Option<String> {
    platform_key_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub fn local_manifest_url_for_port(port: u16) -> String {
    format!("http://127.0.0.1:{port}/api/projectr/updates/manifest")
}

/// Sources used by the launcher. An explicit `PROJECTR_UPDATE_MANIFEST_URL`
/// wins; otherwise the published GitHub `latest.json` is tried first and the
/// local backend manifest is the offline fallback.
pub fn manifest_sources_for_port(port: u16) -> Vec<String> {
    if let Ok(custom) = std::env::var(MANIFEST_URL_ENV) {
        let custom = custom.trim().to_string();
        if !custom.is_empty() {
            return vec![custom];
        }
    }
    vec![
        DEFAULT_REMOTE_MANIFEST_URL.to_string(),
        local_manifest_url_for_port(port),
    ]
}

pub fn manifest_url_for_port(port: u16) -> String {
    manifest_sources_for_port(port)
        .into_iter()
        .next()
        .unwrap_or_else(|| DEFAULT_REMOTE_MANIFEST_URL.to_string())
}

/// Build the ordered source list for a URL shown in the launcher. If the URL
/// is the published default, the local backend manifest is appended as a
/// fallback; custom URLs are used alone.
pub fn manifest_sources(primary_url: &str, local_url: &str) -> Vec<String> {
    let primary = primary_url.trim();
    if primary.is_empty() {
        return vec![local_url.to_string()];
    }
    if primary == DEFAULT_REMOTE_MANIFEST_URL && !local_url.trim().is_empty() {
        vec![primary.to_string(), local_url.trim().to_string()]
    } else {
        vec![primary.to_string()]
    }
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

/// Choose the asset for `platform_key` from a parsed manifest. A manifest with
/// a non-empty `platforms` map never falls back to another platform's asset.
/// Legacy manifests without `platforms` use the top-level `url`/`sha256`.
pub fn select_platform_asset(
    manifest: &UpdateManifest,
    platform_key: Option<&str>,
) -> Option<UpdatePlatformAsset> {
    if !manifest.platforms.is_empty() {
        let wanted = platform_key.and_then(canonical_platform_key)?;
        for (name, asset) in &manifest.platforms {
            if canonical_platform_key(name).as_deref() == Some(wanted.as_str())
                && !asset.url.trim().is_empty()
            {
                return Some(asset.clone());
            }
        }
        return None;
    }
    if !manifest.url.trim().is_empty() {
        return Some(UpdatePlatformAsset {
            url: manifest.url.clone(),
            sha256: manifest.sha256.clone(),
            file_name: None,
        });
    }
    None
}

/// A real SHA-256 is exactly 64 hexadecimal characters. Empty or short values
/// are rejected instead of silently skipping integrity checks.
pub fn validate_sha256_hex(raw: &str) -> Result<String, String> {
    let value = raw.trim().to_ascii_lowercase();
    if value.len() != 64 || !value.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("expected 64 hexadecimal characters".to_string());
    }
    Ok(value)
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
        .set(
            "User-Agent",
            concat!("ProjectR-Launcher/", env!("CARGO_PKG_VERSION")),
        )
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

/// Fetch one manifest and compare it with `current_version` for this machine.
pub fn check_for_update(manifest_url: &str, current_version: &str) -> Result<UpdateInfo, String> {
    check_for_update_for_platform(
        manifest_url,
        current_version,
        current_platform_key().as_deref(),
    )
}

/// Fetch one manifest for an explicit platform key (used by tests and
/// cross-platform tooling).
pub fn check_for_update_for_platform(
    manifest_url: &str,
    current_version: &str,
    platform_key: Option<&str>,
) -> Result<UpdateInfo, String> {
    let url = manifest_url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Manifest URL must start with http:// or https://.".to_string());
    }
    let bytes = http_get_bytes(url, Duration::from_secs(6), MAX_MANIFEST_BYTES)?;
    let body = String::from_utf8(bytes).map_err(|e| format!("Manifest is not UTF-8: {e}"))?;
    let manifest = parse_manifest(&body)?;
    let latest = manifest
        .version
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    let available = is_newer_version(&latest, current_version);
    let platform = platform_key
        .and_then(canonical_platform_key)
        .unwrap_or_else(|| platform_key.unwrap_or("unknown").to_string());
    let asset = select_platform_asset(&manifest, platform_key);
    Ok(UpdateInfo {
        available,
        latest_version: latest,
        notes: manifest.notes,
        download_url: asset.as_ref().map(|a| a.url.clone()).unwrap_or_default(),
        sha256: asset.as_ref().map(|a| a.sha256.clone()).unwrap_or_default(),
        current_version: current_version.to_string(),
        platform,
    })
}

/// Try manifest sources in order. If the published manifest is newer but has
/// no asset for this platform, continue to the next source (for example the
/// local backend) before giving up.
pub fn check_for_update_sources(
    sources: &[String],
    current_version: &str,
) -> Result<UpdateInfo, String> {
    let mut errors: Vec<String> = Vec::new();
    let mut partial: Option<UpdateInfo> = None;
    for source in sources {
        let source = source.trim();
        if source.is_empty() {
            continue;
        }
        match check_for_update(source, current_version) {
            Ok(info) => {
                if !info.available || !info.download_url.trim().is_empty() {
                    return Ok(info);
                }
                partial = Some(info);
                errors.push(format!(
                    "{source}: update has no download asset for {}",
                    current_platform_key().unwrap_or_else(|| "this platform".to_string())
                ));
            }
            Err(err) => errors.push(format!("{source}: {err}")),
        }
    }
    if let Some(info) = partial {
        return Ok(info);
    }
    Err(format!(
        "Could not read any update manifest: {}",
        errors.join("; ")
    ))
}

fn archive_kind_from_url(url: &str) -> Option<&'static str> {
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    if path.ends_with(".tar.gz") || path.ends_with(".tgz") || path.ends_with(".tar") {
        Some("tar.gz")
    } else if path.ends_with(".zip") {
        Some("zip")
    } else {
        None
    }
}

fn looks_like_archive_file(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    let read = file.read(&mut magic).unwrap_or(0);
    (read >= 4 && &magic == b"PK\x03\x04") || (read >= 2 && magic[0] == 0x1f && magic[1] == 0x8b)
}

/// Download the selected asset into `dest_dir` and verify its SHA-256.
/// Launcher binaries are saved as `ProjectR-Launcher.update`; release bundles
/// (`.zip` / `.tar.gz`) are saved as a package and are never treated as an
/// executable.
pub fn download_update(info: &UpdateInfo, dest_dir: &Path) -> Result<PathBuf, String> {
    if !(info.download_url.starts_with("http://") || info.download_url.starts_with("https://")) {
        return Err("Update manifest has no valid http(s) download URL.".to_string());
    }
    let expected = validate_sha256_hex(&info.sha256).map_err(|why| {
        format!("Update manifest has no valid SHA-256 ({why}); refusing to download.")
    })?;
    let bytes = http_get_bytes(
        &info.download_url,
        Duration::from_secs(180),
        MAX_DOWNLOAD_BYTES,
    )?;
    if bytes.is_empty() {
        return Err("Downloaded update file is empty.".to_string());
    }
    let actual = sha256_hex(&bytes);
    if actual != expected {
        return Err(format!(
            "SHA-256 mismatch: expected {expected}, got {actual}. The update was not saved."
        ));
    }
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed creating {}: {e}", dest_dir.display()))?;
    let file_name = match archive_kind_from_url(&info.download_url) {
        Some(kind) => format!("{PACKAGE_FILE_PREFIX}.{kind}"),
        None => UPDATE_FILE_NAME.to_string(),
    };
    let dest = dest_dir.join(file_name);
    let temp = dest.with_extension("part");
    fs::write(&temp, &bytes).map_err(|e| format!("Failed writing {}: {e}", temp.display()))?;
    fs::rename(&temp, &dest).map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!("Failed saving {}: {e}", dest.display())
    })?;
    Ok(dest)
}

/// Install `update_file` on this platform. Archives are reported as downloaded
/// packages; raw launcher binaries replace the running launcher.
pub fn apply_update(update_file: &Path) -> Result<String, String> {
    if !update_file.is_file() {
        return Err(format!(
            "Staged update {} does not exist.",
            update_file.display()
        ));
    }
    if looks_like_archive_file(update_file) {
        return Ok(format!(
            "Release package downloaded to {}. Extract it and run the included installer; the launcher was not overwritten.",
            update_file.display()
        ));
    }
    if cfg!(test) {
        return Ok(format!(
            "Update staged at {}. Restart the launcher to use it.",
            update_file.display()
        ));
    }
    #[cfg(windows)]
    {
        apply_update_windows(update_file)
    }
    #[cfg(unix)]
    {
        apply_update_unix(update_file)
    }
    #[cfg(not(any(windows, unix)))]
    {
        apply_update_windows(update_file)
    }
}

/// Unix install: atomically swap the executable and restart when the running
/// file is the real launcher. Test harnesses and read-only installs fall back
/// to a clear staged-update message.
#[cfg(unix)]
pub fn apply_update_unix(update_file: &Path) -> Result<String, String> {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    if !update_file.is_file() {
        return Err(format!(
            "Staged update {} does not exist.",
            update_file.display()
        ));
    }
    let current_exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let executable_name = current_exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if !executable_name.eq_ignore_ascii_case("ProjectR-Launcher") {
        return Ok(format!(
            "Update staged at {}. Close the launcher and replace {} with it.",
            update_file.display(),
            current_exe.display()
        ));
    }
    fs::set_permissions(update_file, fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("Failed marking update executable: {e}"))?;
    let backup = current_exe.with_extension("old");
    let _ = fs::remove_file(&backup);
    if let Err(err) = fs::rename(&current_exe, &backup) {
        return Ok(format!(
            "Update staged at {}. Could not replace {} ({err}); close the launcher and move the update into place.",
            update_file.display(),
            current_exe.display()
        ));
    }
    if let Err(err) = fs::rename(update_file, &current_exe) {
        let _ = fs::rename(&backup, &current_exe);
        return Err(format!(
            "Could not install update at {} ({err}). Previous launcher restored.",
            current_exe.display()
        ));
    }
    let _ = fs::remove_file(&backup);
    match Command::new(&current_exe).spawn() {
        Ok(_) => Ok(format!(
            "Update installed to {}. Live reload started.",
            current_exe.display()
        )),
        Err(err) => Ok(format!(
            "Update installed to {}. Restart the launcher to use it ({err}).",
            current_exe.display()
        )),
    }
}

/// Replace the running launcher with the staged update.
/// On Windows a detached `cmd` helper waits for this process to exit, swaps
/// the executable and restarts it. On other platforms the file is staged only.
#[allow(dead_code)]
pub fn apply_update_windows(update_file: &Path) -> Result<String, String> {
    if !update_file.is_file() {
        return Err(format!(
            "Staged update {} does not exist.",
            update_file.display()
        ));
    }
    let current_exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    if cfg!(test) {
        return Ok(format!(
            "Update staged at {}. Restart the launcher to use it.",
            update_file.display()
        ));
    }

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

fn finish_auto_update(info: UpdateInfo, dest_dir: &Path) -> Result<AutoUpdateReport, String> {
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
            "Update {} is available for {}, but the manifest has no download URL for it.",
            info.latest_version, info.platform
        ));
    }
    validate_sha256_hex(&info.sha256).map_err(|why| {
        format!(
            "Update manifest has no valid SHA-256 for {} ({why}); refusing to auto-update.",
            info.platform
        )
    })?;
    let staged = download_update(&info, dest_dir)?;
    let message = apply_update(&staged)?;
    Ok(AutoUpdateReport {
        update_available: true,
        latest_version: info.latest_version.clone(),
        staged_path: Some(staged.display().to_string()),
        message,
    })
}

/// Check the manifest, download and verify a newer launcher/package, then
/// apply or stage it. Returns `Ok` with `update_available = false` when current.
#[allow(dead_code)]
pub fn auto_update_launcher(
    manifest_url: &str,
    current_version: &str,
    dest_dir: &Path,
) -> Result<AutoUpdateReport, String> {
    let info = check_for_update(manifest_url, current_version)?;
    finish_auto_update(info, dest_dir)
}

/// Like [`auto_update_launcher`] but tries the published manifest first and
/// the local backend manifest second.
pub fn auto_update_launcher_sources(
    sources: &[String],
    current_version: &str,
    dest_dir: &Path,
) -> Result<AutoUpdateReport, String> {
    let info = check_for_update_sources(sources, current_version)?;
    finish_auto_update(info, dest_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn spawn_http_server(body: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            for _ in 0..4 {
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
    fn manifest_json_parsing_and_platform_selection() {
        let body = r#"{
            "version":"0.32.0",
            "notes":"Shield + orchestrator",
            "url":"https://example.invalid/ProjectR-Launcher.exe",
            "sha256":"ABCDEF",
            "platforms":{
                "win64":{"url":"https://example.invalid/win.exe","sha256":"aa"},
                "windows-arm64":{"url":"https://example.invalid/win-arm.exe","sha256":"bb"},
                "linux-x86_64":{"url":"https://example.invalid/linux","sha256":"cc"},
                "linux-aarch64":{"url":"https://example.invalid/linux-arm","sha256":"dd"},
                "darwin-arm64":{"url":"https://example.invalid/mac-arm","sha256":"ee"},
                "macos-intel":{"url":"https://example.invalid/mac-x64","sha256":"ff"}
            }
        }"#;
        let m = parse_manifest(body).unwrap();
        assert_eq!(m.version, "0.32.0");
        assert_eq!(m.notes, "Shield + orchestrator");
        assert_eq!(m.url, "https://example.invalid/ProjectR-Launcher.exe");
        assert_eq!(m.sha256.to_ascii_lowercase(), "abcdef");
        assert_eq!(m.platforms.len(), 6);
        for (key, expected) in [
            ("windows-x64", "win.exe"),
            ("windows-arm64", "win-arm.exe"),
            ("linux-x64", "linux"),
            ("linux-arm64", "linux-arm"),
            ("macos-arm64", "mac-arm"),
            ("macos-x64", "mac-x64"),
        ] {
            let asset = select_platform_asset(&m, Some(key)).unwrap_or_default();
            assert!(asset.url.ends_with(expected), "{key}: {asset:?}");
        }
        // A multi-platform manifest must never hand a Windows file to Linux.
        assert!(select_platform_asset(&m, Some("solaris-sparc")).is_none());

        // Legacy manifest still works without a platforms map.
        let legacy = parse_manifest(r#"{"version":"2.0.0","download_url":"http://x/y"}"#).unwrap();
        assert_eq!(
            select_platform_asset(&legacy, Some("linux-x64"))
                .unwrap()
                .url,
            "http://x/y"
        );
        let minimal = parse_manifest(r#"{"version":"1.2.3"}"#).unwrap();
        assert_eq!(minimal.notes, "");
        assert!(parse_manifest("{}").is_err());
        assert!(parse_manifest("not json").is_err());
    }

    #[test]
    fn platform_aliases_map_to_canonical_desktop_keys() {
        assert_eq!(
            platform_key_for("linux", "x86_64").as_deref(),
            Some("linux-x64")
        );
        assert_eq!(
            platform_key_for("linux", "aarch64").as_deref(),
            Some("linux-arm64")
        );
        assert_eq!(
            platform_key_for("windows", "x86_64").as_deref(),
            Some("windows-x64")
        );
        assert_eq!(
            platform_key_for("windows", "aarch64").as_deref(),
            Some("windows-arm64")
        );
        assert_eq!(
            platform_key_for("macos", "arm64").as_deref(),
            Some("macos-arm64")
        );
        assert_eq!(
            platform_key_for("darwin", "x86_64").as_deref(),
            Some("macos-x64")
        );
        assert_eq!(
            canonical_platform_key("win64").as_deref(),
            Some("windows-x64")
        );
        assert_eq!(
            canonical_platform_key("macos-intel").as_deref(),
            Some("macos-x64")
        );
        assert!(platform_key_for("plan9", "mips").is_none());
    }

    #[test]
    fn sha256_hex_matches_known_vector_and_validation_requires_64_hex() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert!(validate_sha256_hex("ABCDEF").is_err());
        assert!(validate_sha256_hex("").is_err());
        assert!(validate_sha256_hex(&"g".repeat(64)).is_err());
        assert!(validate_sha256_hex(&"a".repeat(64)).is_ok());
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

        // Missing/short SHA must fail before download.
        let mut missing = info.clone();
        missing.sha256 = String::new();
        assert!(download_update(&missing, &bad_dir).is_err());

        // Non-Windows staging path returns a message mentioning the file.
        let staged_msg = apply_update_windows(&staged).unwrap();
        assert!(staged_msg.contains("ProjectR-Launcher.update"));

        let _ = fs::remove_dir_all(&dir);
        drop(manifest_handle);
        drop(exe_handle);
    }

    #[test]
    fn platform_manifest_fetches_only_requested_platform_asset() {
        let payload = b"linux-payload".to_vec();
        let sha = sha256_hex(&payload);
        let manifest = format!(
            r#"{{
                "version":"9.9.9",
                "notes":"platform test",
                "platforms":{{
                    "windows-x64":{{"url":"http://127.0.0.1:1/win.exe","sha256":"{sha}"}},
                    "linux-x64":{{"url":"http://127.0.0.1:1/linux-launcher","sha256":"{sha}"}},
                    "macos-arm64":{{"url":"http://127.0.0.1:1/mac-launcher","sha256":"{sha}"}}
                }}
            }}"#
        );
        let (manifest_url, handle) = spawn_http_server(manifest.into_bytes());
        let linux =
            check_for_update_for_platform(&manifest_url, "1.0.0", Some("linux-x64")).unwrap();
        assert!(linux.available);
        assert_eq!(linux.platform, "linux-x64");
        assert!(linux.download_url.ends_with("linux-launcher"));
        let mac =
            check_for_update_for_platform(&manifest_url, "1.0.0", Some("macos-arm64")).unwrap();
        assert!(mac.download_url.ends_with("mac-launcher"));
        let arm =
            check_for_update_for_platform(&manifest_url, "1.0.0", Some("windows-arm64")).unwrap();
        assert!(arm.available);
        assert!(arm.download_url.is_empty());
        drop(handle);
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

    #[test]
    fn archive_package_is_staged_not_treated_as_executable() {
        let payload = b"PK\x03\x04fake-zip-bundle".to_vec();
        let (url, handle) = spawn_http_server(payload.clone());
        let info = UpdateInfo {
            available: true,
            latest_version: "9.9.9".to_string(),
            notes: String::new(),
            download_url: format!("{url}/ProjectR-Linux-SteamDeck.tar.gz"),
            sha256: sha256_hex(&payload),
            current_version: "1.0.0".to_string(),
            platform: "linux-x64".to_string(),
        };
        let dir = std::env::temp_dir().join(format!(
            "projectr_launcher_package_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let staged = download_update(&info, &dir).unwrap();
        assert!(staged
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(PACKAGE_FILE_PREFIX));
        let msg = apply_update(&staged).unwrap();
        assert!(msg.contains("Release package downloaded"));
        let _ = fs::remove_dir_all(&dir);
        drop(handle);
    }
}
