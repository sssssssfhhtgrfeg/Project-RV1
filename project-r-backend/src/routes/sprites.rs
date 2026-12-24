//! Persistent Sprite Collection, Sprite Dust, extraction, summoning and
//! Service Station API. Picking up a Sprite in-match never writes here; only
//! explicit extraction commits an unlock.

use crate::AppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Datelike, Utc};
use hmac::{Hmac, Mac};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Serialize, Deserialize)]
pub struct SpriteManifest {
    pub algorithm: String,
    pub timestamp: String,
    pub catalog_count: u32,
    pub files: BTreeMap<String, String>,
    pub signature: String,
}

#[derive(Debug, Serialize)]
pub struct SpriteVerifyResponse {
    pub verified: bool,
    pub checked_count: u32,
    pub mismatched: Vec<String>,
    pub catalog_count: u32,
    pub manifest_timestamp: String,
}

#[derive(Debug, Deserialize)]
pub struct ExtractSpriteRequest {
    pub account_id: String,
    pub sprite_id: String,
    pub variant: String,
    pub match_level: u8,
    pub method: String,
    pub server_xp_rate: f32,
    #[serde(default)]
    pub xp_rate: Option<f32>,
}

#[derive(Debug, Deserialize)]
pub struct SummonSpriteRequest {
    pub account_id: String,
    pub sprite_id: String,
    pub variant: String,
    pub lost_on_death: bool,
}

#[derive(Debug, Deserialize)]
pub struct MarkLostRequest {
    pub account_id: String,
    #[serde(default)]
    pub sprite_id: Option<String>,
    #[serde(default)]
    pub variant: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ServiceStationRequest {
    pub account_id: String,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub service: Option<String>,
    #[serde(default)]
    pub sprite_id: Option<String>,
    #[serde(default)]
    pub variant: Option<String>,
    #[serde(default)]
    pub current_rarity: Option<String>,
    #[serde(default)]
    pub target_rarity: Option<String>,
}

const VALID_METHODS: &[&str] = &[
    "extraction_site",
    "portable_extractor",
    "porta_crate",
    "victory_royale",
];

const MASTERY_COSMETICS: &[(i64, &str, &str)] = &[
    (1, "AthenaDance:EID_ExtractionFrame", "Extraction Frame"),
    (
        3,
        "AthenaBackpack:BID_StealthExtractionFrame",
        "Stealth Extraction Frame",
    ),
    (5, "AthenaCharacter:CID_TheGuardian", "The Guardian"),
];

pub fn dust_cost_for_summon(rarity: &str, variant: &str, lost_on_death: bool) -> i64 {
    if !lost_on_death {
        return 0;
    }
    let base = match rarity {
        "mythic" => 5000,
        "legendary" => 2500,
        "epic" => 1250,
        _ => 500,
    };
    let mult = if variant.eq_ignore_ascii_case("Base") {
        1
    } else {
        2
    };
    (base * mult).min(10_000)
}

pub fn verify_sprite_pack(sprites_dir: &FsPath, signing_key: &str) -> SpriteVerifyResponse {
    let manifest_path = sprites_dir.join("manifest.sha256.json");
    let Ok(raw) = fs::read_to_string(&manifest_path) else {
        return SpriteVerifyResponse {
            verified: false,
            checked_count: 0,
            mismatched: vec!["manifest.sha256.json missing".into()],
            catalog_count: 0,
            manifest_timestamp: String::new(),
        };
    };
    let Ok(manifest) = serde_json::from_str::<SpriteManifest>(&raw) else {
        return SpriteVerifyResponse {
            verified: false,
            checked_count: 0,
            mismatched: vec!["manifest.sha256.json invalid JSON".into()],
            catalog_count: 0,
            manifest_timestamp: String::new(),
        };
    };
    let canonical = json!({
        "timestamp": manifest.timestamp,
        "files": manifest.files,
    })
    .to_string();
    let mut mac = HmacSha256::new_from_slice(signing_key.as_bytes()).expect("HMAC key");
    mac.update(canonical.as_bytes());
    let sig_ok = hex::encode(mac.finalize().into_bytes()) == manifest.signature;

    let mut mismatched = Vec::new();
    if !sig_ok {
        mismatched.push("manifest signature invalid".into());
    }
    for (rel, expected_sha) in &manifest.files {
        let full = sprites_dir.join(rel);
        match fs::read(&full) {
            Ok(bytes) => {
                let actual = hex::encode(Sha256::digest(&bytes));
                if &actual != expected_sha {
                    mismatched.push(rel.clone());
                }
            }
            Err(_) => mismatched.push(format!("{rel} (missing)")),
        }
    }
    SpriteVerifyResponse {
        verified: mismatched.is_empty(),
        checked_count: manifest.files.len() as u32,
        mismatched,
        catalog_count: manifest.catalog_count,
        manifest_timestamp: manifest.timestamp,
    }
}

fn sprites_dir() -> PathBuf {
    std::env::var("PROJECTR_SPRITES_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("assets/sprites"))
}

fn signing_key() -> String {
    std::env::var("SPRITE_MANIFEST_KEY")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "project-r-dev-sprite-signing-key".to_string())
}

fn json_error(status: StatusCode, code: &str, message: impl Into<String>) -> Response {
    (
        status,
        Json(json!({ "ok": false, "error": message.into(), "code": code })),
    )
        .into_response()
}

fn clean_id(value: &str) -> Result<String, Response> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(json_error(
            StatusCode::BAD_REQUEST,
            "INVALID_ID",
            "account_id and sprite_id are required.",
        ));
    }
    Ok(trimmed.to_string())
}

