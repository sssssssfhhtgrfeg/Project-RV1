//! Admin authentication and request-signing primitives.
//!
//! Admin access accepts either:
//! - an admin API key from `.env` (`PROJECTR_ADMIN_API_KEY`) or the local
//!   first-start/`PROJECTR_ADMIN_TOKEN` secret, sent as `Authorization: Bearer`,
//!   `x-admin-api-key` or `x-admin-token`; or
//! - a short-lived HS256 admin JWT issued by `POST /api/admin/session`.
//!
//! Online match rewards must carry an HMAC-SHA256 signature over the raw JSON
//! body (`x-projectr-signature: <hex>` or `sha256=<hex>`), keyed by
//! `PROJECTR_REWARD_HMAC_SECRET` (falls back to the per-install admin secret).

use crate::shield::ShieldRuntime;
use crate::AppState;
use axum::extract::State;
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use chrono::Utc;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::json;
use sha2::Sha256;
use std::sync::Arc;

type HmacSha256 = Hmac<Sha256>;

const ADMIN_JWT_TTL_SECONDS: i64 = 8 * 60 * 60;

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Admin API keys configured in `.env` / the environment. Comma-separated
/// values allow key rotation without downtime.
pub fn admin_api_keys_from_env() -> Vec<String> {
    let mut keys = Vec::new();
    for name in ["PROJECTR_ADMIN_API_KEY", "PROJECTR_ADMIN_API_KEYS"] {
        if let Some(raw) = env_non_empty(name) {
            for part in raw.split(',') {
                let key = part.trim();
                if !key.is_empty() && !keys.iter().any(|k| k == key) {
                    keys.push(key.to_string());
                }
            }
        }
    }
    keys
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn hmac_sha256(secret: &[u8], data: &[u8]) -> [u8; 32] {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(data);
    let bytes = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    out
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn base64_url_encode(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn base64_url_decode(raw: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(raw)
        .ok()
}

fn session_secret_from(admin_token: &str) -> Vec<u8> {
    env_non_empty("PROJECTR_ADMIN_SESSION_SECRET")
        .or_else(|| env_non_empty("PROJECTR_ADMIN_API_KEY"))
        .unwrap_or_else(|| admin_token.to_string())
        .into_bytes()
}

pub fn session_secret(state: &AppState) -> Vec<u8> {
    session_secret_from(&state.shield.admin_token)
}

/// Raw admin API key/token check (does not validate JWTs).
pub fn is_raw_admin_secret(admin_token: &str, candidate: &str) -> bool {
    if candidate.is_empty() {
        return false;
    }
    if constant_time_eq(candidate.as_bytes(), admin_token.as_bytes()) {
        return true;
    }
    admin_api_keys_from_env()
        .iter()
        .any(|key| constant_time_eq(candidate.as_bytes(), key.as_bytes()))
}

/// Issue an HS256 JWT for an authenticated admin. Standard three-segment JWT
/// with `sub`, `scope`, `iat` and `exp` claims.
pub fn issue_admin_jwt_with_secret(
    secret: &[u8],
    subject: &str,
    ttl_seconds: i64,
) -> Result<(String, i64), String> {
    if subject.trim().is_empty() {
        return Err("JWT subject is empty".to_string());
    }
    let now = Utc::now().timestamp();
    let exp = now + ttl_seconds.max(60);
    let header = base64_url_encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let payload_json = json!({
        "sub": subject,
        "scope": "admin",
        "iss": "project-r-backend",
        "iat": now,
        "exp": exp,
    });
    let payload = base64_url_encode(payload_json.to_string().as_bytes());
    let signing_input = format!("{header}.{payload}");
    let sig = hmac_sha256(secret, signing_input.as_bytes());
    Ok((format!("{signing_input}.{}", base64_url_encode(&sig)), exp))
}

pub fn issue_admin_jwt(state: &AppState, subject: &str) -> Result<(String, i64), String> {
    issue_admin_jwt_with_secret(&session_secret(state), subject, ADMIN_JWT_TTL_SECONDS)
}

pub fn verify_admin_jwt_with_secret(token: &str, secret: &[u8]) -> bool {
    let parts: Vec<&str> = token.trim().split('.').collect();
    if parts.len() != 3 {
        return false;
    }
    let Some(header_raw) = base64_url_decode(parts[0]) else {
        return false;
    };
    let Some(payload_raw) = base64_url_decode(parts[1]) else {
        return false;
    };
    let Some(sig) = base64_url_decode(parts[2]) else {
        return false;
    };
    let Ok(header_json) = serde_json::from_slice::<serde_json::Value>(&header_raw) else {
        return false;
    };
    if header_json.get("alg").and_then(|v| v.as_str()) != Some("HS256") {
        return false;
    }
    let Ok(payload) = serde_json::from_slice::<serde_json::Value>(&payload_raw) else {
        return false;
    };
    let now = Utc::now().timestamp();
    let exp_ok = payload.get("exp").and_then(|v| v.as_i64()).map(|e| e > now).unwrap_or(false);
    let sub_ok = payload
        .get("sub")
        .and_then(|v| v.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let scope_ok = payload
        .get("scope")
        .and_then(|v| v.as_str())
        .map(|s| s.split_whitespace().any(|p| p == "admin"))
        .unwrap_or(false);
    if !exp_ok || !sub_ok || !scope_ok {
        return false;
    }
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    let expected = hmac_sha256(secret, signing_input.as_bytes());
    constant_time_eq(&sig, &expected)
}

pub fn verify_admin_jwt(state: &AppState, token: &str) -> bool {
    verify_admin_jwt_with_secret(token, &session_secret(state))
}

/// True when `token` is a raw admin API key/token or a valid admin JWT.
pub fn is_admin_credential(state: &AppState, token: &str) -> bool {
    let token = token.trim();
    if token.is_empty() {
        return false;
    }
    is_raw_admin_secret(&state.shield.admin_token, token) || verify_admin_jwt(state, token)
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, token) = raw.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        let token = token.trim();
        (!token.is_empty()).then_some(token)
    } else {
        None
    }
}

/// Check admin credentials on a request. Used by the middleware and by
/// `ShieldRuntime::is_admin` so handlers and route layers agree.
pub fn is_admin_for_runtime(
    runtime: &ShieldRuntime,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> bool {
    let secret = session_secret_from(&runtime.admin_token);
    let mut candidates: Vec<&str> = Vec::new();
    if let Some(t) = query_token {
        candidates.push(t);
    }
    if let Some(t) = bearer_token(headers) {
        candidates.push(t);
    }
    if let Some(t) = headers.get("x-admin-api-key").and_then(|v| v.to_str().ok()) {
        candidates.push(t.trim());
    }
    if let Some(t) = headers.get("x-admin-token").and_then(|v| v.to_str().ok()) {
        candidates.push(t.trim());
    }
    candidates.into_iter().any(|token| {
        !token.is_empty()
            && (is_raw_admin_secret(&runtime.admin_token, token)
                || verify_admin_jwt_with_secret(token, &secret))
    })
}

/// Route middleware for admin, diagnostics and telemetry endpoints.
pub async fn require_admin_middleware(
    State(state): State<Arc<AppState>>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    if is_admin_for_runtime(&state.shield, request.headers(), None) {
        next.run(request).await
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "error": "Admin authentication required. Send Authorization: Bearer <admin API key or admin JWT>.",
                "wwwAuthenticate": "Bearer realm=\"ProjectR Admin\"",
            })),
        )
            .into_response()
    }
}

