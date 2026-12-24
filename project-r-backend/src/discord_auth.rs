//! Discord OAuth2 account linking, bot-owner/dev identity and display-name
//! validation. Accounts and links live in the same SQLite WAL `VaultStore` as
//! game profiles, so the launcher, browser portal and Discord bot all see the
//! same identity.

use crate::db::{DiscordLinkRecord, VaultStore};
use crate::security;
use crate::{api_error, AppState};
use axum::extract::{Query, State};
use axum::http::header::LOCATION;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

pub const BOT_OWNER_DEFAULT_DISPLAY_NAME: &str = "carmiela";
const OAUTH_STATE_TTL_SECS: i64 = 600;

/// Public origins of the private admin site that may receive the Discord OAuth
/// redirect. Override with a comma-separated `PROJECTR_ADMIN_SITE_URL` when the
/// admin site moves.
pub const ADMIN_SITE_DEFAULT_ORIGINS: [&str; 2] = [
    "https://project-r-admin-ker4ud.freebuff.site",
    "https://project-r-admin-ker4ud-preview.freebuff.site",
];

#[derive(Debug, Clone)]
struct DiscordOAuthConfig {
    client_id: String,
    client_secret: String,
    redirect_uri: String,
    bot_token: Option<String>,
    dev_discord_ids: Vec<String>,
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn oauth_config(
    fallback_client_id: &str,
    default_http_port: u16,
) -> Result<DiscordOAuthConfig, String> {
    let client_id = env_non_empty("DISCORD_CLIENT_ID")
        .or_else(|| {
            let fallback = fallback_client_id.trim();
            (!fallback.is_empty()).then(|| fallback.to_string())
        })
        .ok_or_else(|| "DISCORD_CLIENT_ID is not configured.".to_string())?;
    let client_secret = env_non_empty("DISCORD_CLIENT_SECRET")
        .ok_or_else(|| "DISCORD_CLIENT_SECRET is not configured.".to_string())?;
    let redirect_uri = env_non_empty("DISCORD_REDIRECT_URI").unwrap_or_else(|| {
        format!("http://127.0.0.1:{default_http_port}/api/auth/discord/callback")
    });
    let dev_discord_ids = env_non_empty("DEV_DISCORD_IDS")
        .map(|raw| {
            raw.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(DiscordOAuthConfig {
        client_id,
        client_secret,
        redirect_uri,
        bot_token: env_non_empty("DISCORD_BOT_TOKEN"),
        dev_discord_ids,
    })
}

pub fn parse_dev_ids(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
        .map(ToString::to_string)
        .collect()
}

fn host_is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("127.0.0.1") || host.eq_ignore_ascii_case("localhost")
}

/// Normalize and validate a `returnTo` origin for the Discord OAuth callback.
/// Only loopback HTTP origins (local admin-site development) and the configured
/// admin-site origin are accepted, with no path, query, or credentials.
pub fn allowed_admin_return_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return None;
    }
    let uri = Uri::from_str(trimmed).ok()?;
    let scheme = uri.scheme_str()?;
    let authority = uri.authority()?;
    if authority.as_str().contains('@') {
        return None;
    }
    let path = uri.path();
    if !path.is_empty() && path != "/" {
        return None;
    }
    if uri.query().is_some() {
        return None;
    }
    let host = authority.host();
    let origin = match authority.port_u16() {
        Some(port) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://{host}"),
    };
    if host_is_loopback(host) && scheme.eq_ignore_ascii_case("http") {
        return Some(origin);
    }
    let configured = env_non_empty("PROJECTR_ADMIN_SITE_URL");
    let allowed = match configured.as_deref() {
        Some(csv) => csv
            .split(',')
            .map(|item| item.trim().trim_end_matches('/'))
            .any(|item| !item.is_empty() && origin.eq_ignore_ascii_case(item)),
        None => ADMIN_SITE_DEFAULT_ORIGINS
            .iter()
            .any(|item| origin.eq_ignore_ascii_case(item)),
    };
    allowed.then_some(origin)
}

/// Pure owner/dev role decision. Bot owner (`user.id == app.owner.id`) or an
/// explicit `DEV_DISCORD_IDS` entry becomes `dev`; everyone else is `player`.
pub fn resolve_discord_role(
    user_id: &str,
    bot_owner_id: Option<&str>,
    dev_ids_csv: &str,
) -> (&'static str, bool) {
    let user_id = user_id.trim();
    if user_id.is_empty() || !user_id.chars().all(|c| c.is_ascii_digit()) {
        return ("player", false);
    }
    if bot_owner_id.map(|o| o.trim() == user_id).unwrap_or(false) {
        return ("dev", true);
    }
    if parse_dev_ids(dev_ids_csv).iter().any(|id| id == user_id) {
        return ("dev", true);
    }
    ("player", false)
}