fn ensure_dust_row(state: &AppState, account_id: &str) -> Result<(), String> {
    state.store.db().with_tx(|tx| {
        tx.execute(
            "INSERT OR IGNORE INTO player_sprite_dust \
             (account_id, sprite_dust, portable_extractors, daily_station_claims) \
             VALUES (?1, 0, 1, '{}')",
            params![account_id],
        )
        .map_err(|e| format!("sprite dust init failed: {e}"))?;
        Ok(())
    })
}

fn catalog_entry(sprite_id: &str) -> Option<Value> {
    let path = sprites_dir().join("catalog.json");
    let raw = fs::read_to_string(path).ok()?;
    let catalog: Value = serde_json::from_str(&raw).ok()?;
    catalog
        .get("sprites")?
        .as_array()?
        .iter()
        .find(|s| s.get("id").and_then(Value::as_str) == Some(sprite_id))
        .cloned()
}

fn grant_mastery_cosmetics(
    state: &AppState,
    account_id: &str,
    mastered_count: i64,
) -> Result<Vec<String>, String> {
    let mut granted = Vec::new();
    for (threshold, template_id, _name) in MASTERY_COSMETICS {
        if mastered_count >= *threshold {
            granted.push((*template_id).to_string());
        }
    }
    if granted.is_empty() {
        return Ok(Vec::new());
    }
    let _ = state.store.get_or_create_account(account_id, account_id);
    let list = granted.clone();
    state.store.mutate_account(account_id, move |vault| {
        if let Some(athena) = vault.profiles.get_mut("athena") {
            for tid in &list {
                athena
                    .items
                    .entry(tid.clone())
                    .or_insert_with(|| project_r_shared::McpItem {
                        template_id: tid.clone(),
                        attributes: json!({
                            "item_seen": true,
                            "granted_via": "sprite_mastery",
                        }),
                        quantity: 1,
                    });
            }
            athena.rvn += 1;
            athena.command_revision += 1;
            athena.updated = Utc::now();
        }
        Ok(())
    })?;
    Ok(granted)
}

fn variant_dust_bonus(rarity: &str, variant: &str) -> f64 {
    if variant.eq_ignore_ascii_case("Gummy") {
        if rarity.eq_ignore_ascii_case("legendary") || rarity.eq_ignore_ascii_case("mythic") {
            1.20
        } else {
            1.10
        }
    } else if variant.eq_ignore_ascii_case("Gold") {
        1.10
    } else {
        1.0
    }
}

