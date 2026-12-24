//! Read-only FortForge API client and admin-only import.
//!
//! Public endpoints (`https://fortforge.co.uk/api/v1/builds`) need no key.
//! Partner endpoints (`/builds/:id/all`, `/builds/:id/aes`, `/builds/all`,
//! `/changes`, partner download) use `Authorization: Bearer ffk_live_...`
//! from `FORTFORGE_API_KEY` in `.env`. The key is never returned to clients.
//!
//! Imports write AES keys in the format Project R's auto-update scanner reads
//! (`aes_keys.json` with `mainKey` + `dynamicKeys`), the rich build record, a
//! synthesized version pack, and (when a direct HTTPS `.usmap` URL is present)
//! the mappings file.

use crate::{api_error, AppState};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const DEFAULT_BASE: &str = "https://fortforge.co.uk";
const MAX_MAPPINGS_BYTES: u64 = 128 * 1024 * 1024;

fn api_base() -> String {
    std::env::var("FORTFORGE_API_BASE")
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE.to_string())
}

fn api_key() -> Option<String> {
    std::env::var("FORTFORGE_API_KEY")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn safe_path_segment(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 96 {
        return None;
    }
    if trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        Some(trimmed.to_string())
    } else {
        None
    }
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

fn ff_get(url: &str, key: Option<&str>) -> Result<(u16, String), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(25))
        .user_agent("ProjectR-Backend/1.0 (+https://github.com/sssssssfhhtgrfeg/Project-RV1)")
        .build();
    let mut req = agent.get(url).set("Accept", "application/json");
    if let Some(k) = key {
        req = req.set("Authorization", &format!("Bearer {k}"));
    }
    match req.call() {
        Ok(resp) => {
            let status = resp.status();
            let body = resp.into_string().map_err(|e| e.to_string())?;
            Ok((status, body))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Ok((code, body))
        }
        Err(e) => Err(e.to_string()),
    }
}

async fn ff_get_async(url: String, key: Option<String>) -> Result<(u16, String), String> {
    tokio::task::spawn_blocking(move || ff_get(&url, key.as_deref()))
        .await
        .map_err(|e| format!("FortForge request task failed: {e}"))?
}

fn parse_json_body(body: &str) -> Value {
    serde_json::from_str::<Value>(body).unwrap_or(Value::Null)
}

fn strip_private_key_fields(value: &mut Value) {
    match value {
        Value::Object(map) => {
            let sensitive: Vec<String> = map
                .keys()
                .filter(|k| {
                    let lower = k.to_ascii_lowercase();
                    (lower.contains("aes") && lower != "has_aes" && lower != "has_aes_keys")
                        || lower.contains("main_key")
                        || lower.contains("mainkey")
                        || lower.contains("dynamic_key")
                        || lower.contains("dynamic_keys")
                })
                .cloned()
                .collect();
            for key in sensitive {
                map.remove(&key);
            }
            for child in map.values_mut() {
                strip_private_key_fields(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_private_key_fields(item);
            }
        }
        _ => {}
    }
}

/// `GET /api/projectr/fortforge/meta` — public API capabilities.
pub async fn meta(State(_state): State<Arc<AppState>>) -> impl IntoResponse {
    let url = format!("{}/api/v1/meta", api_base());
    match ff_get_async(url, None).await {
        Ok((status, body)) if (200..300).contains(&status) => {
            (StatusCode::OK, Json(parse_json_body(&body))).into_response()
        }
        Ok((status, body)) => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
            Json(json!({ "error": "FortForge meta request failed.", "upstream": parse_json_body(&body) })),
        )
            .into_response(),
        Err(e) => api_error(StatusCode::BAD_GATEWAY, format!("FortForge is unreachable: {e}")).into_response(),
    }
}

