//! Live chapter/build gate bridge for the injected hook.
//!
//! Polls the backend's authoritative `/api/projectr/status` endpoint so the
//! client only joins the single active chapter finale build, and forwards
//! verified MCP/backport loadout slots to `ProjectR_GS.dll` through
//! `McpLoadoutApplier` exports when the game server module is loaded.

use serde_json::Value;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

static LIVE_STATUS: OnceLock<Mutex<Option<Value>>> = OnceLock::new();

fn status_cell() -> &'static Mutex<Option<Value>> {
    LIVE_STATUS.get_or_init(|| Mutex::new(None))
}

/// Parse an HTTP response body (or raw JSON) into the live chapter status.
pub fn parse_status_body(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    let body = if let Some((_, rest)) = trimmed.split_once("\r\n\r\n") {
        rest.trim()
    } else {
        trimmed
    };
    if body.is_empty() {
        return None;
    }
    let value: Value = serde_json::from_str(body).ok()?;
    if value.get("ok").and_then(Value::as_bool) == Some(true) {
        Some(value)
    } else {
        None
    }
}

fn fetch_status_raw() -> Option<String> {
    let port = crate::hooks_network::backend_http_port();
    let addr = format!("127.0.0.1:{port}");
    let sock_addr: SocketAddr = addr.parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&sock_addr, Duration::from_millis(500)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(900)));
    let request = format!(
        "GET /api/projectr/status HTTP/1.1\r\nHost: {addr}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut response = String::new();
    stream.read_to_string(&mut response).ok()?;
    let (head, body) = response.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return None;
    }
    // Decode a simple single/multi chunked body when present.
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        let mut decoded = String::new();
        let mut rest = body;
        while let Some((size_line, after)) = rest.split_once("\r\n") {
            let size = usize::from_str_radix(size_line.trim().split(';').next().unwrap_or(""), 16)
                .unwrap_or(0);
            if size == 0 {
                break;
            }
            let bytes = after.as_bytes();
            if bytes.len() < size {
                break;
            }
            decoded.push_str(&String::from_utf8_lossy(&bytes[..size]));
            rest = after.get(size + 2..).unwrap_or("");
        }
        return Some(decoded);
    }
    Some(body.to_string())
}

/// Fetch the current live chapter status from the backend and cache it.
pub fn refresh() -> Option<Value> {
    let raw = fetch_status_raw()?;
    let value = parse_status_body(&raw)?;
    cache_status(value.clone());
    Some(value)
}

fn cache_status(value: Value) {
    if let Ok(mut guard) = status_cell().lock() {
        *guard = Some(value);
    }
}

fn cached_status() -> Option<Value> {
    status_cell().lock().ok().and_then(|guard| guard.clone())
}

/// Returns the freshest status available, falling back to the last cached one.
pub fn status() -> Option<Value> {
    refresh().or_else(cached_status)
}

pub fn status_json() -> String {
    match status() {
        Some(value) => serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string()),
        None => "{\"ok\":false,\"error\":\"Live chapter status unavailable\"}".to_string(),
    }
}

/// True when `build` is accepted by the active chapter's live build gate.
/// When the backend is unreachable, returns true so offline play is not blocked.
pub fn build_allowed_by_status(build: &str, status: &Value) -> bool {
    let raw = build.trim();
    if raw.is_empty() {
        return true;
    }
    let normalized = raw
        .trim_start_matches(['v', 'V'])
        .trim()
        .to_ascii_lowercase();
    let live = status["liveBuildVersion"]
        .as_str()
        .or_else(|| status["activeBuildVersion"].as_str())
        .unwrap_or("")
        .trim_start_matches(['v', 'V'])
        .to_ascii_lowercase();
    if let Some(allowed) = status["allowedBuilds"].as_array() {
        for entry in allowed {
            let candidate = entry
                .as_str()
                .unwrap_or("")
                .trim_start_matches(['v', 'V'])
                .to_ascii_lowercase();
            if candidate.is_empty() {
                continue;
            }
            if normalized == candidate
                || raw.to_ascii_lowercase().contains(&candidate)
                || candidate.split('+').next() == Some(normalized.as_str())
            {
                return true;
            }
        }
    }
    if !live.is_empty() && (normalized == live || raw.to_ascii_lowercase().contains(&live)) {
        return true;
    }
    // Open-ended CH7+ accepts future builds (v44.10+ / v45.00+).
    if status["openEnded"].as_bool() == Some(true) {
        let major = normalized
            .split('.')
            .next()
            .and_then(|part| part.parse::<u32>().ok())
            .or_else(|| {
                raw.split("Release-")
                    .nth(1)
                    .and_then(|rest| rest.split('.').next())
                    .and_then(|part| part.parse::<u32>().ok())
            });
        if major.map(|m| m >= 43).unwrap_or(false) {
            return true;
        }
    }
    false
}