/// Remove bracketed tags such as `[EPIC]` from a name. Legacy names and
/// Discord names use this so tags never reach clients, XMPP, or rosters.
pub fn strip_bracket_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for c in raw.chars() {
        match c {
            '[' => in_tag = true,
            ']' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn clean_name_chars(raw: &str) -> String {
    let untagged = strip_bracket_tags(raw);
    let cleaned: String = untagged
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '<' | '>' | '&' | '"' | '\'' | '`' | '\u{7f}')
                && (c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.'))
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Clean a stored, legacy, or imported display name without failing. Bracketed
/// tags are removed, unsafe characters are dropped, and the result is bounded
/// to 32 characters. Falls back to `fallback` when cleaning leaves no valid name.
pub fn sanitize_display_name(raw: &str, fallback: &str) -> String {
    let cleaned = clean_name_chars(raw);
    let bounded: String = cleaned.chars().take(32).collect();
    if (3..=32).contains(&bounded.chars().count()) {
        return bounded;
    }
    let fallback_clean: String = clean_name_chars(fallback).chars().take(32).collect();
    if (3..=32).contains(&fallback_clean.chars().count()) {
        return fallback_clean;
    }
    "Player".to_string()
}

/// Validate and normalize a display name.
///
/// Rules: 3..=32 characters after stripping control/HTML characters; spaces,
/// letters, digits, `_`, `-`, `.` are allowed. Brackets and `[EPIC]` tags are
/// rejected for every account, including dev and bot-owner accounts.
pub fn validate_display_name(raw: &str, _privileged: bool) -> Result<String, String> {
    let stripped: String = raw
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '&' | '"' | '\'' | '`' | '\u{7f}'))
        .collect();
    let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = collapsed.trim();
    if name.contains('[') || name.contains(']') {
        return Err(
            "Display names cannot contain brackets or [EPIC] tags. Choose a custom name without brackets."
                .to_string(),
        );
    }
    let len = name.chars().count();
    if !(3..=32).contains(&len) {
        return Err("Display name must be 3 to 32 characters after cleaning.".to_string());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.'))
    {
        return Err(
            "Display name may only contain ASCII letters, digits, spaces, '_', '-', and '.'."
                .to_string(),
        );
    }
    Ok(name.to_string())
}

pub fn sanitize_discord_display_name(username: &str, global_name: Option<&str>) -> String {
    let candidate = global_name
        .filter(|g| !g.trim().is_empty())
        .unwrap_or(username);
    let untagged = strip_bracket_tags(candidate);
    let cleaned: String = untagged
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if (3..=32).contains(&cleaned.chars().count()) {
        cleaned
    } else {
        let fallback: String = untagged
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
            .take(24)
            .collect();
        if fallback.len() >= 3 {
            fallback
        } else {
            "DiscordPlayer".to_string()
        }
    }
}

pub fn discord_account_id(discord_id: &str) -> Result<String, String> {
    let id = discord_id.trim();
    if id.len() < 5 || id.len() > 32 || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err("discordId must be a numeric Discord snowflake.".to_string());
    }
    Ok(format!("discord_{id}"))
}

// ---------- Discord HTTP calls (blocking ureq; run in spawn_blocking) ----------

#[derive(Debug, Deserialize)]
struct DiscordUser {
    id: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    global_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DiscordApplication {
    #[serde(default)]
    owner: Option<DiscordOwner>,
}

#[derive(Debug, Deserialize)]
struct DiscordOwner {
    id: String,
}

#[derive(Debug, Deserialize)]
struct DiscordTokenResponse {
    access_token: String,
}

fn discord_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
}

fn exchange_code_for_token(cfg: &DiscordOAuthConfig, code: &str) -> Result<String, String> {
    let agent = discord_agent();
    let response = agent
        .post("https://discord.com/api/oauth2/token")
        .set("Content-Type", "application/x-www-form-urlencoded")
        .send_string(&format!(
            "client_id={}&client_secret={}&grant_type=authorization_code&code={}&redirect_uri={}",
            urlencode(&cfg.client_id),
            urlencode(&cfg.client_secret),
            urlencode(code),
            urlencode(&cfg.redirect_uri)
        ))
        .map_err(|e| format!("Discord token exchange failed: {e}"))?;
    let body = response
        .into_string()
        .map_err(|e| format!("Discord token response was unreadable: {e}"))?;
    let parsed: DiscordTokenResponse = serde_json::from_str(&body)
        .map_err(|e| format!("Discord token response was invalid: {e}"))?;
    if parsed.access_token.trim().is_empty() {
        return Err("Discord returned an empty access token.".to_string());
    }
    Ok(parsed.access_token)
}

fn fetch_discord_user(access_token: &str) -> Result<DiscordUser, String> {
    let agent = discord_agent();
    let response = agent
        .get("https://discord.com/api/users/@me")
        .set("Authorization", &format!("Bearer {access_token}"))
        .call()
        .map_err(|e| format!("Discord user lookup failed: {e}"))?;
    let body = response
        .into_string()
        .map_err(|e| format!("Discord user response was unreadable: {e}"))?;
    serde_json::from_str::<DiscordUser>(&body)
        .map_err(|e| format!("Discord user response was invalid: {e}"))
}

fn fetch_bot_owner_id(bot_token: &str) -> Option<String> {
    let agent = discord_agent();
    let response = agent
        .get("https://discord.com/api/applications/@me")
        .set("Authorization", &format!("Bot {bot_token}"))
        .call()
        .ok()?;
    let body = response.into_string().ok()?;
    let app: DiscordApplication = serde_json::from_str(&body).ok()?;
    app.owner.map(|o| o.id).filter(|id| !id.is_empty())
}

fn urlencode(raw: &str) -> String {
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

/// Validate and consume a one-time OAuth state nonce from backend state.
/// The nonce is deleted on first use whether it is valid, expired or unknown,
/// so a failed callback cannot be replayed. Returns `(status, message)` on error.
fn consume_oauth_state(
    store: &VaultStore,
    nonce: &str,
    now: i64,
) -> Result<Value, (StatusCode, String)> {
    if nonce.is_empty()
        || nonce.len() > 128
        || !nonce
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "Malformed OAuth state nonce.".to_string(),
        ));
    }
    let state_key = format!("discord_oauth_state:{nonce}");
    // Atomic take-and-delete: two concurrent callbacks cannot both consume
    // the same nonce, and a failed delete cannot leave it replayable.
    let saved = store
        .state_take(&state_key)
        .map_err(|err| (StatusCode::INTERNAL_SERVER_ERROR, err))?;
    let Some(saved) = saved else {
        return Err((
            StatusCode::BAD_REQUEST,
            "Unknown or expired OAuth state nonce.".to_string(),
        ));
    };
    let issued = saved.get("issuedAt").and_then(Value::as_i64).unwrap_or(0);
    if !(0..=OAUTH_STATE_TTL_SECS).contains(&(now - issued)) {
        return Err((
            StatusCode::BAD_REQUEST,
            "OAuth state nonce has expired.".to_string(),
        ));
    }
    Ok(saved)
}

