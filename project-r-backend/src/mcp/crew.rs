use crate::api_error;
use crate::AppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{Datelike, Utc};
use project_r_shared::McpItem;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

const DEFAULT_CREW_PACK_ID: &str = "AthenaCharacter:CID_Crew_Active";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrewStatus {
    pub active: bool,
    pub months_subscribed: u32,
    pub next_billing_date: String,
    pub active_crew_pack_id: String,
    pub legacy_stage: u32,
}

#[derive(Debug, Clone)]
struct CrewRow {
    active: bool,
    months_subscribed: u32,
    last_claimed_ym: String,
    active_pack_id: String,
}

impl Default for CrewRow {
    fn default() -> Self {
        Self {
            active: true,
            months_subscribed: 0,
            last_claimed_ym: String::new(),
            active_pack_id: DEFAULT_CREW_PACK_ID.to_string(),
        }
    }
}

#[derive(Debug, Clone)]
struct ClaimOutcome {
    status: CrewStatus,
    claimed: bool,
    already_claimed: bool,
    active: bool,
}

fn current_year_month() -> String {
    Utc::now().format("%Y-%m").to_string()
}

fn parse_ym(ym: &str) -> Option<(i32, u32)> {
    let trimmed = ym.trim();
    let (year, month) = trimmed.split_once('-')?;
    if year.len() != 4 || month.len() != 2 {
        return None;
    }
    let year = year.parse::<i32>().ok()?;
    let month = month.parse::<u32>().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    Some((year, month))
}

fn next_billing_date(last_claimed_ym: &str, current_ym: &str) -> String {
    let current = parse_ym(current_ym).unwrap_or_else(|| {
        let now = Utc::now();
        (now.year(), now.month())
    });
    let base = parse_ym(last_claimed_ym)
        .filter(|last| *last >= current)
        .unwrap_or(current);
    let (year, month) = if base.1 >= 12 {
        (base.0 + 1, 1)
    } else {
        (base.0, base.1 + 1)
    };
    format!("{year:04}-{month:02}-01T00:00:00.000Z")
}

fn status_from_row(row: &CrewRow, current_ym: &str) -> CrewStatus {
    CrewStatus {
        active: row.active,
        months_subscribed: row.months_subscribed,
        next_billing_date: next_billing_date(&row.last_claimed_ym, current_ym),
        active_crew_pack_id: if row.active_pack_id.trim().is_empty() {
            DEFAULT_CREW_PACK_ID.to_string()
        } else {
            row.active_pack_id.clone()
        },
        legacy_stage: row.months_subscribed.clamp(1, 6),
    }
}

fn read_crew_row(conn: &Connection, account_id: &str) -> Result<Option<CrewRow>, String> {
    conn.query_row(
        "SELECT active, months_subscribed, last_claimed_ym, active_pack_id \
         FROM crew_subscriptions WHERE account_id = ?1",
        params![account_id],
        |row| {
            let active: i64 = row.get(0)?;
            let months: i64 = row.get(1)?;
            let last_claimed_ym: String = row.get(2)?;
            let active_pack_id: String = row.get(3)?;
            Ok(CrewRow {
                active: active != 0,
                months_subscribed: months.clamp(0, u32::MAX as i64) as u32,
                last_claimed_ym,
                active_pack_id,
            })
        },
    )
    .optional()
    .map_err(|e| format!("SQLite crew subscription read failed: {e}"))
}

fn ensure_crew_row(tx: &Transaction<'_>, account_id: &str) -> Result<CrewRow, String> {
    if let Some(row) = read_crew_row(tx, account_id)? {
        return Ok(row);
    }
    let default = CrewRow::default();
    tx.execute(
        "INSERT OR IGNORE INTO crew_subscriptions \
         (account_id, active, months_subscribed, last_claimed_ym, active_pack_id) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            account_id,
            if default.active { 1i64 } else { 0i64 },
            0i64,
            default.last_claimed_ym,
            default.active_pack_id
        ],
    )
    .map_err(|e| format!("SQLite crew subscription create failed: {e}"))?;
    read_crew_row(tx, account_id)?
        .ok_or_else(|| "SQLite crew subscription row was not created.".to_string())
}