/// `GET /api/projectr/fortforge/builds` — public catalog proxy.
/// Supports FortForge filters: `platform`, `search`, `type`, `page`,
/// `per_page`, `sort`, `chapter`, `season`, `has_aes`, `has_mappings`.
pub async fn list_builds(
    State(_state): State<Arc<AppState>>,
    Query(query): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let mut params: Vec<String> = Vec::new();
    for key in [
        "platform",
        "search",
        "type",
        "page",
        "per_page",
        "cursor",
        "sort",
        "chapter",
        "season",
        "has_aes",
        "has_mappings",
        "has_uefn",
        "release_from",
        "release_to",
        "updated_since",
        "platforms",
        "requireAnyTags",
        "requireAllTags",
    ] {
        if let Some(value) = query.get(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() && trimmed.len() <= 160 {
                params.push(format!("{key}={}", url_encode(trimmed)));
            }
        }
    }
    let mut url = format!("{}/api/v1/builds", api_base());
    if !params.is_empty() {
        url.push('?');
        url.push_str(&params.join("&"));
    }
    match ff_get_async(url, None).await {
        Ok((status, body)) if (200..300).contains(&status) => {
            let mut parsed = parse_json_body(&body);
            if let Some(obj) = parsed.as_object_mut() {
                obj.insert("source".to_string(), json!("fortforge"));
            }
            (StatusCode::OK, Json(parsed)).into_response()
        }
        Ok((status, body)) => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
            Json(json!({ "error": "FortForge builds request failed.", "upstream": parse_json_body(&body) })),
        )
            .into_response(),
        Err(e) => api_error(StatusCode::BAD_GATEWAY, format!("FortForge is unreachable: {e}")).into_response(),
    }
}

fn public_build_url(id: &str) -> Option<String> {
    safe_path_segment(id).map(|id| format!("{}/api/v1/builds/{}", api_base(), url_encode(&id)))
}

/// `GET /api/projectr/fortforge/builds/:id` — public build details with no
/// partner-only fields (AES keys are always stripped).
pub async fn get_build(
    Path(id): Path<String>,
    State(_state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let Some(url) = public_build_url(&id) else {
        return api_error(StatusCode::BAD_REQUEST, "Invalid FortForge build id.").into_response();
    };
    match ff_get_async(url, None).await {
        Ok((status, body)) if (200..300).contains(&status) => {
            let mut parsed = parse_json_body(&body);
            strip_private_key_fields(&mut parsed);
            if let Some(obj) = parsed.as_object_mut() {
                obj.insert("source".to_string(), json!("fortforge"));
                obj.insert("partnerDataAvailable".to_string(), json!(api_key().is_some()));
            }
            (StatusCode::OK, Json(parsed)).into_response()
        }
        Ok((404, _body)) => api_error(StatusCode::NOT_FOUND, "FortForge build not found.").into_response(),
        Ok((status, body)) => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
            Json(json!({ "error": "FortForge build request failed.", "upstream": parse_json_body(&body) })),
        )
            .into_response(),
        Err(e) => api_error(StatusCode::BAD_GATEWAY, format!("FortForge is unreachable: {e}")).into_response(),
    }
}

/// `GET /api/projectr/fortforge/builds/:id/download` — public controlled
/// download resolver (`{ url, expires_at, file_size_bytes }`).
pub async fn get_download(
    Path(id): Path<String>,
    State(_state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let Some(safe) = safe_path_segment(&id) else {
        return api_error(StatusCode::BAD_REQUEST, "Invalid FortForge build id.").into_response();
    };
    let url = format!(
        "{}/api/v1/builds/{}/download",
        api_base(),
        url_encode(&safe)
    );
    match ff_get_async(url, None).await {
        Ok((status, body)) if (200..300).contains(&status) => {
            (StatusCode::OK, Json(parse_json_body(&body))).into_response()
        }
        Ok((status, body)) => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
            Json(json!({ "error": "FortForge download lookup failed.", "upstream": parse_json_body(&body) })),
        )
            .into_response(),
        Err(e) => api_error(StatusCode::BAD_GATEWAY, format!("FortForge is unreachable: {e}")).into_response(),
    }
}