fn oauth_error_response(status: StatusCode, message: String, return_to: Option<&str>) -> Response {
    if let Some(origin) = return_to {
        let location = format!("{origin}#discord_error={}", urlencode(&message));
        return (StatusCode::FOUND, [(LOCATION, location)]).into_response();
    }
    api_error(status, message).into_response()
}

// ---------- Shared identity helpers ----------

fn upsert_identity(
    store: &VaultStore,
    cfg: &DiscordOAuthConfig,
    discord_user: &DiscordUser,
    bot_owner_id: Option<&str>,
) -> Result<DiscordLinkRecord, String> {
    let discord_id = discord_user.id.trim();
    if discord_id.is_empty() || !discord_id.chars().all(|c| c.is_ascii_digit()) {
        return Err("Discord user id was invalid.".to_string());
    }
    let existing = store.discord_get_by_discord_id(discord_id)?;
    let had_existing = existing.is_some();
    let (role, is_bot_owner) =
        resolve_discord_role(discord_id, bot_owner_id, &cfg.dev_discord_ids.join(","));
    let discord_name =
        sanitize_discord_display_name(&discord_user.username, discord_user.global_name.as_deref());
    let default_name = if is_bot_owner && discord_name == "DiscordPlayer" {
        BOT_OWNER_DEFAULT_DISPLAY_NAME.to_string()
    } else {
        discord_name
    };
    let now = Utc::now().timestamp();
    let (account_id, linked_at, display_name) = match existing {
        Some(link) => {
            let existing_vault = store.get_account(&link.account_id)?;
            let stored_name = existing_vault
                .as_ref()
                .map(|v| v.display_name.clone())
                .filter(|n| !n.trim().is_empty())
                .unwrap_or(link.display_name.clone());
            let display = sanitize_display_name(&stored_name, &default_name);
            (link.account_id, link.linked_at, display)
        }
        None => (discord_account_id(discord_id)?, now, default_name.clone()),
    };
    let vault = store.get_or_create_account(&account_id, &display_name)?;
    if vault.display_name != display_name {
        store.update_account_display_name(&account_id, &display_name)?;
    }
    let _ = had_existing;
    let record = DiscordLinkRecord {
        discord_id: discord_id.to_string(),
        account_id,
        username: discord_user.username.clone(),
        global_name: discord_user.global_name.clone(),
        role: role.to_string(),
        is_bot_owner,
        display_name,
        linked_at,
        updated_at: now,
    };
    store.discord_upsert(&record)?;
    Ok(record)
}

fn register_session_token(
    state: &AppState,
    link: &DiscordLinkRecord,
) -> Result<(String, i64), String> {
    let (token, exp) = security::issue_player_jwt(
        state,
        &link.account_id,
        &link.role,
        link.is_bot_owner,
        &link.display_name,
    )?;
    if let Ok(mut owners) = state.token_owners.write() {
        owners.insert(token.clone(), link.account_id.clone());
    }
    Ok((token, exp))
}

fn session_from_headers(state: &AppState, headers: &HeaderMap) -> Option<security::SessionClaims> {
    let token = crate::bearer_token(headers)?;
    security::verify_session_jwt(state, token)
}

// ---------- OAuth endpoints ----------

/// `GET /api/auth/discord/login` — returns the Discord authorize URL and a
/// one-time state nonce. The state expires after 10 minutes. When `returnTo`
/// names the admin site origin, the callback redirects back there with the
/// session token in the URL fragment.
#[derive(Debug, Deserialize)]
pub struct DiscordLoginQuery {
    #[serde(default, alias = "returnTo", alias = "return_to", alias = "origin")]
    pub return_to: Option<String>,
}