pub async fn http_verify() -> Response {
    let result = verify_sprite_pack(&sprites_dir(), &signing_key());
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "verified": result.verified,
            "checked_count": result.checked_count,
            "catalog_count": result.catalog_count,
            "manifest_timestamp": result.manifest_timestamp,
            "mismatched": result.mismatched,
            "verificationStatus": if result.verified { "verified" } else { "failed" },
        })),
    )
        .into_response()
}

pub async fn http_collection(
    State(state): State<Arc<AppState>>,
    Path(account_id): Path<String>,
) -> Response {
    let account_id = match clean_id(&account_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if let Err(err) = ensure_dust_row(&state, &account_id) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "SPRITE_DB", err);
    }
    let db = state.store.db();
    let dust = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT sprite_dust, portable_extractors, daily_station_claims \
                 FROM player_sprite_dust WHERE account_id = ?1",
                params![account_id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| format!("sprite dust read failed: {e}"))
        })
        .unwrap_or(None);
    let (sprite_dust, portable_extractors, claims_raw) = dust.unwrap_or((0, 1, "{}".to_string()));
    let claims: Value = serde_json::from_str(&claims_raw).unwrap_or(json!({}));
    let rows = db
        .with_read(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT sprite_id, variant, mastered_count, current_level, \
                     is_active_summon, needs_dust_resummon, updated_at \
                     FROM player_sprite_collection WHERE account_id = ?1 \
                     ORDER BY sprite_id ASC, variant ASC",
                )
                .map_err(|e| format!("sprite collection prepare failed: {e}"))?;
            let mapped = stmt
                .query_map(params![account_id], |row| {
                    Ok(json!({
                        "spriteId": row.get::<_, String>(0)?,
                        "variant": row.get::<_, String>(1)?,
                        "masteredCount": row.get::<_, i64>(2)?,
                        "currentLevel": row.get::<_, i64>(3)?,
                        "isActiveSummon": row.get::<_, i64>(4)? != 0,
                        "needsDustResummon": row.get::<_, i64>(5)? != 0,
                        "updatedAt": row.get::<_, String>(6)?,
                    }))
                })
                .map_err(|e| format!("sprite collection query failed: {e}"))?;
            let mut out = Vec::new();
            for row in mapped {
                out.push(row.map_err(|e| format!("sprite collection row failed: {e}"))?);
            }
            Ok(out)
        })
        .unwrap_or_default();
    let catalog_raw = fs::read_to_string(sprites_dir().join("catalog.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .unwrap_or_else(|| json!({"sprites": []}));
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "accountId": account_id,
            "spriteDust": sprite_dust,
            "portableExtractors": portable_extractors,
            "dailyStationClaims": claims,
            "collection": rows,
            "deck": rows,
            "catalog": catalog_raw.get("sprites").cloned().unwrap_or(json!([])),
        })),
    )
        .into_response()
}