/// Check a client build against the live chapter. Offline -> allow.
pub fn is_build_allowed_for_live_chapter(build: &str) -> bool {
    match status() {
        Some(value) => build_allowed_by_status(build, &value),
        None => true,
    }
}

/// Forward one verified loadout slot to `ProjectR_GS.dll`'s
/// `ProjectR_GS_ApplyMcpLoadoutSlot` export (McpLoadoutApplier). Returns false
/// on non-Windows or when the game server export is not loaded; legacy builds
/// never crash because the C++ applier skips unverified backport templates.
#[cfg(windows)]
pub fn apply_mcp_loadout_slot(account_id: &str, slot: &str, template_id: &str) -> bool {
    use std::ffi::CString;
    use windows::core::s;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    type ApplyFn = unsafe extern "C" fn(
        *const std::ffi::c_char,
        *const std::ffi::c_char,
        *const std::ffi::c_char,
    ) -> bool;
    unsafe {
        let Ok(module) = GetModuleHandleA(s!("ProjectR_GS.dll")) else {
            return false;
        };
        let Ok(addr) = GetProcAddress(module, s!("ProjectR_GS_ApplyMcpLoadoutSlot")) else {
            return false;
        };
        let apply: ApplyFn = std::mem::transmute(addr);
        let account = CString::new(account_id).unwrap_or_default();
        let slot = CString::new(slot).unwrap_or_default();
        let template = CString::new(template_id).unwrap_or_default();
        apply(account.as_ptr(), slot.as_ptr(), template.as_ptr())
    }
}

#[cfg(not(windows))]
pub fn apply_mcp_loadout_slot(_account_id: &str, _slot: &str, _template_id: &str) -> bool {
    false
}

/// Register a backport template as verified for a build in the loaded game
/// server's `McpLoadoutApplier`.
#[cfg(windows)]
pub fn register_verified_backport(build_version: &str, template_id: &str) -> bool {
    use std::ffi::CString;
    use windows::core::s;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    type RegisterFn =
        unsafe extern "C" fn(*const std::ffi::c_char, *const std::ffi::c_char) -> bool;
    unsafe {
        let Ok(module) = GetModuleHandleA(s!("ProjectR_GS.dll")) else {
            return false;
        };
        let Ok(addr) = GetProcAddress(module, s!("ProjectR_GS_RegisterVerifiedBackport")) else {
            return false;
        };
        let register: RegisterFn = std::mem::transmute(addr);
        let build = CString::new(build_version).unwrap_or_default();
        let template = CString::new(template_id).unwrap_or_default();
        register(build.as_ptr(), template.as_ptr())
    }
}

#[cfg(not(windows))]
pub fn register_verified_backport(_build_version: &str, _template_id: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_status() -> Value {
        json!({
            "ok": true,
            "activeChapterCode": "CH4",
            "liveBuildVersion": "26.30",
            "gameserverDll": "ProjectR_GS_v26_30.dll",
            "allowedBuilds": ["26.30"],
            "openEnded": false
        })
    }

    #[test]
    fn parses_status_body_with_http_headers() {
        let raw = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"ok\":true,\"liveBuildVersion\":\"26.30\"}";
        let parsed = parse_status_body(raw).expect("status");
        assert_eq!(parsed["liveBuildVersion"], "26.30");
    }

    #[test]
    fn build_gate_matches_live_build_and_blocks_other_chapters() {
        let status = sample_status();
        assert!(build_allowed_by_status("26.30", &status));
        assert!(build_allowed_by_status(
            "++Fortnite+Release-26.30-CL-123",
            &status
        ));
        assert!(!build_allowed_by_status("44.10", &status));
        assert!(!build_allowed_by_status("10.40", &status));
    }

    #[test]
    fn open_ended_ch7_accepts_future_builds() {
        let status = json!({
            "ok": true,
            "activeChapterCode": "CH7+",
            "liveBuildVersion": "43.11",
            "allowedBuilds": ["43.11", "44.10", "45.00"],
            "openEnded": true
        });
        assert!(build_allowed_by_status("43.11", &status));
        assert!(build_allowed_by_status("44.10", &status));
        assert!(build_allowed_by_status("46.20", &status));
    }
}