pub async fn discord_login(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DiscordLoginQuery>,
) -> impl IntoResponse {
    let return_to = match query
        .return_to
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(raw) => match allowed_admin_return_origin(raw) {
            Some(origin) => Some(origin),
            None => {
                return api_error(
                    StatusCode::BAD_REQUEST,
                    "returnTo must be the admin site origin or a localhost/127.0.0.1 origin.",
                )
                .into_response()
            }
        },
        None => None,
    };
    let cfg = match oauth_config(
        &state.config.discord.client_id,
        state.config.network.http_eos_port,
    ) {
        Ok(cfg) => cfg,
        Err(err) => return api_error(StatusCode::SERVICE_UNAVAILABLE, err).into_response(),
    };
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let mut state_value = json!({ "nonce": nonce, "issuedAt": Utc::now().timestamp() });
    if let Some(origin) = &return_to {
        state_value["returnTo"] = json!(origin);
    }
    if let Err(err) = state
        .store
        .state_put(&format!("discord_oauth_state:{nonce}"), &state_value)
    {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    let url = format!(
        "https://discord.com/api/oauth2/authorize?client_id={}&redirect_uri={}&response_type=code&scope=identify&state={}",
        urlencode(&cfg.client_id),
        urlencode(&cfg.redirect_uri),
        urlencode(&nonce)
    );
    (
        StatusCode::OK,
        Json(json!({ "url": url, "state": nonce, "redirectUri": cfg.redirect_uri })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct DiscordCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

/// `GET /api/auth/discord/callback` — exchanges the authorization code, checks
/// bot ownership, links the account and returns a signed session JWT. When the
/// login started with a validated `returnTo`, it redirects to that admin-site
/// origin with the token in the URL fragment instead of returning JSON.
pub async fn discord_callback(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DiscordCallbackQuery>,
) -> Response {
    let state_meta = match query
        .state
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(nonce) => match consume_oauth_state(&state.store, nonce, Utc::now().timestamp()) {
            Ok(meta) => Some(meta),
            Err((status, err)) => return api_error(status, err).into_response(),
        },
        None => None,
    };
    let return_to = state_meta
        .as_ref()
        .and_then(|meta| meta.get("returnTo").and_then(Value::as_str))
        .and_then(allowed_admin_return_origin);
    let return_to_ref = return_to.as_deref();
    if let Some(err) = query.error {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            format!(
                "Discord authorization failed: {}",
                query.error_description.unwrap_or(err)
            ),
            return_to_ref,
        );
    }
    let Some(code) = query
        .code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "Missing Discord authorization code.".to_string(),
            return_to_ref,
        );
    };
    if state_meta.is_none() {
        return oauth_error_response(
            StatusCode::BAD_REQUEST,
            "Missing OAuth state nonce.".to_string(),
            return_to_ref,
        );
    }
    let cfg = match oauth_config(
        &state.config.discord.client_id,
        state.config.network.http_eos_port,
    ) {
        Ok(cfg) => cfg,
        Err(err) => {
            return oauth_error_response(StatusCode::SERVICE_UNAVAILABLE, err, return_to_ref)
        }
    };
    let code_owned = code.to_string();
    let cfg_for_exchange = cfg.clone();
    let token_result = tokio::task::spawn_blocking(move || {
        exchange_code_for_token(&cfg_for_exchange, &code_owned)
    })
    .await
    .unwrap_or_else(|e| Err(format!("Discord exchange task failed: {e}")));
    let access_token = match token_result {
        Ok(token) => token,
        Err(err) => return oauth_error_response(StatusCode::BAD_GATEWAY, err, return_to_ref),
    };
    let access_for_user = access_token.clone();
    let user_result = tokio::task::spawn_blocking(move || fetch_discord_user(&access_for_user))
        .await
        .unwrap_or_else(|e| Err(format!("Discord profile task failed: {e}")));
    let discord_user = match user_result {
        Ok(user) => user,
        Err(err) => return oauth_error_response(StatusCode::BAD_GATEWAY, err, return_to_ref),
    };
    let bot_token = cfg.bot_token.clone();
    let owner_result =
        tokio::task::spawn_blocking(move || bot_token.as_deref().and_then(fetch_bot_owner_id))
            .await
            .unwrap_or(None);
    let store = Arc::clone(&state.store);
    let cfg_clone = cfg.clone();
    let user_clone = DiscordUser {
        id: discord_user.id.clone(),
        username: discord_user.username.clone(),
        global_name: discord_user.global_name.clone(),
    };
    let link_result = tokio::task::spawn_blocking(move || {
        upsert_identity(&store, &cfg_clone, &user_clone, owner_result.as_deref())
    })
    .await
    .unwrap_or_else(|e| Err(format!("Discord link task failed: {e}")));
    let link = match link_result {
        Ok(link) => link,
        Err(err) => return oauth_error_response(StatusCode::BAD_REQUEST, err, return_to_ref),
    };
    let (token, exp) = match register_session_token(&state, &link) {
        Ok(v) => v,
        Err(err) => {
            return oauth_error_response(StatusCode::INTERNAL_SERVER_ERROR, err, return_to_ref)
        }
    };
    if let Some(origin) = return_to_ref {
        let hash = format!(
            "discord_token={}&discord_account={}&discord_username={}&discord_display_name={}&discord_role={}&discord_bot_owner={}",
            urlencode(&token),
            urlencode(&link.account_id),
            urlencode(&link.username),
            urlencode(&link.display_name),
            urlencode(&link.role),
            if link.is_bot_owner { "1" } else { "0" },
        );
        let location = format!("{origin}#{hash}");
        return (StatusCode::FOUND, [(LOCATION, location)]).into_response();
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "token": token,
            "tokenType": "Bearer",
            "expiresAt": exp,
            "accountId": link.account_id,
            "discordId": link.discord_id,
            "username": link.username,
            "displayName": link.display_name,
            "display_name": link.display_name,
            "role": link.role,
            "isBotOwner": link.is_bot_owner,
            "is_bot_owner": link.is_bot_owner,
        })),
    )
        .into_response()
}