pub async fn http_extract(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ExtractSpriteRequest>,
) -> Response {
    let account_id = match clean_id(&req.account_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let sprite_id = match clean_id(&req.sprite_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let variant = if req.variant.trim().is_empty() {
        "Base".to_string()
    } else {
        req.variant.trim().to_string()
    };
    if !(1..=5).contains(&req.match_level) {
        return json_error(
            StatusCode::BAD_REQUEST,
            "INVALID_LEVEL",
            "match_level must be between 1 and 5.",
        );
    }
    if !VALID_METHODS.contains(&req.method.as_str()) {
        return json_error(
            StatusCode::BAD_REQUEST,
            "INVALID_METHOD",
            "Unknown extraction method.",
        );
    }
    let xp_rate = req
        .xp_rate
        .unwrap_or_else(|| {
            state
                .store
                .db()
                .with_read(|conn| {
                    conn.query_row(
                        "SELECT xp_rate FROM server_configs WHERE id = 1",
                        [],
                        |row| row.get::<_, f64>(0),
                    )
                    .optional()
                    .map(|v| v.unwrap_or(1.0))
                    .map_err(|e| e.to_string())
                })
                .unwrap_or(1.0) as f32
        })
        .clamp(0.1, 10.0) as f64;
    let rate = (req.server_xp_rate as f64).clamp(0.1, 10.0) * xp_rate;
    let rarity = catalog_entry(&sprite_id)
        .and_then(|entry| {
            entry
                .get("rarity")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "rare".to_string());
    if let Err(err) = ensure_dust_row(&state, &account_id) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "SPRITE_DB", err);
    }
    let db = state.store.db();
    let existing: Option<(i64, i64)> = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT mastered_count, current_level FROM player_sprite_collection \
                 WHERE account_id = ?1 AND sprite_id = ?2 AND variant = ?3",
                params![account_id, sprite_id, variant],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| format!("sprite read failed: {e}"))
        })
        .unwrap_or(None);
    let was_mastered = existing.is_some_and(|(count, _)| count > 0);
    let duplicate_level5 = req.match_level == 5 && was_mastered;
    let mastered_count = existing.map(|(c, _)| c).unwrap_or(0) + i64::from(req.match_level >= 5);
    let dust_before: i64 = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT sprite_dust FROM player_sprite_dust WHERE account_id = ?1",
                params![account_id],
                |row| row.get(0),
            )
            .optional()
            .map(|v| v.unwrap_or(0))
            .map_err(|e| format!("sprite dust read failed: {e}"))
        })
        .unwrap_or(0);
    let mut dust_awarded: i64 = 0;
    let mut bonus = 0.0;
    if duplicate_level5 {
        bonus = variant_dust_bonus(&rarity, &variant);
        dust_awarded = ((10_000.0 * rate * bonus).round() as i64).max(0);
    }
    let now = Utc::now().to_rfc3339();
    let upd = db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO player_sprite_collection \
             (account_id, sprite_id, variant, mastered_count, current_level, \
              is_active_summon, needs_dust_resummon, updated_at) \
             VALUES (?1, ?2, ?3, ?4, 1, 0, 0, ?5) \
             ON CONFLICT(account_id, sprite_id, variant) DO UPDATE SET \
              mastered_count = excluded.mastered_count, current_level = 1, \
              needs_dust_resummon = 0, updated_at = excluded.updated_at",
            params![account_id, sprite_id, variant, mastered_count, now],
        )
        .map_err(|e| format!("sprite collection write failed: {e}"))?;
        if dust_awarded > 0 {
            tx.execute(
                "UPDATE player_sprite_dust SET sprite_dust = sprite_dust + ?1 \
                 WHERE account_id = ?2",
                params![dust_awarded, account_id],
            )
            .map_err(|e| format!("sprite dust grant failed: {e}"))?;
        }
        Ok(())
    });
    if let Err(err) = upd {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "SPRITE_DB", err);
    }
    let granted = grant_mastery_cosmetics(&state, &account_id, mastered_count).unwrap_or_default();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "accountId": account_id,
            "spriteId": sprite_id,
            "variant": variant,
            "method": req.method,
            "savedToCollection": true,
            "currentLevel": 1,
            "masteredCount": mastered_count,
            "duplicateLevel5": duplicate_level5,
            "dustAwarded": dust_awarded,
            "variantBonusMultiplier": bonus,
            "spriteDust": dust_before + dust_awarded,
            "masteryCosmeticsGranted": granted,
        })),
    )
        .into_response()
}