fn is_hex_64(raw: &str) -> bool {
    let s = raw.trim().trim_start_matches("0x").trim_start_matches("0X");
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn normalize_hex_key(raw: &str) -> String {
    let s = raw.trim().trim_start_matches("0x").trim_start_matches("0X");
    format!("0x{}", s.to_ascii_lowercase())
}

/// Normalize the many possible FortForge AES response shapes into a stable
/// `mainKey` + `dynamicKeys` structure. Also tolerates raw key lists.
pub fn normalize_aes_keys(value: &Value) -> (Option<String>, Vec<Value>) {
    let mut main_key: Option<String> = None;
    let mut dynamic: Vec<Value> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    let mut push_dynamic = |key: &str, pakchunk: Option<&str>| {
        if !is_hex_64(key) {
            return;
        }
        let normalized = normalize_hex_key(key);
        if seen.iter().any(|k| k == &normalized) {
            return;
        }
        seen.push(normalized.clone());
        let mut entry = Map::new();
        entry.insert("key".to_string(), json!(normalized));
        if let Some(chunk) = pakchunk.map(str::trim).filter(|s| !s.is_empty()) {
            entry.insert("pakchunk".to_string(), json!(chunk));
        }
        dynamic.push(Value::Object(entry));
    };

    fn visit(
        value: &Value,
        main_key: &mut Option<String>,
        push_dynamic: &mut impl FnMut(&str, Option<&str>),
    ) {
        match value {
            Value::Object(map) => {
                for key_name in ["aes_key_main", "main_key", "mainKey", "aesKeyMain", "main"] {
                    if let Some(raw) = map.get(key_name).and_then(|v| v.as_str()) {
                        if is_hex_64(raw) && main_key.is_none() {
                            *main_key = Some(normalize_hex_key(raw));
                        }
                    }
                }
                for list_name in [
                    "aes_keys_dynamic",
                    "dynamic_keys",
                    "dynamicKeys",
                    "aesKeyDynamic",
                    "dynamic",
                    "keys",
                    "data",
                    "results",
                ] {
                    if let Some(list) = map.get(list_name).and_then(|v| v.as_array()) {
                        for item in list {
                            match item {
                                Value::String(s) => push_dynamic(s, None),
                                Value::Object(obj) => {
                                    let key = ["key", "aes_key", "aesKey", "value", "hex"]
                                        .iter()
                                        .find_map(|k| obj.get(*k).and_then(|v| v.as_str()));
                                    let pak = ["pakchunk", "pak_chunk", "chunk", "file", "name"]
                                        .iter()
                                        .find_map(|k| obj.get(*k).and_then(|v| v.as_str()));
                                    if let Some(key) = key {
                                        push_dynamic(key, pak);
                                    } else {
                                        // Map style: { "pakchunk1009.utoc": "0x..." }
                                        for (k, v) in obj {
                                            if let Some(s) = v.as_str() {
                                                push_dynamic(s, Some(k));
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    } else if list_name != "data" && list_name != "results" {
                        if let Some(obj) = map.get(list_name).and_then(|v| v.as_object()) {
                            for (chunk, v) in obj {
                                if let Some(s) = v.as_str() {
                                    push_dynamic(s, Some(chunk));
                                } else if let Some(s) = v.get("key").and_then(|v| v.as_str()) {
                                    push_dynamic(
                                        s,
                                        v.get("pakchunk").and_then(|v| v.as_str()).or(Some(chunk)),
                                    );
                                }
                            }
                        }
                    }
                }
                if let Some(raw) = map.get("key").and_then(|v| v.as_str()) {
                    if is_hex_64(raw) {
                        let pak = ["pakchunk", "pak_chunk", "file", "name"]
                            .iter()
                            .find_map(|k| map.get(*k).and_then(|v| v.as_str()));
                        push_dynamic(raw, pak);
                    }
                }
                for child in map.values() {
                    if matches!(child, Value::Object(_) | Value::Array(_)) {
                        visit(child, main_key, push_dynamic);
                    }
                }
            }
            Value::Array(items) => {
                for item in items {
                    visit(item, main_key, push_dynamic);
                }
            }
            Value::String(s) if is_hex_64(s) => push_dynamic(s, None),
            _ => {}
        }
    }

    visit(value, &mut main_key, &mut push_dynamic);
    if main_key.is_none() && !dynamic.is_empty() {
        if let Some(first) = dynamic.first_mut() {
            if let Some(key) = first.get("key").and_then(|v| v.as_str()) {
                main_key = Some(key.to_string());
            }
        }
    }
    (main_key, dynamic)
}

fn write_import_files(
    state: &AppState,
    public_build: &Value,
    rich_build: Option<&Value>,
    aes_value: Option<&Value>,
    download_mappings: bool,
    write_version_pack: bool,
) -> Result<Value, String> {
    let version = public_build
        .get("version")
        .and_then(|v| v.as_str())
        .or_else(|| {
            rich_build
                .and_then(|r| r.get("build_version"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("unknown")
        .to_string();
    let build_id = public_build
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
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
    let import_dir = PathBuf::from(&state.config.storage.database_dir)
        .join("fortforge_imports")
        .join(&dir_name);
    fs::create_dir_all(&import_dir)
        .map_err(|e| format!("Failed to create {}: {e}", import_dir.display()))?;

    let mut files: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    // Combined metadata document.
    let metadata_path = import_dir.join("build.json");
    let metadata = json!({
        "source": "fortforge",
        "importedAt": Utc::now().to_rfc3339(),
        "buildId": build_id,
        "version": version,
        "public": public_build,
        "rich": rich_build,
        "aesResponse": aes_value,
    });
    fs::write(
        &metadata_path,
        serde_json::to_string_pretty(&metadata).unwrap_or_default(),
    )
    .map_err(|e| format!("Failed to write {}: {e}", metadata_path.display()))?;
    files.push(metadata_path.display().to_string());

    // AES keys for .pak / .utoc / .ucas decryption by auto_update.
    let (main_key, mut dynamic) = normalize_aes_keys(aes_value.unwrap_or(&Value::Null));
    let (rich_main, mut rich_dynamic) = normalize_aes_keys(rich_build.unwrap_or(&Value::Null));
    let main_key = main_key.or(rich_main);
    for entry in rich_dynamic.drain(..) {
        let key = entry.get("key").and_then(|v| v.as_str()).unwrap_or("");
        if is_hex_64(key)
            && !dynamic
                .iter()
                .any(|d| d.get("key").and_then(|v| v.as_str()) == Some(key))
        {
            dynamic.push(entry);
        }
    }
    let key_count = dynamic.len() + usize::from(main_key.is_some());
    let aes_path = import_dir.join("aes_keys.json");
    if key_count > 0 {
        let aes_doc = json!({
            "source": "fortforge",
            "buildId": build_id,
            "version": version,
            "cl": rich_build.and_then(|r| r.get("cl_number").or_else(|| r.get("changelist"))).cloned().unwrap_or(Value::Null),
            "importedAt": Utc::now().to_rfc3339(),
            "mainKey": main_key,
            "dynamicKeys": dynamic,
        });
        fs::write(
            &aes_path,
            serde_json::to_string_pretty(&aes_doc).unwrap_or_default(),
        )
        .map_err(|e| format!("Failed to write {}: {e}", aes_path.display()))?;
        files.push(aes_path.display().to_string());
    } else {
        warnings.push("No AES keys were present in the FortForge partner response.".to_string());
    }

    // Version pack (synthesized locally from the imported build version).
    let mut version_pack_path: Option<String> = None;
    if write_version_pack {
        if let Some(pack) = project_r_shared::version_packs::synth_version_pack(&version) {
            let pack_path = import_dir.join("version-pack.json");
            fs::write(
                &pack_path,
                serde_json::to_string_pretty(&pack).unwrap_or_default(),
            )
            .map_err(|e| format!("Failed to write {}: {e}", pack_path.display()))?;
            files.push(pack_path.display().to_string());
            version_pack_path = Some(pack_path.display().to_string());
        } else {
            warnings.push(format!(
                "Could not synthesize a version pack for {version}."
            ));
        }
    }

    // Direct HTTPS mappings download (B2 private links stay as metadata only).
    let mappings_url = rich_build
        .and_then(|r| r.get("mappings_file_url").or_else(|| r.get("mappings_url")))
        .and_then(|v| v.as_str())
        .or_else(|| {
            public_build
                .get("mappings_file_url")
                .and_then(|v| v.as_str())
        })
        .map(str::to_string);
    let mut mappings_path: Option<String> = None;
    let mut mappings_downloaded = false;
    if download_mappings {
        match mappings_url.as_deref() {
            Some(url) if url.starts_with("https://") || url.starts_with("http://") => {
                match download_bytes(url) {
                    Ok(bytes) => {
                        let path = import_dir.join("mappings.usmap");
                        fs::write(&path, &bytes)
                            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
                        files.push(path.display().to_string());
                        mappings_path = Some(path.display().to_string());
                        mappings_downloaded = true;
                    }
                    Err(e) => warnings.push(format!("Mappings download failed: {e}")),
                }
            }
            Some(url) => warnings.push(format!(
                "Mappings URL is not directly downloadable ({url}); pass your FortForge launcher URL or download it from FortForge."
            )),
            None => warnings.push("Build has no mappings_file_url.".to_string()),
        }
    }

    Ok(json!({
        "ok": true,
        "buildId": build_id,
        "version": version,
        "changelist": rich_build.and_then(|r| r.get("cl_number").or_else(|| r.get("changelist"))).cloned().unwrap_or(Value::Null),
        "engineVersion": rich_build.and_then(|r| r.get("engine_version").or_else(|| r.get("engineVersion"))).cloned().unwrap_or(Value::Null),
        "importDir": import_dir.display().to_string(),
        "files": files,
        "aesKeyCount": key_count,
        "mainKeyPresent": main_key.is_some(),
        "dynamicKeyCount": dynamic.len(),
        "aesFilePath": (key_count > 0).then(|| aes_path.display().to_string()),
        "mappingsUrl": mappings_url,
        "mappingsFilePath": mappings_path,
        "mappingsDownloaded": mappings_downloaded,
        "versionPackPath": version_pack_path,
        "warnings": warnings,
    }))
}

fn download_bytes(url: &str) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .user_agent("ProjectR-Backend/1.0")
        .build();
    let resp = agent
        .get(url)
        .call()
        .map_err(|e| format!("HTTP request failed: {e}"))?;
    if resp.status() >= 400 {
        return Err(format!("HTTP {}", resp.status()));
    }
    let mut bytes = Vec::new();
    resp.into_reader()
        .take(MAX_MAPPINGS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("read failed: {e}"))?;
    if bytes.len() as u64 > MAX_MAPPINGS_BYTES {
        return Err(format!(
            "mappings file exceeds the {} byte limit",
            MAX_MAPPINGS_BYTES
        ));
    }
    if bytes.is_empty() {
        return Err("downloaded file is empty".to_string());
    }
    Ok(bytes)
}

async fn fetch_partner_bundle(
    id: &str,
) -> Result<(Value, Value, Option<Value>, Value), (StatusCode, String)> {
    let Some(key) = api_key() else {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "FORTFORGE_API_KEY is not configured. Add a partner key (ffk_live_...) to .env to read AES keys and rich build data.".to_string(),
        ));
    };
    let Some(public_url) = public_build_url(id) else {
        return Err((
            StatusCode::BAD_REQUEST,
            "Invalid FortForge build id.".to_string(),
        ));
    };
    let (status, body) = ff_get_async(public_url, None).await.map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            format!("FortForge is unreachable: {e}"),
        )
    })?;
    if !(200..300).contains(&status) {
        return Err((
            StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
            format!("FortForge public build lookup failed (HTTP {status})."),
        ));
    }
    let public_build = parse_json_body(&body);
    let safe = safe_path_segment(id).unwrap_or_else(|| id.to_string());
    let base = api_base();
    let (all_res, aes_res) = tokio::join!(
        ff_get_async(
            format!("{base}/api/v1/builds/{}/all", url_encode(&safe)),
            Some(key.clone()),
        ),
        ff_get_async(
            format!("{base}/api/v1/builds/{}/aes", url_encode(&safe)),
            Some(key),
        )
    );
    let rich = match all_res {
        Ok((s, b)) if (200..300).contains(&s) => Some(parse_json_body(&b)),
        _ => None,
    };
    let aes_val = match aes_res {
        Ok((s, b)) if (200..300).contains(&s) => Some(parse_json_body(&b)),
        Ok((s, _)) if s == 401 || s == 403 => {
            return Err((
                StatusCode::FORBIDDEN,
                "FortForge rejected FORTFORGE_API_KEY (missing builds:read:aes scope or invalid key).".to_string(),
            ));
        }
        _ => None,
    };
    Ok((
        public_build,
        rich.clone().unwrap_or(Value::Null),
        aes_val,
        json!({ "rich": rich.is_some() }),
    ))
}

/// `GET /api/admin/fortforge/builds/:id` — admin protected. Returns the public
/// build plus partner rich data and AES keys when `FORTFORGE_API_KEY` is set.
pub async fn admin_get_build(
    Path(id): Path<String>,
    State(_state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if safe_path_segment(&id).is_none() {
        return api_error(StatusCode::BAD_REQUEST, "Invalid FortForge build id.").into_response();
    }
    if api_key().is_none() {
        let Some(url) = public_build_url(&id) else {
            return api_error(StatusCode::BAD_REQUEST, "Invalid FortForge build id.")
                .into_response();
        };
        return match ff_get_async(url, None).await {
            Ok((status, body)) if (200..300).contains(&status) => {
                let mut parsed = parse_json_body(&body);
                strip_private_key_fields(&mut parsed);
                (
                    StatusCode::OK,
                    Json(json!({
                        "public": parsed,
                        "rich": Value::Null,
                        "aes": Value::Null,
                        "normalizedAes": { "mainKey": null, "dynamicKeys": [] },
                        "partnerAvailable": false,
                        "warning": "FORTFORGE_API_KEY is not configured; only public build data is available.",
                    })),
                )
                    .into_response()
            }
            Ok((status, _)) => api_error(
                StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
                format!("FortForge lookup failed (HTTP {status})."),
            )
            .into_response(),
            Err(e) => api_error(StatusCode::BAD_GATEWAY, e).into_response(),
        };
    }
    match fetch_partner_bundle(&id).await {
        Ok((public_build, rich, aes_val, _)) => {
            let (main_key, mut dynamic_keys) =
                normalize_aes_keys(aes_val.as_ref().unwrap_or(&Value::Null));
            let (rich_main, mut rich_dyn) = normalize_aes_keys(&rich);
            let main_key = main_key.or(rich_main);
            for entry in rich_dyn.drain(..) {
                let key = entry.get("key").and_then(|v| v.as_str()).unwrap_or("");
                if is_hex_64(key)
                    && !dynamic_keys
                        .iter()
                        .any(|d| d.get("key").and_then(|v| v.as_str()) == Some(key))
                {
                    dynamic_keys.push(entry);
                }
            }
            (
                StatusCode::OK,
                Json(json!({
                    "public": public_build,
                    "rich": rich,
                    "aes": aes_val,
                    "normalizedAes": { "mainKey": main_key, "dynamicKeys": dynamic_keys },
                    "partnerAvailable": true,
                })),
            )
                .into_response()
        }
        Err((status, message)) => api_error(status, message).into_response(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    #[serde(default, alias = "build_id", alias = "id")]
    pub build_id: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default, alias = "download_mappings")]
    pub download_mappings: Option<bool>,
    #[serde(default, alias = "write_version_pack")]
    pub write_version_pack: Option<bool>,
}

async fn resolve_build_id(req: &ImportRequest) -> Result<String, (StatusCode, String)> {
    if let Some(id) = req
        .build_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return safe_path_segment(id)
            .ok_or((StatusCode::BAD_REQUEST, "Invalid buildId.".to_string()));
    }
    let Some(version) = req
        .version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err((
            StatusCode::BAD_REQUEST,
            "Provide buildId or version.".to_string(),
        ));
    };
    let url = format!(
        "{}/api/v1/builds?search={}&per_page=100",
        api_base(),
        url_encode(version)
    );
    let (status, body) = ff_get_async(url, None).await.map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            format!("FortForge is unreachable: {e}"),
        )
    })?;
    if !(200..300).contains(&status) {
        return Err((
            StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY),
            format!("FortForge search failed (HTTP {status})."),
        ));
    }
    let parsed = parse_json_body(&body);
    let wanted = version
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_ascii_lowercase();
    let rows = parsed
        .get("data")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut pick: Option<serde_json::Value> = None;
    for row in rows {
        let row_ver = row
            .get("version")
            .and_then(|v| v.as_str())
            .or_else(|| row.get("title").and_then(|v| v.as_str()))
            .unwrap_or("")
            .trim_start_matches('v')
            .trim_start_matches('V')
            .to_ascii_lowercase();
        if row_ver == wanted {
            if row.get("platform").and_then(|v| v.as_str()) == Some("pc") {
                pick = Some(row);
                break;
            }
            if pick.is_none() {
                pick = Some(row);
            }
        }
    }
    let Some(row) = pick else {
        return Err((
            StatusCode::NOT_FOUND,
            format!("No FortForge build matched version {version}."),
        ));
    };
    row.get("id")
        .and_then(|v| v.as_str())
        .and_then(safe_path_segment)
        .ok_or((
            StatusCode::NOT_FOUND,
            "Matched build has no usable id.".to_string(),
        ))
}