/// `GET /api/auth/discord/me` — linked identity for a signed session token.
pub async fn discord_me(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(claims) = session_from_headers(&state, &headers) else {
        return api_error(
            StatusCode::UNAUTHORIZED,
            "A valid Discord session token is required.",
        )
        .into_response();
    };
    match state.store.discord_get_by_account_id(&claims.sub) {
        Ok(Some(link)) => (
            StatusCode::OK,
            Json(json!({
                "accountId": link.account_id,
                "discordId": link.discord_id,
                "username": link.username,
                "displayName": link.display_name,
                "role": link.role,
                "isBotOwner": link.is_bot_owner,
                "claims": claims,
            })),
        )
            .into_response(),
        Ok(None) => (
            StatusCode::OK,
            Json(json!({
                "accountId": claims.sub,
                "discordId": Value::Null,
                "displayName": claims.display_name,
                "role": claims.role,
                "isBotOwner": claims.is_bot_owner,
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

// ---------- Admin identity endpoints ----------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayNameRequest {
    #[serde(default, alias = "account_id")]
    pub account_id: Option<String>,
    #[serde(default, alias = "discord_id")]
    pub discord_id: Option<String>,
    #[serde(default, alias = "display_name")]
    pub display_name: String,
}

/// Resolve an account target from either `accountId` or a linked `discordId`.
pub fn resolve_target_account(
    store: &VaultStore,
    account_id: Option<&str>,
    discord_id: Option<&str>,
) -> Result<(String, Option<DiscordLinkRecord>), String> {
    if let Some(discord_id) = discord_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(link) = store.discord_get_by_discord_id(discord_id)? {
            return Ok((link.account_id.clone(), Some(link)));
        }
        let account_id = discord_account_id(discord_id)?;
        return Ok((account_id, None));
    }
    let account_id = account_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "accountId or discordId is required.".to_string())?;
    crate::accounts::validate_account_id(account_id)?;
    let link = store.discord_get_by_account_id(account_id)?;
    Ok((account_id.to_string(), link))
}

/// `POST /api/admin/account/display-name` — admin/dev override, also used by
/// the Discord `/devname` command. Brackets and `[EPIC]` tags are rejected for
/// every account so every player uses a custom name without a forced tag.
pub async fn admin_set_display_name(
    State(state): State<Arc<AppState>>,
    Json(req): Json<DisplayNameRequest>,
) -> impl IntoResponse {
    if req.display_name.trim().chars().count() > 256 {
        return api_error(StatusCode::BAD_REQUEST, "Display name input is too long.")
            .into_response();
    }
    let (account_id, link) = match resolve_target_account(
        &state.store,
        req.account_id.as_deref(),
        req.discord_id.as_deref(),
    ) {
        Ok(v) => v,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let display_name = match validate_display_name(&req.display_name, false) {
        Ok(name) => name,
        Err(err) => {
            let status = if req.display_name.contains('[') || req.display_name.contains(']') {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            };
            return api_error(status, err).into_response();
        }
    };
    match state
        .store
        .update_account_display_name(&account_id, &display_name)
    {
        Ok(vault) => {
            let _ =
                crate::accounts::sync_stored_display_name(&state, &account_id, &vault.display_name);
            let _ = state
                .xmpp_tx
                .send(crate::xmpp::build_profile_refresh_stanza_named(
                    &account_id,
                    "DisplayName_Updated",
                    Some(&vault.display_name),
                ));
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "accountId": account_id,
                    "displayName": vault.display_name,
                    "display_name": vault.display_name,
                    "role": link.as_ref().map(|l| l.role.clone()).unwrap_or_else(|| "player".to_string()),
                    "isBotOwner": link.as_ref().map(|l| l.is_bot_owner).unwrap_or(false),
                })),
            )
                .into_response()
        }
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordLinkRequest {
    #[serde(alias = "discord_id")]
    pub discord_id: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default, alias = "global_name")]
    pub global_name: Option<String>,
    #[serde(default, alias = "account_id")]
    pub account_id: Option<String>,
}