fn claim_for_month(
    tx: &Transaction<'_>,
    account_id: &str,
    current_ym: &str,
) -> Result<ClaimOutcome, String> {
    let row = ensure_crew_row(tx, account_id)?;
    if !row.active {
        return Ok(ClaimOutcome {
            status: status_from_row(&row, current_ym),
            claimed: false,
            already_claimed: false,
            active: false,
        });
    }
    if row.last_claimed_ym == current_ym {
        return Ok(ClaimOutcome {
            status: status_from_row(&row, current_ym),
            claimed: false,
            already_claimed: true,
            active: true,
        });
    }

    let months_subscribed = row.months_subscribed.saturating_add(1);
    tx.execute(
        "UPDATE crew_subscriptions \
         SET months_subscribed = ?1, last_claimed_ym = ?2 \
         WHERE account_id = ?3",
        params![months_subscribed as i64, current_ym, account_id],
    )
    .map_err(|e| format!("SQLite crew subscription update failed: {e}"))?;

    let updated = CrewRow {
        months_subscribed,
        last_claimed_ym: current_ym.to_string(),
        ..row
    };
    Ok(ClaimOutcome {
        status: status_from_row(&updated, current_ym),
        claimed: true,
        already_claimed: false,
        active: true,
    })
}

fn apply_crew_loot(state: &AppState, account_id: &str, loot: &[Value]) -> Result<(), String> {
    state
        .store
        .mutate_account(account_id, |vault| {
            let now = Utc::now();
            let mut vbucks_gain = 0i64;
            let mut athena_changed = false;

            for item in loot {
                let item_type = item
                    .get("itemType")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                if item_type.is_empty() {
                    continue;
                }
                let quantity = item
                    .get("quantity")
                    .and_then(Value::as_i64)
                    .unwrap_or(1)
                    .max(1);
                if item_type == "Currency:MtxComplimentary" {
                    vbucks_gain = vbucks_gain.saturating_add(quantity);
                    continue;
                }
                let Some(athena) = vault.profiles.get_mut("athena") else {
                    continue;
                };
                if item_type.starts_with("Token:") {
                    let entry = athena
                        .items
                        .entry(item_type.to_string())
                        .or_insert_with(|| McpItem {
                            template_id: item_type.to_string(),
                            attributes: json!({
                                "item_seen": true,
                                "purchased_via": "FortniteCrew"
                            }),
                            quantity: 0,
                        });
                    entry.quantity = entry.quantity.saturating_add(quantity);
                    entry.attributes = json!({
                        "item_seen": true,
                        "purchased_via": "FortniteCrew"
                    });
                } else {
                    let attributes = item.get("attributes").cloned().unwrap_or_else(|| {
                        json!({
                            "item_seen": true,
                            "purchased_via": "FortniteCrew"
                        })
                    });
                    athena.items.insert(
                        item_type.to_string(),
                        McpItem {
                            template_id: item_type.to_string(),
                            attributes,
                            quantity,
                        },
                    );
                }
                athena_changed = true;
            }

            if athena_changed {
                if let Some(athena) = vault.profiles.get_mut("athena") {
                    athena.rvn += 1;
                    athena.command_revision += 1;
                    athena.updated = now;
                }
            }

            if vbucks_gain > 0 {
                vault.vbucks = vault.vbucks.saturating_add(vbucks_gain);
                if let Some(common) = vault.profiles.get_mut("common_core") {
                    let entry = common
                        .items
                        .entry("Currency:MtxComplimentary".to_string())
                        .or_insert_with(|| McpItem {
                            template_id: "Currency:MtxComplimentary".to_string(),
                            attributes: json!({
                                "platform": "Shared",
                                "source": "FortniteCrew"
                            }),
                            quantity: 0,
                        });
                    entry.quantity = entry.quantity.saturating_add(vbucks_gain);
                    if let Some(mtx) = common.items.get_mut("Currency:MtxPurchased") {
                        mtx.quantity = vault.vbucks;
                    }
                    common.rvn += 1;
                    common.command_revision += 1;
                    common.updated = now;
                }
            }
            Ok(())
        })
        .map(|_| ())
}

