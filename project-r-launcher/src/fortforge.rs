//! FortForge read-only API client and local importer for the launcher.
//!
//! Public catalog endpoints work without a key. Partner data (rich builds,
//! AES keys, mappings metadata) uses `FORTFORGE_API_KEY` from the environment.
//! Imported files go under `<database_dir>/fortforge_imports/<version-id>/`.

use project_r_shared::fortforge::{
    aes_key_count, aes_keys_document, normalize_aes_keys, FortForgeAesBundle, FortForgeBuild,
    FortForgeListResponse, DEFAULT_FORTFORGE_API_BASE, FORTFORGE_API_BASE_ENV,
    FORTFORGE_API_KEY_ENV,
};
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const MAX_MAPPINGS_BYTES: u64 = 128 * 1024 * 1024;

pub fn api_base() -> String {
    std::env::var(FORTFORGE_API_BASE_ENV)
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_FORTFORGE_API_BASE.to_string())
}

pub fn api_key() -> Option<String> {
    std::env::var(FORTFORGE_API_KEY_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn safe_segment(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 96 {
        return None;
    }
    trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        .then(|| trimmed.to_string())
}

fn url_encode(raw: &str) -> String {
    let mut out = String::new();
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(25))
        .user_agent("ProjectR-Launcher/1.0 (+https://github.com/sssssssfhhtgrfeg/Project-RV1)")
        .build()
}

fn get_json(url: &str, key: Option<&str>) -> Result<Value, String> {
    let mut req = agent().get(url).set("Accept", "application/json");
    if let Some(key) = key {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    match req.call() {
        Ok(resp) => {
            let text = resp.into_string().map_err(|e| e.to_string())?;
            serde_json::from_str::<Value>(&text)
                .map_err(|e| format!("Invalid JSON from {url}: {e}"))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            let hint = match code {
                401 | 403 => " (check FORTFORGE_API_KEY and its partner scopes)",
                404 => " (build not found)",
                _ => "",
            };
            Err(format!(
                "FortForge HTTP {code}{hint}: {}",
                body.chars().take(240).collect::<String>()
            ))
        }
        Err(e) => Err(format!("FortForge request failed: {e}")),
    }
}

/// Fetch one page of the public FortForge catalog.
pub fn fetch_builds(
    search: &str,
    platform: &str,
    page: u32,
    per_page: u32,
) -> Result<FortForgeListResponse, String> {
    let mut params: Vec<String> = Vec::new();
    let search = search.trim();
    if !search.is_empty() {
        params.push(format!("search={}", url_encode(search)));
    }
    let platform = platform.trim().to_ascii_lowercase();
    if !platform.is_empty() && platform != "all" {
        params.push(format!("platform={}", url_encode(&platform)));
    }
    params.push(format!("page={}", page.max(1)));
    params.push(format!("per_page={}", per_page.clamp(1, 100)));
    let url = format!("{}/api/v1/builds?{}", api_base(), params.join("&"));
    let value = get_json(&url, None)?;
    serde_json::from_value::<FortForgeListResponse>(value)
        .map_err(|e| format!("Unexpected FortForge builds response: {e}"))
}

/// Fetch one public build record.
pub fn fetch_build_detail(id: &str) -> Result<Value, String> {
    let id = safe_segment(id).ok_or_else(|| "Invalid FortForge build id.".to_string())?;
    let url = format!("{}/api/v1/builds/{}", api_base(), url_encode(&id));
    get_json(&url, None)
}

/// Fetch partner rich build data (`builds:read:all`).
pub fn fetch_rich_build(id: &str) -> Result<Value, String> {
    let key = api_key().ok_or_else(|| {
        format!("{FORTFORGE_API_KEY_ENV} is not set. Add a FortForge partner key to import rich build data and AES keys.")
    })?;
    let id = safe_segment(id).ok_or_else(|| "Invalid FortForge build id.".to_string())?;
    let url = format!("{}/api/v1/builds/{}/all", api_base(), url_encode(&id));
    get_json(&url, Some(&key))
}

/// Fetch partner AES keys (`builds:read:aes`) and normalize them.
pub fn fetch_aes_keys(id: &str) -> Result<(Value, FortForgeAesBundle), String> {
    let key = api_key().ok_or_else(|| {
        format!(
            "{FORTFORGE_API_KEY_ENV} is not set. Add a FortForge partner key to import AES keys."
        )
    })?;
    let id = safe_segment(id).ok_or_else(|| "Invalid FortForge build id.".to_string())?;
    let url = format!("{}/api/v1/builds/{}/aes", api_base(), url_encode(&id));
    let raw = get_json(&url, Some(&key))?;
    let bundle = normalize_aes_keys(&raw);
    Ok((raw, bundle))
}

#[allow(dead_code)] // Kept as a public partner-API helper for future change-feed UI.
pub fn fetch_change_feed() -> Result<Value, String> {
    let key = api_key().ok_or_else(|| {
        format!("{FORTFORGE_API_KEY_ENV} is not set. Add a FortForge partner key to read the change feed.")
    })?;
    let url = format!("{}/api/v1/changes", api_base());
    get_json(&url, Some(&key))
}

#[derive(Debug, Clone, Default)]
pub struct ImportSummary {
    pub version: String,
    pub build_id: String,
    pub engine_version: Option<String>,
    pub changelist: Option<String>,
    pub import_dir: String,
    pub files: Vec<String>,
    pub aes_key_count: usize,
    pub main_key_present: bool,
    pub dynamic_key_count: usize,
    #[allow(dead_code)] // Surfaced in the ImportSummary JSON shape for future UI.
    pub mappings_url: Option<String>,
    pub mappings_downloaded: bool,
    pub version_pack_path: Option<String>,
    pub warnings: Vec<String>,
}

fn string_field(value: &Value, names: &[&str]) -> Option<String> {
    for name in names {
        if let Some(s) = value.get(*name).and_then(|v| v.as_str()) {
            let t = s.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}

fn download_bytes(url: &str) -> Result<Vec<u8>, String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(format!("Not a direct HTTP(S) URL: {url}"));
    }
    let resp = agent()
        .get(url)
        .call()
        .map_err(|e| format!("mappings request failed: {e}"))?;
    let mut bytes = Vec::new();
    resp.into_reader()
        .take(MAX_MAPPINGS_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("mappings read failed: {e}"))?;
    if bytes.is_empty() {
        return Err("mappings download was empty".to_string());
    }
    Ok(bytes)
}

/// Import one FortForge build locally. Requires `FORTFORGE_API_KEY` for the
/// partner rich record and AES keys. Writes:
/// - `aes_keys.json` (mainKey + dynamicKeys, readable by auto-update)
/// - `build.json` (public + rich metadata: changelist, engine version, mappings URL)
/// - `version-pack.json` (synthesized Project R version pack)
/// - `mappings.usmap` when a direct HTTPS mappings URL is present and
///   `download_mappings` is true.
pub fn import_build(
    build: &FortForgeBuild,
    database_dir: &Path,
    download_mappings: bool,
) -> Result<ImportSummary, String> {
    if api_key().is_none() {
        return Err(format!(
            "{FORTFORGE_API_KEY_ENV} is not set. AES keys and rich build data need a FortForge partner key with builds:read:aes and builds:read:all."
        ));
    }
    if safe_segment(&build.id).is_none() {
        return Err("Selected build has no valid FortForge id.".to_string());
    }
    let mut warnings: Vec<String> = Vec::new();
    let public_detail = match fetch_build_detail(&build.id) {
        Ok(v) => v,
        Err(e) => {
            warnings.push(format!("Public detail lookup failed: {e}"));
            Value::Null
        }
    };
    let rich = match fetch_rich_build(&build.id) {
        Ok(v) => Some(v),
        Err(e) => {
            warnings.push(format!("Rich build lookup failed: {e}"));
            None
        }
    };
    let (_, mut aes_bundle) = fetch_aes_keys(&build.id)?;
    if let Some(rich_val) = &rich {
        let rich_bundle = normalize_aes_keys(rich_val);
        if aes_bundle.main_key.is_none() {
            aes_bundle.main_key = rich_bundle.main_key;
        }
        for entry in rich_bundle.dynamic_keys {
            if !aes_bundle.dynamic_keys.iter().any(|k| k.key == entry.key) {
                aes_bundle.dynamic_keys.push(entry);
            }
        }
    }
    if aes_key_count(&aes_bundle) == 0 {
        warnings.push("No AES keys were present in the FortForge partner response.".to_string());
    }

    let version = build.best_version();
    let build_id = build.id.clone();
    let engine_version = rich
        .as_ref()
        .and_then(|v| string_field(v, &["engine_version", "engineVersion"]))
        .or_else(|| string_field(&public_detail, &["engine_version", "engineVersion"]));
    let changelist = rich
        .as_ref()
        .and_then(|v| string_field(v, &["cl_number", "changelist", "clNumber"]))
        .or_else(|| string_field(&public_detail, &["cl_number", "changelist", "clNumber"]));
    let mappings_url = rich
        .as_ref()
        .and_then(|v| string_field(v, &["mappings_file_url", "mappingsFileUrl", "mappings_url"]))
        .or_else(|| {
            string_field(
                &public_detail,
                &["mappings_file_url", "mappingsFileUrl", "mappings_url"],
            )
        });

    let mut dir_name = format!(
        "{}-{}",
        version
            .trim_start_matches('v')
            .replace(['.', '/', '\\'], "_"),
        build_id.chars().take(8).collect::<String>()
    );
    if !dir_name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        dir_name = "build".to_string();
    }
    let import_dir: PathBuf = database_dir.join("fortforge_imports").join(&dir_name);
    fs::create_dir_all(&import_dir)
        .map_err(|e| format!("Failed to create {}: {e}", import_dir.display()))?;
    let mut files: Vec<String> = Vec::new();

    let metadata_path = import_dir.join("build.json");
    let metadata = json!({
        "source": "fortforge",
        "importedAt": chrono::Utc::now().to_rfc3339(),
        "buildId": build_id,
        "version": version,
        "engineVersion": engine_version,
        "changelist": changelist,
        "mappingsUrl": mappings_url,
        "public": build,
        "publicDetail": public_detail,
        "rich": rich,
    });
    fs::write(
        &metadata_path,
        serde_json::to_string_pretty(&metadata).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("Failed to write {}: {e}", metadata_path.display()))?;
    files.push(metadata_path.display().to_string());

    if aes_key_count(&aes_bundle) > 0 {
        let path = import_dir.join("aes_keys.json");
        let doc = aes_keys_document(&build_id, &version, changelist.as_deref(), &aes_bundle);
        fs::write(
            &path,
            serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
        files.push(path.display().to_string());
    }

    let mut version_pack_path: Option<String> = None;
    if let Some(pack) = project_r_shared::version_packs::synth_version_pack(&version) {
        let path = import_dir.join("version-pack.json");
        fs::write(
            &path,
            serde_json::to_string_pretty(&pack).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
        files.push(path.display().to_string());
        version_pack_path = Some(path.display().to_string());
    } else {
        warnings.push(format!(
            "No built-in/synthesized version pack for {version}."
        ));
    }

    let mut mappings_downloaded = false;
    if download_mappings {
        match mappings_url.as_deref() {
            Some(url) => match download_bytes(url) {
                Ok(bytes) => {
                    let path = import_dir.join("mappings.usmap");
                    fs::write(&path, &bytes)
                        .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
                    files.push(path.display().to_string());
                    mappings_downloaded = true;
                }
                Err(e) => warnings.push(format!(
                    "Mappings download skipped ({e}). Private b2:// links must be downloaded from FortForge."
                )),
            },
            None => warnings.push("Build has no mappings_file_url.".to_string()),
        }
    }

    Ok(ImportSummary {
        version,
        build_id,
        engine_version,
        changelist,
        import_dir: import_dir.display().to_string(),
        files,
        aes_key_count: aes_key_count(&aes_bundle),
        main_key_present: aes_bundle.main_key.is_some(),
        dynamic_key_count: aes_bundle.dynamic_keys.len(),
        mappings_url,
        mappings_downloaded,
        version_pack_path,
        warnings,
    })
}

#[allow(dead_code)]
pub fn import_dir_for(database_dir: &Path, version: &str, build_id: &str) -> PathBuf {
    let dir_name = format!(
        "{}-{}",
        version
            .trim_start_matches('v')
            .replace(['.', '/', '\\'], "_"),
        build_id.chars().take(8).collect::<String>()
    );
    database_dir.join("fortforge_imports").join(dir_name)
}