pub async fn http_summon(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SummonSpriteRequest>,
) -> Response {
    let account_id = match clean_id(&req.account_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let sprite_id = match clean_id(&req.sprite_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let variant = if req.variant.trim().is_empty() {
        "Base".to_string()
    } else {
        req.variant.trim().to_string()
    };
    if let Err(err) = ensure_dust_row(&state, &account_id) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "SPRITE_DB", err);
    }
    let db = state.store.db();
    let rarity = catalog_entry(&sprite_id)
        .and_then(|entry| {
            entry
                .get("rarity")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "rare".to_string());
    let cost = dust_cost_for_summon(&rarity, &variant, req.lost_on_death);
    let owned: Option<i64> = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT 1 FROM player_sprite_collection \
                 WHERE account_id = ?1 AND sprite_id = ?2 AND variant = ?3",
                params![account_id, sprite_id, variant],
                |_| Ok(1i64),
            )
            .optional()
            .map_err(|e| format!("sprite ownership read failed: {e}"))
        })
        .unwrap_or(None);
    if owned.is_none() {
        return json_error(
            StatusCode::BAD_REQUEST,
            "SPRITE_NOT_OWNED",
            "Sprite must be extracted before summoning.",
        );
    }
    let dust_before: i64 = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT sprite_dust FROM player_sprite_dust WHERE account_id = ?1",
                params![account_id],
                |row| row.get(0),
            )
            .optional()
            .map(|v| v.unwrap_or(0))
            .map_err(|e| format!("sprite dust read failed: {e}"))
        })
        .unwrap_or(0);
    if dust_before < cost {
        return json_error(
            StatusCode::BAD_REQUEST,
            "INSUFFICIENT_SPRITE_DUST",
            format!("Summon requires {cost} Sprite Dust."),
        );
    }
    let now = Utc::now().to_rfc3339();
    let result = db.with_tx(|tx| {
        tx.execute(
            "UPDATE player_sprite_dust SET sprite_dust = sprite_dust - ?1 WHERE account_id = ?2",
            params![cost, account_id],
        )
        .map_err(|e| format!("sprite dust deduct failed: {e}"))?;
        tx.execute(
            "UPDATE player_sprite_collection SET is_active_summon = 0 WHERE account_id = ?1",
            params![account_id],
        )
        .map_err(|e| format!("sprite active clear failed: {e}"))?;
        tx.execute(
            "UPDATE player_sprite_collection SET is_active_summon = 1, \
             needs_dust_resummon = 0, updated_at = ?4 \
             WHERE account_id = ?1 AND sprite_id = ?2 AND variant = ?3",
            params![account_id, sprite_id, variant, now],
        )
        .map_err(|e| format!("sprite summon failed: {e}"))?;
        Ok(())
    });
    if let Err(err) = result {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "SPRITE_DB", err);
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "accountId": account_id,
            "spriteId": sprite_id,
            "variant": variant,
            "active": true,
            "lostOnDeath": req.lost_on_death,
            "dustSpent": cost,
            "spriteDust": dust_before - cost,
        })),
    )
        .into_response()
}

pub async fn http_mark_lost(
    State(state): State<Arc<AppState>>,
    Json(req): Json<MarkLostRequest>,
) -> Response {
    let account_id = match clean_id(&req.account_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let db = state.store.db();
    let changed = db
        .with_tx(|tx| {
            let n = match (req.sprite_id.as_deref(), req.variant.as_deref()) {
                (Some(sprite), Some(variant)) => tx.execute(
                    "UPDATE player_sprite_collection SET is_active_summon = 0, \
                     needs_dust_resummon = 1, updated_at = ?4 \
                     WHERE account_id = ?1 AND sprite_id = ?2 AND variant = ?3",
                    params![account_id, sprite, variant, Utc::now().to_rfc3339()],
                ),
                _ => tx.execute(
                    "UPDATE player_sprite_collection SET is_active_summon = 0, \
                     needs_dust_resummon = 1, updated_at = ?2 WHERE account_id = ?1",
                    params![account_id, Utc::now().to_rfc3339()],
                ),
            }
            .map_err(|e| format!("sprite mark-lost failed: {e}"))?;
            Ok(n)
        })
        .unwrap_or(0);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "accountId": account_id,
            "markedLost": changed,
            "requiresDustResummon": changed > 0,
        })),
    )
        .into_response()
}

fn today_utc() -> String {
    let now: DateTime<Utc> = Utc::now();
    format!("{:04}-{:02}-{:02}", now.year(), now.month(), now.day())
}