/// `POST /api/admin/discord/link` — bot `/link` provisioning. If `accountId`
/// is supplied and exists, it is linked; otherwise a `discord_<id>` account is
/// created. Owner/dev status is recalculated from `DEV_DISCORD_IDS` and the
/// Discord application owner when available.
pub async fn admin_discord_link(
    State(state): State<Arc<AppState>>,
    Json(req): Json<DiscordLinkRequest>,
) -> impl IntoResponse {
    let discord_id = req.discord_id.trim();
    if let Err(err) = discord_account_id(discord_id) {
        return api_error(StatusCode::BAD_REQUEST, err).into_response();
    }
    let cfg = oauth_config(
        &state.config.discord.client_id,
        state.config.network.http_eos_port,
    );
    let dev_csv = cfg
        .as_ref()
        .map(|c| c.dev_discord_ids.join(","))
        .unwrap_or_else(|_| env_non_empty("DEV_DISCORD_IDS").unwrap_or_default());
    let bot_token = cfg.as_ref().ok().and_then(|c| c.bot_token.clone());
    let owner_id =
        tokio::task::spawn_blocking(move || bot_token.as_deref().and_then(fetch_bot_owner_id))
            .await
            .unwrap_or(None);
    let (role, is_bot_owner) = resolve_discord_role(discord_id, owner_id.as_deref(), &dev_csv);
    let existing_link = match state.store.discord_get_by_discord_id(discord_id) {
        Ok(link) => link,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let target_account = match req
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(explicit) => match crate::accounts::validate_account_id(explicit) {
            Ok(id) => id,
            Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
        },
        None => existing_link
            .as_ref()
            .map(|l| l.account_id.clone())
            .unwrap_or_else(|| format!("discord_{discord_id}")),
    };
    let username = req
        .username
        .clone()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect::<String>();
    let global_name = req.global_name.clone().map(|g| {
        g.chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect::<String>()
    });
    let existing_vault = match state.store.get_account(&target_account) {
        Ok(v) => v,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let discord_name = sanitize_discord_display_name(&username, global_name.as_deref());
    let default_name = if is_bot_owner && discord_name == "DiscordPlayer" {
        BOT_OWNER_DEFAULT_DISPLAY_NAME.to_string()
    } else {
        discord_name
    };
    let display_name = existing_vault
        .as_ref()
        .map(|vault| sanitize_display_name(&vault.display_name, &default_name))
        .unwrap_or(default_name);
    if let Err(err) = state
        .store
        .get_or_create_account(&target_account, &display_name)
    {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    if let Err(err) = state
        .store
        .update_account_display_name(&target_account, &display_name)
    {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    let _ = crate::accounts::sync_stored_display_name(&state, &target_account, &display_name);
    let now = Utc::now().timestamp();
    let link = DiscordLinkRecord {
        discord_id: discord_id.to_string(),
        account_id: target_account.clone(),
        username,
        global_name,
        role: role.to_string(),
        is_bot_owner,
        display_name: display_name.clone(),
        linked_at: existing_link.as_ref().map(|l| l.linked_at).unwrap_or(now),
        updated_at: now,
    };
    if let Err(err) = state.store.discord_upsert(&link) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response();
    }
    let _ = state
        .xmpp_tx
        .send(crate::xmpp::build_profile_refresh_stanza_named(
            &target_account,
            "Discord_Linked",
            Some(&display_name),
        ));
    let (token, exp) = match register_session_token(&state, &link) {
        Ok(v) => v,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "token": token,
            "expiresAt": exp,
            "accountId": link.account_id,
            "discordId": link.discord_id,
            "displayName": link.display_name,
            "display_name": link.display_name,
            "role": link.role,
            "isBotOwner": link.is_bot_owner,
            "is_bot_owner": link.is_bot_owner,
        })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
pub struct DiscordLookupQuery {
    #[serde(alias = "discordId", alias = "discord_id")]
    pub discord_id: Option<String>,
    #[serde(alias = "accountId", alias = "account_id")]
    pub account_id: Option<String>,
}

/// `GET /api/admin/discord/lookup` — bot `/profile` lookup by Discord ID or
/// account ID. Returns the link, profile summary and special pack claims.
pub async fn admin_discord_lookup(
    State(state): State<Arc<AppState>>,
    Query(query): Query<DiscordLookupQuery>,
) -> impl IntoResponse {
    let link = if let Some(discord_id) = query.discord_id.as_deref() {
        match state.store.discord_get_by_discord_id(discord_id.trim()) {
            Ok(link) => link,
            Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
        }
    } else if let Some(account_id) = query.account_id.as_deref() {
        match state.store.discord_get_by_account_id(account_id.trim()) {
            Ok(link) => link,
            Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
        }
    } else {
        None
    };
    // Account-ID lookup also works for accounts without a Discord link, so the
    // admin player panel can inspect any local account.
    let account_id = match (&link, query.account_id.as_deref().map(str::trim)) {
        (Some(link), _) => link.account_id.clone(),
        (None, Some(account_id)) if !account_id.is_empty() => account_id.to_string(),
        (None, _) => {
            return api_error(
                StatusCode::NOT_FOUND,
                "No linked account. Use /link <accountId> first.",
            )
            .into_response();
        }
    };
    let vault = match state.store.get_account(&account_id) {
        Ok(Some(v)) => v,
        Ok(None) => {
            return api_error(StatusCode::NOT_FOUND, "Account vault was not found.")
                .into_response();
        }
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let role = link
        .as_ref()
        .map(|link| link.role.clone())
        .unwrap_or_else(|| "player".to_string());
    let is_bot_owner = link.as_ref().map(|link| link.is_bot_owner).unwrap_or(false);
    let display_name = sanitize_display_name(&vault.display_name, &vault.account_id);
    let packs: Vec<Value> = vault
        .claimed_special_packs
        .iter()
        .map(|(pack_id, claimed_at)| json!({ "packId": pack_id, "claimedAt": claimed_at }))
        .collect();
    (
        StatusCode::OK,
        Json(json!({
            "link": link,
            "account": {
                "accountId": vault.account_id,
                "displayName": display_name,
                "display_name": display_name,
                "role": role,
                "isBotOwner": is_bot_owner,
                "progressionMode": vault.progression_mode,
                "vbucks": vault.vbucks,
                "xp": vault.xp,
                "battlePassLevel": vault.battle_pass_level,
                "claimedSpecialPacks": packs,
            }
        })),
    )
        .into_response()
}

/// `GET /account/api/public/account/displayName/:displayName` — lookup by
/// exact custom display name (case-insensitive). Legacy bracket tags are removed.
pub async fn account_by_display_name(
    axum::extract::Path(display_name): axum::extract::Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let wanted = display_name.trim();
    if wanted.is_empty() || wanted.chars().count() > 64 {
        return api_error(StatusCode::BAD_REQUEST, "Invalid display name.").into_response();
    }
    let wanted_clean = sanitize_display_name(wanted, wanted);
    let vaults = match state.store.list_account_vaults() {
        Ok(v) => v,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let found = vaults
        .iter()
        .find(|v| {
            sanitize_display_name(&v.display_name, &v.account_id)
                .eq_ignore_ascii_case(&wanted_clean)
        })
        .or_else(|| {
            vaults
                .iter()
                .find(|v| v.account_id.eq_ignore_ascii_case(wanted))
        });
    match found {
        Some(vault) => {
            let display = sanitize_display_name(&vault.display_name, &vault.account_id);
            (
                StatusCode::OK,
                Json(json!({
                    "id": vault.account_id,
                    "displayName": display,
                    "externalAuths": {},
                    "progressionMode": vault.progression_mode,
                    "vbucks": vault.vbucks,
                    "stwPowerLevel": vault.stw_power_level,
                })),
            )
                .into_response()
        }
        None => api_error(StatusCode::NOT_FOUND, "Account display name not found.").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(tag: &str) -> (std::path::PathBuf, project_r_shared::ProjectRConfig) {
        let dir = std::env::temp_dir().join(format!(
            "projectr-oauth-test-{tag}-{}",
            uuid::Uuid::new_v4()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg = project_r_shared::ProjectRConfig::default();
        cfg.storage.database_dir = dir.display().to_string();
        (dir, cfg)
    }

    #[test]
    fn oauth_state_expiry_and_single_use_are_enforced() {
        let (dir, cfg) = temp_store("state-expiry");
        let store = VaultStore::open(&cfg).expect("open store");
        let now = Utc::now().timestamp();
        // A state nonce older than 10 minutes must fail and be consumed.
        let expired = "expired_nonce_123";
        store
            .state_put(
                &format!("discord_oauth_state:{expired}"),
                &json!({ "nonce": expired, "issuedAt": now - OAUTH_STATE_TTL_SECS - 5 }),
            )
            .expect("seed expired state");
        let err = consume_oauth_state(&store, expired, now).expect_err("expired state must fail");
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert!(err.1.contains("expired"));
        // The expired nonce was deleted; a second attempt is unknown.
        let err_again =
            consume_oauth_state(&store, expired, now).expect_err("consumed state must fail");
        assert!(err_again.1.contains("Unknown or expired"));

        // A fresh nonce works exactly once.
        let fresh = "fresh_nonce_456";
        store
            .state_put(
                &format!("discord_oauth_state:{fresh}"),
                &json!({ "nonce": fresh, "issuedAt": now }),
            )
            .expect("seed fresh state");
        assert!(consume_oauth_state(&store, fresh, now).is_ok());
        let replay = consume_oauth_state(&store, fresh, now).expect_err("replay must fail");
        assert_eq!(replay.0, StatusCode::BAD_REQUEST);

        // Malformed state input is rejected with 400 before storage lookup.
        let bad = consume_oauth_state(&store, "bad state/../", now).expect_err("malformed state");
        assert_eq!(bad.0, StatusCode::BAD_REQUEST);
        assert!(bad.1.contains("Malformed"));
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn owner_match_gets_dev_role_and_normal_user_gets_player() {
        let (role, owner) =
            resolve_discord_role("111111111111111111", Some("111111111111111111"), "");
        assert_eq!(role, "dev");
        assert!(owner);
        let (role, owner) =
            resolve_discord_role("222222222222222222", Some("111111111111111111"), "");
        assert_eq!(role, "player");
        assert!(!owner);
        // DEV_DISCORD_IDS is an explicit override.
        let (role, owner) =
            resolve_discord_role("333333333333333333", None, "333333333333333333, 444");
        assert_eq!(role, "dev");
        assert!(owner);
        // Injection / malformed ids are never elevated.
        let (role, owner) = resolve_discord_role("1 OR 1=1", Some("1 OR 1=1"), "");
        assert_eq!(role, "player");
        assert!(!owner);
    }

    #[test]
    fn display_names_are_custom_and_never_keep_epic_tags() {
        for privileged in [false, true] {
            assert!(validate_display_name("[EPIC] carmiela", privileged).is_err());
            assert!(validate_display_name("Player[Dev]", privileged).is_err());
            assert!(validate_display_name("name]", privileged).is_err());
        }
        assert_eq!(
            validate_display_name("  Custom   Name  ", true).unwrap(),
            "Custom Name"
        );
        assert_eq!(
            validate_display_name("Normal_Player", false).unwrap(),
            "Normal_Player"
        );
        // Control and HTML characters are stripped before validation.
        assert_eq!(
            validate_display_name("Bob<script>\u{0007}", false).unwrap(),
            "Bobscript"
        );
        assert!(validate_display_name("ab", false).is_err());
        assert!(validate_display_name("a".repeat(33).as_str(), true).is_err());
        assert!(validate_display_name("bad name!", true).is_err());
        // Legacy tags are removed from stored and imported names.
        assert_eq!(
            sanitize_display_name("[EPIC] carmiela", "fallback"),
            "carmiela"
        );
        assert_eq!(
            sanitize_display_name("  [EPIC]   carmiela  ", "fallback"),
            "carmiela"
        );
        assert_eq!(sanitize_display_name("[EPIC]", "acct_1"), "acct_1");
        assert_eq!(
            sanitize_display_name("Legacy[Dev]Name", "acct_1"),
            "LegacyName"
        );
    }

    #[test]
    fn discord_linking_uses_custom_names_and_cleans_legacy_owner_tag() {
        let (dir, cfg) = temp_store("owner-custom-name");
        let store = VaultStore::open(&cfg).expect("open store");
        let oauth = DiscordOAuthConfig {
            client_id: "test".to_string(),
            client_secret: "test".to_string(),
            redirect_uri: "http://127.0.0.1/cb".to_string(),
            bot_token: None,
            dev_discord_ids: Vec::new(),
        };
        let owner_id = "100000000000000001";
        store
            .update_account_display_name(&format!("discord_{owner_id}"), "[EPIC] carmiela")
            .expect("seed legacy owner");
        let legacy_owner = DiscordUser {
            id: owner_id.to_string(),
            username: "carmiela".to_string(),
            global_name: Some("[EPIC] carmiela".to_string()),
        };
        let link = upsert_identity(&store, &oauth, &legacy_owner, Some(owner_id))
            .expect("link legacy owner");
        assert!(link.is_bot_owner);
        assert_eq!(link.display_name, "carmiela");
        let vault = store
            .get_account(&link.account_id)
            .expect("read owner")
            .expect("owner vault");
        assert_eq!(vault.display_name, "carmiela");

        let custom_id = "100000000000000002";
        let custom_owner = DiscordUser {
            id: custom_id.to_string(),
            username: "whatever".to_string(),
            global_name: Some("My Custom Name".to_string()),
        };
        let custom_link = upsert_identity(&store, &oauth, &custom_owner, Some(custom_id))
            .expect("link custom owner");
        assert!(custom_link.is_bot_owner);
        assert_eq!(custom_link.display_name, "My Custom Name");
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn admin_return_origin_allowlist_is_strict() {
        assert_eq!(
            allowed_admin_return_origin("https://project-r-admin-ker4ud.freebuff.site"),
            Some("https://project-r-admin-ker4ud.freebuff.site".to_string())
        );
        assert_eq!(
            allowed_admin_return_origin("https://project-r-admin-ker4ud.freebuff.site/"),
            Some("https://project-r-admin-ker4ud.freebuff.site".to_string())
        );
        assert_eq!(
            allowed_admin_return_origin("https://project-r-admin-ker4ud-preview.freebuff.site"),
            Some("https://project-r-admin-ker4ud-preview.freebuff.site".to_string())
        );
        assert_eq!(
            allowed_admin_return_origin("http://127.0.0.1:8080"),
            Some("http://127.0.0.1:8080".to_string())
        );
        assert_eq!(
            allowed_admin_return_origin("http://localhost:4173/"),
            Some("http://localhost:4173".to_string())
        );
        assert!(allowed_admin_return_origin("https://evil.example").is_none());
        assert!(allowed_admin_return_origin("http://192.168.1.5:8080").is_none());
        assert!(allowed_admin_return_origin("http://127.0.0.1@evil.example").is_none());
        assert!(
            allowed_admin_return_origin("https://project-r-admin-ker4ud.freebuff.site/path")
                .is_none()
        );
        assert!(
            allowed_admin_return_origin("https://project-r-admin-ker4ud.freebuff.site?x=1")
                .is_none()
        );
        assert!(allowed_admin_return_origin("javascript:alert(1)").is_none());
    }

    #[test]
    fn discord_display_sanitizer_is_bounded() {
        assert_eq!(
            sanitize_discord_display_name("carmiela", Some("[EPIC] carmiela")),
            "carmiela"
        );
        assert_eq!(sanitize_discord_display_name("ab", None), "DiscordPlayer");
        let long = sanitize_discord_display_name(&"x".repeat(100), None);
        assert!(long.chars().count() <= 32);
    }
}
