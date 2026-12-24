//! Admin authentication and request-signing primitives.
//!
//! Admin access accepts either:
//! - an admin API key from `.env` (`PROJECTR_ADMIN_API_KEY`) or the local
//!   first-start/`PROJECTR_ADMIN_TOKEN` secret, sent as `Authorization: Bearer`,
//!   `x-admin-api-key` or `x-admin-token`; or
//! - a short-lived HS256 admin JWT issued by `POST /api/admin/session`.
//!
//! Online match rewards must carry an HMAC-SHA256 signature over
//! `<nonce>.<raw JSON body>` (`x-projectr-signature: <hex>` or `sha256=<hex>`)
//! plus the matching `x-projectr-nonce` header, keyed by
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
use serde::{Deserialize, Serialize};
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
    if let Some(secret) = env_non_empty("PROJECTR_ADMIN_SESSION_SECRET") {
        return secret.into_bytes();
    }
    let material = if !admin_token.trim().is_empty() {
        admin_token.trim()
    } else if let Some(api_key) = env_non_empty("PROJECTR_ADMIN_API_KEY") {
        return hmac_sha256(b"project-r-admin-session-secret-v1", api_key.as_bytes()).to_vec();
    } else {
        return Vec::new();
    };
    hmac_sha256(b"project-r-admin-session-secret-v1", material.as_bytes()).to_vec()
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
    if secret.is_empty() {
        return Err("Session signing secret is not configured".to_string());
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
    if secret.is_empty() {
        return false;
    }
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
    let exp_ok = payload
        .get("exp")
        .and_then(|v| v.as_i64())
        .map(|e| e > now)
        .unwrap_or(false);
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

#[allow(dead_code)]
pub fn verify_admin_jwt(state: &AppState, token: &str) -> bool {
    verify_admin_jwt_with_secret(token, &session_secret(state))
}

/// Claims carried by a per-player Discord/bot session JWT issued with the
/// backend session secret.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionClaims {
    pub sub: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub is_bot_owner: bool,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub scope: String,
    pub iat: i64,
    pub exp: i64,
}

/// Issue a signed HS256 session JWT for a Discord-linked player. Owners/devs
/// get `role = "dev"`, `is_bot_owner = true` and the `admin` scope so the
/// same token works in-game and for admin APIs.
pub fn issue_player_jwt_with_secret(
    secret: &[u8],
    subject: &str,
    role: &str,
    is_bot_owner: bool,
    display_name: &str,
    ttl_seconds: i64,
) -> Result<(String, i64), String> {
    if subject.trim().is_empty() {
        return Err("Session subject is empty".to_string());
    }
    if secret.is_empty() {
        return Err("Session signing secret is not configured".to_string());
    }
    let now = Utc::now().timestamp();
    let exp = now + ttl_seconds.max(60);
    let privileged = is_bot_owner || matches!(role, "dev" | "admin");
    let scope = if privileged { "player admin" } else { "player" };
    let header = base64_url_encode(br#"{"alg":"HS256","typ":"JWT"}"#);
    let payload_json = json!({
        "sub": subject,
        "role": if privileged { "dev" } else { "player" },
        "is_bot_owner": is_bot_owner,
        "display_name": display_name,
        "scope": scope,
        "iss": "project-r-backend",
        "iat": now,
        "exp": exp,
    });
    let payload = base64_url_encode(payload_json.to_string().as_bytes());
    let signing_input = format!("{header}.{payload}");
    let sig = hmac_sha256(secret, signing_input.as_bytes());
    Ok((format!("{signing_input}.{}", base64_url_encode(&sig)), exp))
}

pub fn issue_player_jwt(
    state: &AppState,
    subject: &str,
    role: &str,
    is_bot_owner: bool,
    display_name: &str,
) -> Result<(String, i64), String> {
    issue_player_jwt_with_secret(
        &session_secret(state),
        subject,
        role,
        is_bot_owner,
        display_name,
        ADMIN_JWT_TTL_SECONDS,
    )
}

/// Verify a session JWT signature, expiry and subject. Returns `None` for any
/// malformed, expired, tampered or wrongly-signed token.
pub fn verify_session_jwt_with_secret(token: &str, secret: &[u8]) -> Option<SessionClaims> {
    if secret.is_empty() {
        return None;
    }
    let parts: Vec<&str> = token.trim().split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let header_raw = base64_url_decode(parts[0])?;
    let payload_raw = base64_url_decode(parts[1])?;
    let sig = base64_url_decode(parts[2])?;
    let header_json: serde_json::Value = serde_json::from_slice(&header_raw).ok()?;
    if header_json.get("alg").and_then(|v| v.as_str()) != Some("HS256") {
        return None;
    }
    let signing_input = format!("{}.{}", parts[0], parts[1]);
    let expected = hmac_sha256(secret, signing_input.as_bytes());
    if !constant_time_eq(&sig, &expected) {
        return None;
    }
    let claims: SessionClaims = serde_json::from_slice(&payload_raw).ok()?;
    let now = Utc::now().timestamp();
    if claims.exp <= now || claims.sub.trim().is_empty() || claims.iat > now + 60 {
        return None;
    }
    Some(claims)
}

pub fn verify_session_jwt(state: &AppState, token: &str) -> Option<SessionClaims> {
    verify_session_jwt_with_secret(token, &session_secret(state))
}

/// True when a token is a raw admin API key/token or a valid admin JWT.
#[allow(dead_code)]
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

fn collect_credential_candidates<'a>(
    headers: &'a HeaderMap,
    query_token: Option<&'a str>,
) -> Vec<&'a str> {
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
    candidates
}