pub async fn http_service_station(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ServiceStationRequest>,
) -> Response {
    let account_id = match clean_id(&req.account_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let action = req
        .action
        .or(req.service)
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if let Err(err) = ensure_dust_row(&state, &account_id) {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "SPRITE_DB", err);
    }
    let db = state.store.db();
    let (dust_before, extractors, claims_raw): (i64, i64, String) = db
        .with_read(|conn| {
            conn.query_row(
                "SELECT sprite_dust, portable_extractors, daily_station_claims \
                 FROM player_sprite_dust WHERE account_id = ?1",
                params![account_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(|e| format!("sprite station read failed: {e}"))
        })
        .unwrap_or((0, 1, "{}".to_string()));
    let mut claims: HashMap<String, Value> = serde_json::from_str(&claims_raw).unwrap_or_default();
    let today = today_utc();
    let mut spent = 0i64;
    let gained_dust = 0i64;
    let mut extractor_delta = 0i64;
    let mut xp_awarded = 0i64;
    let mut reset_daily = false;

    let mut consume_daily = |key: &str| -> Result<(), Response> {
        if claims.get(key).and_then(Value::as_str) == Some(today.as_str()) {
            return Err(json_error(
                StatusCode::TOO_MANY_REQUESTS,
                "DAILY_CLAIM_USED",
                format!("{key} already used today."),
            ));
        }
        claims.insert(key.to_string(), json!(today));
        Ok(())
    };

    match action.as_str() {
        "xp" | "20k_xp" | "service_xp" => {
            if let Err(resp) = consume_daily("xp_20000") {
                return resp;
            }
            if dust_before < 1000 {
                return json_error(
                    StatusCode::BAD_REQUEST,
                    "INSUFFICIENT_SPRITE_DUST",
                    "Service Station XP requires 1,000 Sprite Dust.",
                );
            }
            spent = 1000;
            xp_awarded = 20_000;
        }
        "portable_extractor" | "extractor" => {
            if let Err(resp) = consume_daily("portable_extractor") {
                return resp;
            }
            if dust_before < 2000 {
                return json_error(
                    StatusCode::BAD_REQUEST,
                    "INSUFFICIENT_SPRITE_DUST",
                    "Portable Extractor requires 2,000 Sprite Dust.",
                );
            }
            spent = 2000;
            extractor_delta = 1;
        }
        "rarity_upgrade" | "upgrade_rarity" | "rarity" => {
            let rarity = req
                .target_rarity
                .unwrap_or_else(|| req.current_rarity.unwrap_or_else(|| "rare".into()));
            let cost = match rarity.to_ascii_lowercase().as_str() {
                "rare" => 250,
                "epic" => 500,
                "legendary" => 1000,
                "mythic" => 2000,
                other => {
                    return json_error(
                        StatusCode::BAD_REQUEST,
                        "INVALID_RARITY",
                        format!("Unknown rarity target '{other}'."),
                    )
                }
            };
            if dust_before < cost {
                return json_error(
                    StatusCode::BAD_REQUEST,
                    "INSUFFICIENT_SPRITE_DUST",
                    format!("Rarity upgrade requires {cost} Sprite Dust."),
                );
            }
            spent = cost;
            if let (Some(sprite), Some(variant)) =
                (req.sprite_id.as_deref(), req.variant.as_deref())
            {
                let _ = db.with_tx(|tx| {
                    tx.execute(
                        "UPDATE player_sprite_collection SET updated_at = ?4 \
                         WHERE account_id = ?1 AND sprite_id = ?2 AND variant = ?3",
                        params![account_id, sprite, variant, Utc::now().to_rfc3339()],
                    )
                    .map_err(|e| e.to_string())?;
                    Ok(())
                });
            }
        }
        "locate" | "locate_sprites" => {
            if dust_before < 100 {
                return json_error(
                    StatusCode::BAD_REQUEST,
                    "INSUFFICIENT_SPRITE_DUST",
                    "Locate Sprites requires 100 Sprite Dust.",
                );
            }
            spent = 100;
        }
        "reset_daily" => {
            reset_daily = true;
        }
        other => {
            return json_error(
                StatusCode::BAD_REQUEST,
                "UNKNOWN_SERVICE",
                format!("Unknown Service Station action '{other}'."),
            )
        }
    }

    let claims_json = if reset_daily {
        "{}".to_string()
    } else {
        serde_json::to_string(&claims).unwrap_or_else(|_| "{}".to_string())
    };
    let new_dust = dust_before - spent + gained_dust;
    let upd = db.with_tx(|tx| {
        tx.execute(
            "UPDATE player_sprite_dust SET sprite_dust = ?1, \
             portable_extractors = ?2, daily_station_claims = ?3 WHERE account_id = ?4",
            params![
                new_dust,
                extractors + extractor_delta,
                claims_json,
                account_id
            ],
        )
        .map_err(|e| format!("sprite station update failed: {e}"))?;
        Ok(())
    });
    if let Err(err) = upd {
        return json_error(StatusCode::INTERNAL_SERVER_ERROR, "SPRITE_DB", err);
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "accountId": account_id,
            "action": action,
            "dustSpent": spent,
            "spriteDust": new_dust,
            "portableExtractors": extractors + extractor_delta,
            "xpAwarded": xp_awarded,
            "dailyStationClaims": if reset_daily { json!({}) } else { json!(claims) },
        })),
    )
        .into_response()
}