pub fn evaluate_crew_grants(status: &CrewStatus) -> Vec<Value> {
    if !status.active {
        return Vec::new();
    }

    let stage = status.months_subscribed.clamp(1, 6);
    vec![
        json!({
            "itemType": "Currency:MtxComplimentary",
            "itemGuid": "mtx_crew_monthly",
            "quantity": 1000
        }),
        json!({ "itemType": "Token:athena_season_battlepass", "itemGuid": "pass_br", "quantity": 1 }),
        json!({ "itemType": "Token:athena_og_pass", "itemGuid": "pass_og", "quantity": 1 }),
        json!({ "itemType": "Token:sparks_music_pass", "itemGuid": "pass_music", "quantity": 1 }),
        json!({ "itemType": "Token:juno_lego_pass", "itemGuid": "pass_lego", "quantity": 1 }),
        json!({
            "itemType": status.active_crew_pack_id,
            "itemGuid": status.active_crew_pack_id,
            "quantity": 1,
            "attributes": {
                "variants": [{
                    "channel": "Progressive",
                    "active": format!("Stage{stage}"),
                    "owned": (1..=stage).map(|s| format!("Stage{s}")).collect::<Vec<_>>()
                }]
            }
        }),
    ]
}

pub async fn get_crew_subscription_status(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> Response {
    let current_ym = current_year_month();
    let row = match state
        .store
        .db()
        .with_tx(|tx| ensure_crew_row(tx, &account_id))
    {
        Ok(row) => row,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };
    let status = status_from_row(&row, &current_ym);
    let benefits_enabled = status.active;
    (
        StatusCode::OK,
        Json(json!({
            "accountId": account_id,
            "status": if status.active { "ACTIVE" } else { "INACTIVE" },
            "monthsSubscribed": status.months_subscribed,
            "nextBillingDate": status.next_billing_date,
            "activeCrewPackId": status.active_crew_pack_id,
            "lastClaimedYm": row.last_claimed_ym,
            "monthlyClaimed": row.last_claimed_ym == current_ym,
            "benefits": {
                "vbucksMonthly": if benefits_enabled { 1000 } else { 0 },
                "battlePass": benefits_enabled,
                "ogPass": benefits_enabled,
                "musicPass": benefits_enabled,
                "legoPass": benefits_enabled,
                "legacyStage": status.legacy_stage
            }
        })),
    )
        .into_response()
}

pub async fn claim_subscription_rewards(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> Response {
    let current_ym = current_year_month();
    let outcome = match state
        .store
        .db()
        .with_tx(|tx| claim_for_month(tx, &account_id, &current_ym))
    {
        Ok(outcome) => outcome,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    };

    let mut loot = Vec::new();
    if outcome.claimed {
        loot = evaluate_crew_grants(&outcome.status);
        if let Err(err) = apply_crew_loot(&state, &account_id, &loot) {
            tracing::error!("Failed to persist Crew rewards for {account_id}: {err}");
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to persist Crew rewards: {err}"),
            )
            .into_response();
        }
        state
            .xmpp_hub
            .send_profile_refresh(&account_id, "common_core");
        state.xmpp_hub.send_profile_refresh(&account_id, "athena");
        let _ = state
            .xmpp_tx
            .send(crate::xmpp::build_profile_refresh_stanza(
                &account_id,
                "CrewSubscriptionRewards",
            ));
    }

    let notifications = if outcome.claimed {
        vec![json!({
            "type": "SubscriptionRewardsClaimed",
            "primary": true,
            "lootResult": {
                "items": loot
            }
        })]
    } else {
        Vec::new()
    };
    let profile_revision = state
        .store
        .get_account(&account_id)
        .ok()
        .flatten()
        .and_then(|vault| vault.profiles.get("common_core").map(|profile| profile.rvn))
        .unwrap_or(1);

    (
        StatusCode::OK,
        Json(json!({
            "profileRevision": profile_revision,
            "profileId": "common_core",
            "claimed": outcome.claimed,
            "alreadyClaimed": outcome.already_claimed,
            "active": outcome.active,
            "status": if outcome.status.active { "ACTIVE" } else { "INACTIVE" },
            "monthsSubscribed": outcome.status.months_subscribed,
            "nextBillingDate": outcome.status.next_billing_date,
            "legacyStage": outcome.status.legacy_stage,
            "notifications": notifications,
            "serverTime": chrono::Utc::now().to_rfc3339(),
            "responseVersion": 1
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbPool;

    fn temp_pool(tag: &str) -> (DbPool, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "projectr_crew_{tag}_{}_{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let pool = DbPool::open(&dir.join("crew.db")).expect("open pool");
        (pool, dir)
    }

    #[test]
    fn crew_claim_is_idempotent_and_progresses_legacy_stage() {
        let (pool, dir) = temp_pool("claim");
        let first = pool
            .with_tx(|tx| claim_for_month(tx, "acct_crew", "2026-12"))
            .expect("first claim");
        assert!(first.claimed);
        assert!(!first.already_claimed);
        assert_eq!(first.status.months_subscribed, 1);
        assert_eq!(first.status.legacy_stage, 1);
        assert_eq!(first.status.next_billing_date, "2027-01-01T00:00:00.000Z");
        let loot = evaluate_crew_grants(&first.status);
        assert_eq!(loot.len(), 6);
        assert_eq!(loot[0]["itemType"], "Currency:MtxComplimentary");
        assert_eq!(loot[0]["quantity"], 1000);
        assert_eq!(
            loot[5]["attributes"]["variants"][0]["active"],
            json!("Stage1")
        );

        let duplicate = pool
            .with_tx(|tx| claim_for_month(tx, "acct_crew", "2026-12"))
            .expect("duplicate claim");
        assert!(!duplicate.claimed);
        assert!(duplicate.already_claimed);
        assert_eq!(duplicate.status.months_subscribed, 1);
        assert_eq!(duplicate.status.legacy_stage, 1);

        let next = pool
            .with_tx(|tx| claim_for_month(tx, "acct_crew", "2027-01"))
            .expect("next month");
        assert!(next.claimed);
        assert_eq!(next.status.months_subscribed, 2);
        assert_eq!(next.status.legacy_stage, 2);
        let loot = evaluate_crew_grants(&next.status);
        assert_eq!(
            loot[5]["attributes"]["variants"][0]["active"],
            json!("Stage2")
        );

        for month in ["2027-02", "2027-03", "2027-04", "2027-05", "2027-06"] {
            let outcome = pool
                .with_tx(|tx| claim_for_month(tx, "acct_crew", month))
                .expect("claim");
            assert!(outcome.claimed);
        }
        let persisted = pool
            .with_tx(|tx| ensure_crew_row(tx, "acct_crew"))
            .expect("row");
        assert_eq!(persisted.months_subscribed, 7);
        assert_eq!(status_from_row(&persisted, "2027-06").legacy_stage, 6);
        assert_eq!(persisted.last_claimed_ym, "2027-06");

        let raw: (i64, i64, String, String) = pool
            .with_read(|conn| {
                conn.query_row(
                    "SELECT active, months_subscribed, last_claimed_ym, active_pack_id \
                     FROM crew_subscriptions WHERE account_id = ?1",
                    params!["acct_crew"],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .map_err(|e| e.to_string())
            })
            .expect("raw row");
        assert_eq!(raw.0, 1);
        assert_eq!(raw.1, 7);
        assert_eq!(raw.2, "2027-06");
        assert_eq!(raw.3, DEFAULT_CREW_PACK_ID);

        drop(pool);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inactive_crew_subscription_does_not_claim_or_grant() {
        let (pool, dir) = temp_pool("inactive");
        pool.with_tx(|tx| {
            tx.execute(
                "INSERT INTO crew_subscriptions \
                 (account_id, active, months_subscribed, last_claimed_ym, active_pack_id) \
                 VALUES ('acct_off', 0, 2, '2026-11', ?1)",
                params![DEFAULT_CREW_PACK_ID],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        })
        .expect("seed inactive");
        let outcome = pool
            .with_tx(|tx| claim_for_month(tx, "acct_off", "2026-12"))
            .expect("claim inactive");
        assert!(!outcome.claimed);
        assert!(!outcome.active);
        assert!(!outcome.already_claimed);
        assert!(evaluate_crew_grants(&outcome.status).is_empty());
        drop(pool);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