/// Evaluate admin access: `Ok(())` for admin keys/JWTs or dev/admin player
/// sessions, `Err(401)` when unauthenticated, `Err(403)` when a valid player
/// token lacks admin privileges.
pub fn admin_access_from_candidates(
    admin_token: &str,
    secret: &[u8],
    candidates: &[&str],
) -> Result<(), StatusCode> {
    let mut authenticated_non_admin = false;
    for token in candidates {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        if is_raw_admin_secret(admin_token, token) || verify_admin_jwt_with_secret(token, secret) {
            return Ok(());
        }
        if let Some(claims) = verify_session_jwt_with_secret(token, secret) {
            if claims.is_bot_owner
                || matches!(claims.role.as_str(), "dev" | "admin")
                || claims.scope.split_whitespace().any(|s| s == "admin")
            {
                return Ok(());
            }
            authenticated_non_admin = true;
        }
    }
    if authenticated_non_admin {
        Err(StatusCode::FORBIDDEN)
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

pub fn admin_access_for_runtime(
    runtime: &ShieldRuntime,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> Result<(), StatusCode> {
    let secret = session_secret_from(&runtime.admin_token);
    let candidates = collect_credential_candidates(headers, query_token);
    admin_access_from_candidates(&runtime.admin_token, &secret, &candidates)
}

/// Check admin credentials on a request. Used by `ShieldRuntime::is_admin` so
/// handlers and route layers agree.
pub fn is_admin_for_runtime(
    runtime: &ShieldRuntime,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> bool {
    admin_access_for_runtime(runtime, headers, query_token).is_ok()
}

/// Route middleware for admin, diagnostics and telemetry endpoints.
pub async fn require_admin_middleware(
    State(state): State<Arc<AppState>>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    match admin_access_for_runtime(&state.shield, request.headers(), None) {
        Ok(()) => next.run(request).await,
        Err(StatusCode::FORBIDDEN) => (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Forbidden: admin or dev role required." })),
        )
            .into_response(),
        Err(_) => (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "error": "Admin authentication required. Send Authorization: Bearer <admin API key, admin JWT, or dev Discord session token>.",
                "wwwAuthenticate": "Bearer realm=\"ProjectR Admin\"",
            })),
        )
            .into_response(),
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

/// Sign a reward request. The replay nonce is part of the signed input so a
/// captured request cannot be replayed with a fresh nonce header.
pub fn sign_reward_request(secret: &[u8], nonce: &str, body: &[u8]) -> String {
    let mut data = Vec::with_capacity(nonce.len() + 1 + body.len());
    data.extend_from_slice(nonce.as_bytes());
    data.push(b'.');
    data.extend_from_slice(body);
    hex_encode(&hmac_sha256(secret, &data))
}

/// Verify `x-projectr-signature` / `x-signature` over `<nonce>.<raw body>`.
pub fn verify_reward_signature(
    state: &AppState,
    headers: &HeaderMap,
    nonce: &str,
    body: &[u8],
) -> Result<(), String> {
    let header_value = headers
        .get("x-projectr-signature")
        .or_else(|| headers.get("x-signature"))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            "Missing reward signature. Send x-projectr-signature: <hex HMAC-SHA256>.".to_string()
        })?;
    let candidate = header_value
        .strip_prefix("sha256=")
        .or_else(|| header_value.strip_prefix("hmac-sha256="))
        .unwrap_or(header_value)
        .trim();
    let expected = sign_reward_request(&reward_hmac_secret(state), nonce, body);
    if !constant_time_eq(
        candidate.to_ascii_lowercase().as_bytes(),
        expected.as_bytes(),
    ) {
        return Err("Invalid reward signature.".to_string());
    }
    Ok(())
}

/// Validate replay nonce syntax: 8-128 ASCII letters, digits, `-`, `_`, `.`
/// or `:`.
pub fn validate_reward_nonce(nonce: &str) -> Result<(), (StatusCode, String)> {
    if nonce.len() < 8
        || nonce.len() > 128
        || !nonce
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "Malformed replay nonce: use 8-128 ASCII letters, digits, '-', '_', '.' or ':'."
                .to_string(),
        ));
    }
    Ok(())
}