pub fn router() -> Router<crate::RouterState> {
    Router::new()
        .route("/api/sprites/verify", get(http_verify))
        .route("/api/sprites/collection/:account_id", get(http_collection))
        .route("/api/sprites/extract", post(http_extract))
        .route("/api/sprites/summon", post(http_summon))
        .route("/api/sprites/mark-lost", post(http_mark_lost))
        .route("/api/sprites/service-station", post(http_service_station))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dust_cost_scales_with_rarity_variant_and_loss() {
        assert_eq!(dust_cost_for_summon("legendary", "Base", false), 0);
        assert_eq!(dust_cost_for_summon("rare", "Base", true), 500);
        assert_eq!(dust_cost_for_summon("epic", "Gold", true), 2500);
        assert_eq!(dust_cost_for_summon("legendary", "Gummy", true), 5000);
        assert_eq!(dust_cost_for_summon("mythic", "Gold", true), 10000);
        assert!(dust_cost_for_summon("mythic", "Gold", true) <= 10_000);
    }

    #[test]
    fn signed_sprite_pack_verifies_and_rejects_bad_key() {
        let dir = FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../assets/sprites");
        let ok = verify_sprite_pack(&dir, "project-r-dev-sprite-signing-key");
        assert!(ok.verified, "{:?}", ok.mismatched);
        assert!(ok.checked_count >= 34);
        assert_eq!(ok.catalog_count, 33);
        let bad = verify_sprite_pack(&dir, "wrong-key");
        assert!(!bad.verified);
        assert!(bad.mismatched.iter().any(|m| m.contains("signature")));
    }

    #[test]
    fn extract_validation_rules_and_catalog_shape() {
        assert_eq!(VALID_METHODS.len(), 4);
        for method in VALID_METHODS {
            assert!(
                method.starts_with("extraction")
                    || method.contains("extract")
                    || method.contains("crate")
                    || method.contains("victory")
            );
        }
        let dir = FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../assets/sprites");
        let raw = fs::read_to_string(dir.join("catalog.json")).expect("catalog.json");
        let value: Value = serde_json::from_str(&raw).expect("valid catalog json");
        let entries = value
            .as_array()
            .or_else(|| value.get("sprites").and_then(Value::as_array))
            .expect("catalog array");
        assert_eq!(entries.len(), 33);
        for entry in entries {
            let id = entry.get("id").and_then(Value::as_str).expect("sprite id");
            assert!(
                entry.get("rarity").and_then(Value::as_str).is_some(),
                "{entry}"
            );
            assert!(
                entry.get("variants").and_then(Value::as_array).is_some(),
                "{entry}"
            );
            assert!(
                dir.join("icons").join(format!("{id}.svg")).is_file(),
                "missing icon for {id}"
            );
        }
    }
}
