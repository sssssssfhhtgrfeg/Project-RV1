//! Rust-owned portal profile editors: cosmetic style overrides and career
//! stats. The Node portal proxies `/api/vault/style` and `/api/vault/stats`
//! here so the SQLite WAL account vault stays the only writer.

use crate::{api_error, AppState};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use project_r_shared::AccountVault;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::sync::Arc;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleActionRequest {
    #[serde(default, alias = "template_id")]
    pub template_id: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub channel: Option<String>,
    #[serde(default)]
    pub option: Option<String>,
    #[serde(default, alias = "option_name")]
    pub option_name: Option<String>,
    #[serde(default, alias = "account_id")]
    pub account_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsActionRequest {
    #[serde(default)]
    pub wins: Option<f64>,
    #[serde(default)]
    pub eliminations: Option<f64>,
    #[serde(default, alias = "matches_played")]
    pub matches_played: Option<f64>,
    #[serde(default, alias = "battle_pass_level")]
    pub battle_pass_level: Option<f64>,
    #[serde(default, alias = "stw_power_level")]
    pub stw_power_level: Option<f64>,
    #[serde(default, alias = "account_id")]
    pub account_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedStyle {
    pub template_id: String,
    pub action: String,
    pub channel: Option<String>,
    pub option: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedStats {
    pub wins: Option<u64>,
    pub eliminations: Option<u64>,
    pub matches_played: Option<u64>,
    pub battle_pass_level: Option<u32>,
    pub stw_power_level: Option<u32>,
}

fn valid_template_id(value: &str) -> bool {
    if value.len() > 180 {
        return false;
    }
    let Some((prefix, rest)) = value.split_once(':') else {
        return false;
    };
    !prefix.is_empty()
        && prefix
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !rest.is_empty()
        && rest.len() <= 160
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn valid_style_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn valid_account_id(account_id: &str) -> bool {
    !account_id.is_empty()
        && account_id.len() <= 64
        && account_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

pub fn parse_style_request(req: &StyleActionRequest) -> Result<ParsedStyle, String> {
    let template_id = req.template_id.trim().to_string();
    if !valid_template_id(&template_id) {
        return Err("Invalid cosmetic template ID.".to_string());
    }
    let action = req.action.trim().to_ascii_lowercase();
    if !matches!(action.as_str(), "set" | "add" | "remove" | "reset") {
        return Err("Style action must be set, add, remove or reset.".to_string());
    }
    if action == "reset" {
        return Ok(ParsedStyle {
            template_id,
            action,
            channel: None,
            option: None,
        });
    }
    let channel = req.channel.as_deref().unwrap_or("").trim().to_string();
    let option = req.option.as_deref().unwrap_or("").trim().to_string();
    if !valid_style_token(&channel) {
        return Err(
            "Style channel must be 1-64 letters, numbers, dot, dash or underscore.".to_string(),
        );
    }
    if !valid_style_token(&option) {
        return Err(
            "Style option tag must be 1-64 letters, numbers, dot, dash or underscore.".to_string(),
        );
    }
    if req.option_name.as_deref().unwrap_or("").chars().count() > 80 {
        return Err("Style option name must be 80 characters or fewer.".to_string());
    }
    Ok(ParsedStyle {
        template_id,
        action,
        channel: Some(channel),
        option: Some(option),
    })
}

/// Apply a validated style action to the vault and sync Athena variants.
pub fn apply_style_to_vault(vault: &mut AccountVault, parsed: &ParsedStyle) {
    let key = parsed.template_id.to_ascii_lowercase();
    if parsed.action == "reset" {
        vault.item_styles.remove(&key);
        crate::catalog::apply_style_override_to_athena(vault, &parsed.template_id);
        return;
    }
    let Some(channel) = parsed.channel.as_deref() else {
        return;
    };
    let Some(option) = parsed.option.as_deref() else {
        return;
    };
    let mut remove_entry = false;
    {
        let entry = vault.item_styles.entry(key.clone()).or_default();
        match parsed.action.as_str() {
            "set" | "add" => {
                let owned = entry.owned.entry(channel.to_string()).or_default();
                if !owned.iter().any(|tag| tag.eq_ignore_ascii_case(option)) {
                    // Oversized vectors from older data must also end at 64:
                    // drain enough leading tags to leave room for the new one.
                    if owned.len() >= 64 {
                        let excess = owned.len() - 63;
                        owned.drain(0..excess);
                    }
                    owned.push(option.to_string());
                }
                entry.active.insert(channel.to_string(), option.to_string());
                entry
                    .hidden_channels
                    .retain(|name| !name.eq_ignore_ascii_case(channel));
            }
            "remove" => {
                let mut channel_empty = true;
                if let Some(owned) = entry.owned.get_mut(channel) {
                    owned.retain(|tag| !tag.eq_ignore_ascii_case(option));
                    channel_empty = owned.is_empty();
                }
                if channel_empty {
                    entry.owned.remove(channel);
                    entry.active.remove(channel);
                    if !entry
                        .hidden_channels
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(channel))
                    {
                        entry.hidden_channels.push(channel.to_string());
                    }
                } else {
                    let active_removed = entry
                        .active
                        .get(channel)
                        .map(|active| active.eq_ignore_ascii_case(option))
                        .unwrap_or(false);
                    if active_removed {
                        let fallback = entry
                            .owned
                            .get(channel)
                            .and_then(|owned| owned.last())
                            .cloned();
                        match fallback {
                            Some(tag) => {
                                entry.active.insert(channel.to_string(), tag);
                            }
                            None => {
                                entry.active.remove(channel);
                            }
                        }
                    }
                }
                remove_entry = entry.owned.is_empty() && entry.hidden_channels.is_empty();
            }
            _ => {}
        }
    }
    if remove_entry {
        vault.item_styles.remove(&key);
    }
    crate::catalog::apply_style_override_to_athena(vault, &parsed.template_id);
}

pub fn parse_stats_request(req: &StatsActionRequest) -> Result<ParsedStats, String> {
    let raw = [
        req.wins,
        req.eliminations,
        req.matches_played,
        req.battle_pass_level,
        req.stw_power_level,
    ];
    if raw.iter().all(Option::is_none) {
        return Err("Provide at least one stat value.".to_string());
    }
    if raw
        .iter()
        .flatten()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return Err("Stat values must be finite non-negative numbers.".to_string());
    }
    Ok(ParsedStats {
        wins: req.wins.map(|v| (v.trunc() as u64).min(100_000)),
        eliminations: req.eliminations.map(|v| (v.trunc() as u64).min(1_000_000)),
        matches_played: req
            .matches_played
            .map(|v| (v.trunc() as u64).min(1_000_000)),
        battle_pass_level: req
            .battle_pass_level
            .map(|v| (v.trunc() as u32).clamp(1, 1000)),
        stw_power_level: req
            .stw_power_level
            .map(|v| (v.trunc() as u32).clamp(1, 145)),
    })
}

fn ensure_attributes(value: &mut Value) -> Option<&mut Map<String, Value>> {
    if !value.is_object() {
        *value = json!({});
    }
    let Value::Object(obj) = value else {
        return None;
    };
    let attrs = obj.entry("attributes").or_insert_with(|| json!({}));
    if !attrs.is_object() {
        *attrs = json!({});
    }
    match attrs {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// Apply validated career stat edits to the vault and Athena profile.
pub fn apply_stats_to_vault(
    vault: &mut AccountVault,
    stats: &ParsedStats,
) -> Result<Value, String> {
    if let Some(level) = stats.battle_pass_level {
        vault.battle_pass_level = level;
        vault.xp = u64::from(level) * 80_000;
    }
    if let Some(power) = stats.stw_power_level {
        vault.stw_power_level = power;
    }
    let mut applied = Map::new();
    if let Some(wins) = stats.wins {
        applied.insert("wins".to_string(), json!(wins));
    }
    if let Some(eliminations) = stats.eliminations {
        applied.insert("eliminations".to_string(), json!(eliminations));
    }
    if let Some(matches_played) = stats.matches_played {
        applied.insert("matchesPlayed".to_string(), json!(matches_played));
    }
    if let Some(level) = stats.battle_pass_level {
        applied.insert("battlePassLevel".to_string(), json!(level));
    }
    if let Some(power) = stats.stw_power_level {
        applied.insert("stwPowerLevel".to_string(), json!(power));
    }

    let athena = vault
        .profiles
        .get_mut("athena")
        .ok_or_else(|| "athena profile missing".to_string())?;
    if let Some(attrs) = ensure_attributes(&mut athena.stats) {
        if let Some(wins) = stats.wins {
            attrs.insert("wins".to_string(), json!(wins));
        }
        if let Some(eliminations) = stats.eliminations {
            attrs.insert("eliminations".to_string(), json!(eliminations));
        }
        if let Some(matches_played) = stats.matches_played {
            attrs.insert("matches_played".to_string(), json!(matches_played));
        }
        if let Some(level) = stats.battle_pass_level {
            attrs.insert("level".to_string(), json!(level));
            attrs.insert("book_level".to_string(), json!(level));
            attrs.insert("xp".to_string(), json!(vault.xp));
        }
        if let Some(power) = stats.stw_power_level {
            attrs.insert("power_level".to_string(), json!(power));
        }
    }
    athena.rvn += 1;
    athena.command_revision += 1;
    athena.updated = chrono::Utc::now();

    if let Some(common_core) = vault.profiles.get_mut("common_core") {
        if let Some(attrs) = ensure_attributes(&mut common_core.stats) {
            if let Some(wins) = stats.wins {
                attrs.insert("wins".to_string(), json!(wins));
            }
            if let Some(eliminations) = stats.eliminations {
                attrs.insert("eliminations".to_string(), json!(eliminations));
            }
            if let Some(matches_played) = stats.matches_played {
                attrs.insert("matchesPlayed".to_string(), json!(matches_played));
            }
            if let Some(level) = stats.battle_pass_level {
                attrs.insert("level".to_string(), json!(level));
            }
            if let Some(power) = stats.stw_power_level {
                attrs.insert("powerLevel".to_string(), json!(power));
            }
        }
        common_core.rvn += 1;
        common_core.command_revision += 1;
        common_core.updated = chrono::Utc::now();
    }
    Ok(Value::Object(applied))
}

fn style_target_account(req: &StyleActionRequest) -> Result<String, String> {
    let account = req
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("ProjectR_OfflineUser");
    if !valid_account_id(account) {
        return Err("Invalid accountId.".to_string());
    }
    Ok(account.to_string())
}

fn stats_target_account(req: &StatsActionRequest) -> Result<String, String> {
    let account = req
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("ProjectR_OfflineUser");
    if !valid_account_id(account) {
        return Err("Invalid accountId.".to_string());
    }
    Ok(account.to_string())
}

/// `POST /api/projectr/admin/style` — Rust-owned cosmetic style override.
pub async fn post_style(
    State(state): State<Arc<AppState>>,
    Json(req): Json<StyleActionRequest>,
) -> Response {
    let parsed = match parse_style_request(&req) {
        Ok(value) => value,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let account_id = match style_target_account(&req) {
        Ok(value) => value,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    match state.store.mutate_account(&account_id, |vault| {
        apply_style_to_vault(vault, &parsed);
        Ok(())
    }) {
        Ok(vault) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "accountId": vault.account_id,
                "style": {
                    "templateId": parsed.template_id,
                    "action": parsed.action,
                    "channel": parsed.channel,
                    "option": parsed.option,
                },
                "itemStyle": vault.item_styles.get(&parsed.template_id.to_ascii_lowercase()),
                "updatedAt": vault.updated_at,
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

/// `POST /api/projectr/admin/stats` — Rust-owned career stat editor.
pub async fn post_stats(
    State(state): State<Arc<AppState>>,
    Json(req): Json<StatsActionRequest>,
) -> Response {
    let parsed = match parse_stats_request(&req) {
        Ok(value) => value,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let account_id = match stats_target_account(&req) {
        Ok(value) => value,
        Err(err) => return api_error(StatusCode::BAD_REQUEST, err).into_response(),
    };
    let mut applied = Value::Null;
    let result = state.store.mutate_account(&account_id, |vault| {
        applied = apply_stats_to_vault(vault, &parsed)?;
        Ok(())
    });
    match result {
        Ok(vault) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "accountId": vault.account_id,
                "stats": applied,
                "wins": vault
                    .profiles
                    .get("athena")
                    .and_then(|p| p.stats.pointer("/attributes/wins"))
                    .and_then(Value::as_u64),
                "eliminations": vault
                    .profiles
                    .get("athena")
                    .and_then(|p| p.stats.pointer("/attributes/eliminations"))
                    .and_then(Value::as_u64),
                "matchesPlayed": vault
                    .profiles
                    .get("athena")
                    .and_then(|p| p.stats.pointer("/attributes/matches_played"))
                    .and_then(Value::as_u64),
                "battlePassLevel": vault.battle_pass_level,
                "xp": vault.xp,
                "stwPowerLevel": vault.stw_power_level,
                "updatedAt": vault.updated_at,
            })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::VaultStore;
    use project_r_shared::ProjectRConfig;

    fn temp_config() -> ProjectRConfig {
        let mut cfg = ProjectRConfig::default();
        let dir = std::env::temp_dir().join(format!(
            "projectr-portal-profile-test-{}",
            uuid::Uuid::new_v4()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        cfg.storage.database_dir = dir.display().to_string();
        cfg
    }

    fn style_req(template: &str, action: &str, channel: &str, option: &str) -> StyleActionRequest {
        StyleActionRequest {
            template_id: template.to_string(),
            action: action.to_string(),
            channel: Some(channel.to_string()),
            option: Some(option.to_string()),
            option_name: None,
            account_id: None,
        }
    }

    #[test]
    fn style_actions_persist_in_sqlite_and_sync_athena_variants() {
        let cfg = temp_config();
        let store = VaultStore::open(&cfg).expect("open sqlite vault");
        let template = "AthenaCharacter:CID_001_Athena_Commando_F_Default";
        let key = template.to_ascii_lowercase();

        let add = parse_style_request(&style_req(template, "add", "Material", "Mat3")).unwrap();
        let vault = store
            .mutate_account("ProjectR_OfflineUser", |v| {
                apply_style_to_vault(v, &add);
                Ok(())
            })
            .unwrap();
        let entry = vault.item_styles.get(&key).expect("style entry stored");
        assert_eq!(
            entry.active.get("Material").map(String::as_str),
            Some("Mat3")
        );
        assert_eq!(
            entry.owned.get("Material").map(Vec::as_slice),
            Some(["Mat3".to_string()].as_slice())
        );
        let variants = vault.profiles["athena"].items[template]
            .attributes
            .get("variants")
            .and_then(Value::as_array)
            .expect("athena variants");
        assert_eq!(variants.len(), 1);
        assert_eq!(variants[0]["channel"], "Material");
        assert_eq!(variants[0]["active"], "Mat3");

        let remove =
            parse_style_request(&style_req(template, "remove", "Material", "Mat3")).unwrap();
        let vault = store
            .mutate_account("ProjectR_OfflineUser", |v| {
                apply_style_to_vault(v, &remove);
                Ok(())
            })
            .unwrap();
        let entry = vault.item_styles.get(&key).expect("hidden channel kept");
        assert!(entry.owned.is_empty());
        assert_eq!(entry.hidden_channels, vec!["Material".to_string()]);
        let variants = vault.profiles["athena"].items[template]
            .attributes
            .get("variants")
            .and_then(Value::as_array)
            .expect("athena variants");
        assert!(variants.is_empty());

        let reset = parse_style_request(&style_req(template, "reset", "", "")).unwrap();
        let vault = store
            .mutate_account("ProjectR_OfflineUser", |v| {
                apply_style_to_vault(v, &reset);
                Ok(())
            })
            .unwrap();
        assert!(!vault.item_styles.contains_key(&key));
        assert!(vault.profiles["athena"].items[template]
            .attributes
            .get("variants")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty));

        let set = parse_style_request(&style_req(template, "set", "Material", "Mat1")).unwrap();
        store
            .mutate_account("ProjectR_OfflineUser", |v| {
                apply_style_to_vault(v, &set);
                Ok(())
            })
            .unwrap();
        // Reopen from disk to prove the style override is in SQLite WAL, not memory.
        let reopened = VaultStore::open(&cfg).expect("reopen sqlite vault");
        let saved = reopened
            .get_account("ProjectR_OfflineUser")
            .unwrap()
            .expect("account");
        assert_eq!(
            saved.item_styles[&key]
                .active
                .get("Material")
                .map(String::as_str),
            Some("Mat1")
        );
    }

    #[test]
    fn style_add_evicts_enough_tags_from_oversized_owned_vectors() {
        let cfg = temp_config();
        let store = VaultStore::open(&cfg).expect("open sqlite vault");
        let template = "AthenaCharacter:CID_001_Athena_Commando_F_Default";
        let key = template.to_ascii_lowercase();
        let first = parse_style_request(&style_req(template, "add", "Material", "Mat0")).unwrap();
        let mut vault = store
            .get_or_create_account("ProjectR_OfflineUser", "ProjectRUser")
            .unwrap();
        apply_style_to_vault(&mut vault, &first);
        let entry = vault.item_styles.get_mut(&key).expect("style entry");
        let owned = entry.owned.get_mut("Material").expect("owned tags");
        for i in 1..70 {
            owned.push(format!("Mat{i}"));
        }
        assert_eq!(owned.len(), 70);

        let next = parse_style_request(&style_req(template, "add", "Material", "MatNew")).unwrap();
        apply_style_to_vault(&mut vault, &next);
        let entry = &vault.item_styles[&key];
        let owned = &entry.owned["Material"];
        assert_eq!(owned.len(), 64);
        assert_eq!(owned.last().map(String::as_str), Some("MatNew"));
        assert_eq!(
            entry.active.get("Material").map(String::as_str),
            Some("MatNew")
        );
    }

    #[test]
    fn stats_actions_clamp_persist_and_update_athena() {
        let cfg = temp_config();
        let store = VaultStore::open(&cfg).expect("open sqlite vault");
        let req = StatsActionRequest {
            wins: Some(12.9),
            eliminations: Some(140.0),
            matches_played: Some(7.0),
            battle_pass_level: Some(85.0),
            stw_power_level: Some(500.0),
            account_id: None,
        };
        let parsed = parse_stats_request(&req).expect("valid stats");
        assert_eq!(parsed.wins, Some(12));
        assert_eq!(parsed.battle_pass_level, Some(85));
        assert_eq!(parsed.stw_power_level, Some(145));

        let applied = {
            let mut out = Value::Null;
            store
                .mutate_account("ProjectR_OfflineUser", |v| {
                    out = apply_stats_to_vault(v, &parsed)?;
                    Ok(())
                })
                .expect("mutate stats");
            out
        };
        assert_eq!(applied["wins"], 12);
        assert_eq!(applied["matchesPlayed"], 7);

        let reopened = VaultStore::open(&cfg).expect("reopen sqlite vault");
        let saved = reopened
            .get_account("ProjectR_OfflineUser")
            .unwrap()
            .expect("account");
        assert_eq!(saved.battle_pass_level, 85);
        assert_eq!(saved.xp, 85 * 80_000);
        assert_eq!(saved.stw_power_level, 145);
        let attrs = &saved.profiles["athena"].stats["attributes"];
        assert_eq!(attrs["wins"], 12);
        assert_eq!(attrs["eliminations"], 140);
        assert_eq!(attrs["matches_played"], 7);
        assert_eq!(attrs["book_level"], 85);

        let invalid = StatsActionRequest {
            wins: Some(-1.0),
            eliminations: None,
            matches_played: None,
            battle_pass_level: None,
            stw_power_level: None,
            account_id: None,
        };
        assert!(parse_stats_request(&invalid).is_err());
        let empty = StatsActionRequest::default();
        assert!(parse_stats_request(&empty).is_err());
    }
}