/// Verify the reward HMAC and consume the required `x-projectr-nonce` header.
/// Returns `401` for bad/missing signatures, `400` for a malformed nonce and
/// `409` for a replayed nonce.
pub fn verify_reward_request(
    state: &AppState,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(), (StatusCode, String)> {
    let nonce = headers
        .get("x-projectr-nonce")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                "Missing replay nonce. Send x-projectr-nonce: <unique id>.".to_string(),
            )
        })?;
    validate_reward_nonce(nonce)?;
    verify_reward_signature(state, headers, nonce, body)
        .map_err(|err| (StatusCode::UNAUTHORIZED, err))?;
    let fresh = state
        .store
        .consume_nonce(nonce, 24 * 60 * 60)
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err))?;
    if !fresh {
        return Err((
            StatusCode::CONFLICT,
            "Replay detected: nonce was already used.".to_string(),
        ));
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
    fn rbac_player_tokens_are_forbidden_and_dev_tokens_allowed() {
        let secret = b"rbac-test-secret";
        let admin_token = "rbac-admin-token";
        let (player, _) =
            issue_player_jwt_with_secret(secret, "discord_100", "player", false, "Player", 600)
                .unwrap();
        let (dev, _) = issue_player_jwt_with_secret(
            secret,
            "discord_200",
            "dev",
            true,
            "[EPIC] carmiela",
            600,
        )
        .unwrap();
        let (admin_jwt, _) = issue_admin_jwt_with_secret(secret, "admin", 600).unwrap();
        assert!(verify_session_jwt_with_secret(&player, secret).is_some());
        let claims = verify_session_jwt_with_secret(&dev, secret).unwrap();
        assert_eq!(claims.role, "dev");
        assert!(claims.is_bot_owner);
        assert_eq!(claims.display_name, "[EPIC] carmiela");

        // /api/admin/packs and /api/admin/packs/grant reject players (403).
        assert_eq!(
            admin_access_from_candidates(admin_token, secret, &[&player]),
            Err(StatusCode::FORBIDDEN)
        );
        // Unauthenticated calls get 401.
        assert_eq!(
            admin_access_from_candidates(admin_token, secret, &[]),
            Err(StatusCode::UNAUTHORIZED)
        );
        assert_eq!(
            admin_access_from_candidates(admin_token, secret, &["not-a-jwt"]),
            Err(StatusCode::UNAUTHORIZED)
        );
        // Dev bot-owner sessions, admin JWTs and raw API keys succeed.
        assert_eq!(
            admin_access_from_candidates(admin_token, secret, &[&dev]),
            Ok(())
        );
        assert_eq!(
            admin_access_from_candidates(admin_token, secret, &[&admin_jwt]),
            Ok(())
        );
        assert_eq!(
            admin_access_from_candidates(admin_token, secret, &[admin_token]),
            Ok(())
        );
        // Tampered role claim in a player token must never elevate.
        let mut parts: Vec<String> = player.split('.').map(ToString::to_string).collect();
        let mut payload: serde_json::Value =
            serde_json::from_slice(&base64_url_decode(&parts[1]).unwrap()).unwrap();
        payload["role"] = json!("dev");
        payload["is_bot_owner"] = json!(true);
        parts[1] = base64_url_encode(payload.to_string().as_bytes());
        let tampered = parts.join(".");
        assert_eq!(
            admin_access_from_candidates(admin_token, secret, &[&tampered]),
            Err(StatusCode::UNAUTHORIZED)
        );
    }

    #[test]
    fn reward_nonce_format_rejects_malformed_input() {
        assert!(validate_reward_nonce("nonce-abc12345").is_ok());
        assert!(validate_reward_nonce("uuid:1234_5678.90").is_ok());
        assert_eq!(
            validate_reward_nonce("short").unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            validate_reward_nonce("bad nonce with spaces")
                .unwrap_err()
                .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            validate_reward_nonce("../../etc/passwd").unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
        let long = "a".repeat(129);
        assert_eq!(
            validate_reward_nonce(&long).unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
    }

    #[test]
    fn reward_hmac_binds_nonce_and_body() {
        let secret = b"reward-secret";
        let body = br#"{"account_id":"a","xp_earned":10}"#;
        let sig = sign_reward_request(secret, "nonce-abc12345", body);
        assert_eq!(sig.len(), 64);
        assert!(constant_time_eq(
            sig.as_bytes(),
            sig.to_ascii_lowercase().as_bytes()
        ));
        // A replay with a new nonce header produces a different signature.
        assert_ne!(sig, sign_reward_request(secret, "nonce-abc12346", body));
        assert_ne!(sig, sign_reward_request(secret, "nonce-abc12345", b"{}"));
    }

    #[test]
    fn empty_session_secret_refuses_issue_and_verify() {
        assert!(issue_admin_jwt_with_secret(b"", "admin", 600).is_err());
        assert!(issue_player_jwt_with_secret(b"", "discord_1", "player", false, "P", 600).is_err());
        assert!(!verify_admin_jwt_with_secret("a.b.c", b""));
        assert!(verify_session_jwt_with_secret("a.b.c", b"").is_none());
    }

    #[test]
    fn dev_non_owner_does_not_get_bot_owner_claim() {
        let secret = b"claim-test-secret";
        let (dev, _) =
            issue_player_jwt_with_secret(secret, "discord_300", "dev", false, "DevUser", 600)
                .unwrap();
        let claims = verify_session_jwt_with_secret(&dev, secret).unwrap();
        assert_eq!(claims.role, "dev");
        assert!(!claims.is_bot_owner);
    }
}