#[derive(Debug, Deserialize)]
pub struct AdminSessionRequest {
    #[serde(default, alias = "apiKey", alias = "token")]
    pub api_key: Option<String>,
}

/// `POST /api/admin/session` (also `/api/projectr/admin/session`): exchange an
/// admin API key from `.env` for a short-lived HS256 admin JWT.
pub async fn admin_session_login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AdminSessionRequest>,
) -> impl IntoResponse {
    let supplied = req.api_key.unwrap_or_default();
    let supplied = supplied.trim();
    if !is_raw_admin_secret(&state.shield.admin_token, supplied) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Invalid admin API key." })),
        )
            .into_response();
    }
    match issue_admin_jwt(&state, "admin") {
        Ok((token, exp)) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "token": token,
                "tokenType": "Bearer",
                "expiresAt": exp,
                "expiresIn": ADMIN_JWT_TTL_SECONDS,
                "scope": "admin",
            })),
        )
            .into_response(),
        Err(err) => crate::api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

/// Secret used to verify HMAC-signed online match reward commits.
pub fn reward_hmac_secret(state: &AppState) -> Vec<u8> {
    env_non_empty("PROJECTR_REWARD_HMAC_SECRET")
        .unwrap_or_else(|| state.shield.admin_token.clone())
        .into_bytes()
}

pub fn sign_reward_body(secret: &[u8], body: &[u8]) -> String {
    hex_encode(&hmac_sha256(secret, body))
}

/// Verify `x-projectr-signature` / `x-signature` over the raw request body.
pub fn verify_reward_signature(
    state: &AppState,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(), String> {
    let header_value = headers
        .get("x-projectr-signature")
        .or_else(|| headers.get("x-signature"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| "Missing reward signature. Send x-projectr-signature: <hex HMAC-SHA256>.".to_string())?;
    let candidate = header_value
        .strip_prefix("sha256=")
        .or_else(|| header_value.strip_prefix("hmac-sha256="))
        .unwrap_or(header_value)
        .trim();
    let expected = sign_reward_body(&reward_hmac_secret(state), body);
    if !constant_time_eq(candidate.to_ascii_lowercase().as_bytes(), expected.as_bytes()) {
        return Err("Invalid reward signature.".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jwt_round_trip_and_tamper_rejection() {
        let secret = b"unit-test-secret";
        let (token, exp) = issue_admin_jwt_with_secret(secret, "admin", 600).unwrap();
        assert!(exp > Utc::now().timestamp());
        assert!(verify_admin_jwt_with_secret(&token, secret));
        assert!(!verify_admin_jwt_with_secret(&token, b"wrong-secret"));
        let mut tampered = token.clone();
        tampered.push('x');
        assert!(!verify_admin_jwt_with_secret(&tampered, secret));
        assert!(!verify_admin_jwt_with_secret("garbage", secret));
    }

    #[test]
    fn reward_hmac_is_deterministic_and_case_insensitive_hex() {
        let secret = b"reward-secret";
        let body = br#"{"account_id":"a","xp_earned":10}"#;
        let sig = sign_reward_body(secret, body);
        assert_eq!(sig.len(), 64);
        assert!(constant_time_eq(sig.as_bytes(), sig.to_ascii_lowercase().as_bytes()));
        assert_ne!(sig, sign_reward_body(secret, b"{}"));
    }
}