/// `POST /api/admin/fortforge/import` — admin protected. Imports one build's
/// AES keys, rich metadata (changelist, engine version, mappings URL) and an
/// optional synthesized version pack into `<database_dir>/fortforge_imports/`.
pub async fn import_build(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ImportRequest>,
) -> impl IntoResponse {
    let build_id = match resolve_build_id(&req).await {
        Ok(id) => id,
        Err((status, message)) => return api_error(status, message).into_response(),
    };
    let (public_build, rich, aes_val, _) = match fetch_partner_bundle(&build_id).await {
        Ok(bundle) => bundle,
        Err((status, message)) => return api_error(status, message).into_response(),
    };
    let state_for_job = state.clone();
    let result = tokio::task::spawn_blocking(move || {
        write_import_files(
            &state_for_job,
            &public_build,
            if rich.is_null() { None } else { Some(&rich) },
            aes_val.as_ref(),
            req.download_mappings.unwrap_or(false),
            req.write_version_pack.unwrap_or(true),
        )
    })
    .await;
    match result {
        Ok(Ok(summary)) => (StatusCode::OK, Json(summary)).into_response(),
        Ok(Err(e)) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
        Err(e) => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Import task failed: {e}"),
        )
        .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_common_aes_shapes() {
        let main = "0x".to_string() + &"ab".repeat(32);
        let dyn1 = "0x".to_string() + &"cd".repeat(32);
        let doc = json!({
            "data": {
                "aes_key_main": main,
                "aes_keys_dynamic": [
                    { "key": dyn1, "pakchunk": "pakchunk1009-WindowsClient.utoc" }
                ]
            }
        });
        let (m, d) = normalize_aes_keys(&doc);
        assert_eq!(m.as_deref(), Some(main.as_str()));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0]["pakchunk"], "pakchunk1009-WindowsClient.utoc");
    }

    #[test]
    fn strip_private_fields_keeps_availability() {
        let mut v = json!({
            "id": "x",
            "aes_key_main": "0xdeadbeef",
            "availability": { "has_aes": true }
        });
        strip_private_key_fields(&mut v);
        assert!(v.get("aes_key_main").is_none());
        assert_eq!(v["availability"]["has_aes"], true);
    }

    #[test]
    fn rejects_path_traversal_ids() {
        assert!(safe_path_segment("../etc/passwd").is_none());
        assert!(safe_path_segment("d3e3bb55-51ad-499b-8a4e-d151141bf6f4").is_some());
        assert!(safe_path_segment("44.10").is_some());
    }
}
