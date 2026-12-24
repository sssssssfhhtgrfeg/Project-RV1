//! Winterfest Cabin and tournament endpoints.
//!
//! The cabin is a 14-day present calendar persisted per account in the general
//! backend state table (no vault mutation, so offline and online progression
//! stay strictly separated). Tournaments expose read-only event definitions,
//! registration, and leaderboards that work on every supported era.

use crate::{api_error, AppState};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::{Datelike, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

fn valid_account(account_id: &str) -> bool {
    !account_id.is_empty()
        && account_id.len() <= 64
        && account_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

/// 14 days of Winterfest Cabin presents. A present is a cosmetic preview plus
/// optional template grant data; claiming records it in the cabin ledger.
fn presents() -> Vec<Value> {
    let items: [(&str, &str, &str, &str); 14] = [
        (
            "day-01",
            "Snowflake Spray",
            "Rare",
            "AthenaSpray:SPRAY_Winterfest_Snowflake",
        ),
        (
            "day-02",
            "Yule Log Music Pack",
            "Epic",
            "AthenaMusicPack:MusicPack_Winterfest_YuleLog",
        ),
        (
            "day-03",
            "Frosty Wrap",
            "Rare",
            "AthenaItemWrap:Wrap_Winterfest_Frosty",
        ),
        (
            "day-04",
            "Cabin Contrail",
            "Rare",
            "AthenaSkyDiveContrail:Contrail_Winterfest_Cabin",
        ),
        (
            "day-05",
            "Gingerbread Emoji",
            "Uncommon",
            "AthenaEmoji:Emoji_Winterfest_Gingerbread",
        ),
        (
            "day-06",
            "Snowball Toy",
            "Rare",
            "AthenaToy:Toy_Winterfest_Snowball",
        ),
        (
            "day-07",
            "Winterfest Loading Screen",
            "Uncommon",
            "AthenaLoadingScreen:LoadingScreen_Winterfest_Cabin",
        ),
        (
            "day-08",
            "Candy Cane Pickaxe",
            "Epic",
            "AthenaPickaxe:Pickaxe_ID_Winterfest_CandyCane",
        ),
        (
            "day-09",
            "Sleigh Bell Glider",
            "Epic",
            "AthenaGlider:Glider_ID_Winterfest_SleighBell",
        ),
        (
            "day-10",
            "Elf Outfit",
            "Epic",
            "AthenaCharacter:CID_Winterfest_Elf",
        ),
        (
            "day-11",
            "Reindeer Back Bling",
            "Epic",
            "AthenaBackpack:BID_Winterfest_Reindeer",
        ),
        (
            "day-12",
            "Fireplace Emote",
            "Epic",
            "AthenaDance:EID_Winterfest_Fireplace",
        ),
        (
            "day-13",
            "Lantern Kicks",
            "Epic",
            "CosmeticShoes:Shoes_Winterfest_Lantern",
        ),
        (
            "day-14",
            "Ugly Sweater Outfit",
            "Legendary",
            "AthenaCharacter:CID_Winterfest_UglySweater",
        ),
    ];
    items
        .into_iter()
        .enumerate()
        .map(|(idx, (id, name, rarity, template_id))| {
            json!({
                "day": idx + 1,
                "presentId": id,
                "name": name,
                "rarity": rarity,
                "templateId": template_id,
                "iconUrl": Value::Null,
            })
        })
        .collect()
}

/// The calendar opens all 14 days during December; outside December the whole
/// cabin is available for offline preservation.
fn unlocked_day() -> u32 {
    let now = Utc::now();
    if now.month() == 12 {
        now.day().clamp(1, 14)
    } else {
        14
    }
}

fn claimed_key(account_id: &str) -> String {
    format!("winterfest:{account_id}")
}

fn cabin_payload(state: &AppState, account_id: &str) -> Value {
    let claimed = state
        .store
        .state_get(&claimed_key(account_id))
        .ok()
        .flatten()
        .and_then(|v| v.get("claimedDays").and_then(|d| d.as_array()).cloned())
        .unwrap_or_default();
    let claimed_days: Vec<u32> = claimed
        .iter()
        .filter_map(|v| v.as_u64().map(|n| n as u32))
        .collect();
    let unlocked = unlocked_day();
    let all = presents();
    let days: Vec<Value> = all
        .iter()
        .map(|present| {
            let day = present.get("day").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            json!({
                "day": day,
                "presentId": present.get("presentId"),
                "name": present.get("name"),
                "rarity": present.get("rarity"),
                "templateId": present.get("templateId"),
                "unlocked": day <= unlocked,
                "claimed": claimed_days.contains(&day),
            })
        })
        .collect();
    let next_unlock_seconds = if unlocked < 14 {
        let now = Utc::now();
        let next_day = now.date_naive().succ_opt();
        next_day
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .map(|dt| (dt.and_utc() - now).num_seconds().max(0))
            .unwrap_or(0)
    } else {
        0
    };
    json!({
        "ok": true,
        "accountId": account_id,
        "event": "Winterfest Cabin",
        "season": "Winterfest 2026",
        "unlockedDay": unlocked,
        "totalDays": 14,
        "claimedDays": claimed_days,
        "claimedCount": claimed_days.len(),
        "days": days,
        "nextUnlockSeconds": next_unlock_seconds,
        "offlineAndOnlineSafe": true,
    })
}

/// `GET /api/projectr/winterfest/cabin/:account_id`
pub async fn get_cabin(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if !valid_account(&account_id) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid accountId.").into_response();
    }
    (StatusCode::OK, Json(cabin_payload(&state, &account_id))).into_response()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimRequest {
    #[serde(default, alias = "account_id")]
    pub account_id: Option<String>,
    #[serde(default)]
    pub day: Option<u32>,
    #[serde(default)]
    pub present_id: Option<String>,
}

/// `POST /api/projectr/winterfest/claim`
/// Claims one present for an account. Records the claim in the Winterfest
/// ledger and returns the reward preview; it does not mutate the online vault.
pub async fn claim_present(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ClaimRequest>,
) -> impl IntoResponse {
    let account_id = req
        .account_id
        .unwrap_or_else(|| "ProjectR_OfflineUser".to_string());
    if !valid_account(&account_id) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid accountId.").into_response();
    }
    let unlocked = unlocked_day();
    let present = if let Some(day) = req.day {
        presents()
            .into_iter()
            .find(|p| p.get("day").and_then(|v| v.as_u64()) == Some(day as u64))
    } else if let Some(id) = req
        .present_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        presents()
            .into_iter()
            .find(|p| p.get("presentId").and_then(|v| v.as_str()) == Some(id))
    } else {
        None
    };
    let Some(present) = present else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Provide a valid day (1-14) or presentId.",
        )
        .into_response();
    };
    let day = present.get("day").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    if day > unlocked {
        return api_error(
            StatusCode::FORBIDDEN,
            format!("Present day {day} is still locked. Unlocked day: {unlocked}."),
        )
        .into_response();
    }
    let key = claimed_key(&account_id);
    let mut already_claimed = false;
    let stored = match state.store.state_update(&key, |existing| {
        let existing = existing.unwrap_or_else(|| json!({}));
        let mut claimed: Vec<u32> = existing
            .get("claimedDays")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_u64().map(|n| n as u32))
                    .collect()
            })
            .unwrap_or_default();
        if claimed.contains(&day) {
            already_claimed = true;
            return Ok(existing);
        }
        claimed.push(day);
        claimed.sort_unstable();
        Ok(json!({
            "accountId": account_id,
            "claimedDays": claimed,
            "updatedAt": Utc::now().to_rfc3339(),
        }))
    }) {
        Ok(value) => value,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    if already_claimed {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "ok": false,
                "error": format!("Winterfest present day {day} is already claimed."),
                "accountId": account_id,
                "day": day,
            })),
        )
            .into_response();
    }
    let claimed: Vec<u32> = stored
        .get("claimedDays")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_u64().map(|n| n as u32))
                .collect()
        })
        .unwrap_or_default();
    let mut payload = json!({
        "ok": true,
        "accountId": account_id,
        "claimed": present,
        "claimedDays": claimed,
        "cabin": cabin_payload(&state, &account_id),
    });
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("claimedDay".to_string(), json!(day));
    }
    (StatusCode::OK, Json(payload)).into_response()
}

fn tournament_defs() -> Vec<Value> {
    vec![
        json!({
            "id": "winterfest-solo-cup",
            "name": "Winterfest Solo Cup",
            "mode": "Battle Royale (Solo)",
            "playlist": "Playlist_DefaultSolo",
            "region": "All regions",
            "minVersion": "OT1",
            "maxVersion": "44.10+",
            "startAt": "2026-12-20T18:00:00Z",
            "endAt": "2027-01-03T18:00:00Z",
            "prizePool": "Project R Winterfest Trophy + 2,000 V-Bucks",
            "status": "live",
            "points": { "victoryRoyale": 10, "top5": 5, "elimination": 1 },
        }),
        json!({
            "id": "winterfest-zero-build-duo",
            "name": "Zero Build Duos Open",
            "mode": "Zero Build (Duos)",
            "playlist": "Playlist_NoBuildBR_Duo",
            "region": "All regions",
            "minVersion": "20.00",
            "maxVersion": "44.10+",
            "startAt": "2026-12-27T18:00:00Z",
            "endAt": "2027-01-10T18:00:00Z",
            "prizePool": "Winterfest Banner + 1,500 V-Bucks",
            "status": "upcoming",
            "points": { "victoryRoyale": 12, "top5": 4, "elimination": 1 },
        }),
        json!({
            "id": "creative-1v1-ladder",
            "name": "1v1 Creative Ladder",
            "mode": "Creative 1v1",
            "playlist": "Playlist_PlaygroundV2",
            "region": "All regions",
            "minVersion": "7.00",
            "maxVersion": "44.10+",
            "startAt": "2026-12-01T00:00:00Z",
            "endAt": "2027-02-01T00:00:00Z",
            "prizePool": "Ladder Crown + 1,000 V-Bucks",
            "status": "live",
            "points": { "matchWin": 3, "roundWin": 1 },
        }),
        json!({
            "id": "stw-endurance-challenge",
            "name": "Save the World Endurance Challenge",
            "mode": "Save the World",
            "playlist": "Playlist_Campaign_TwinePeaks",
            "region": "All regions",
            "minVersion": "OT1",
            "maxVersion": "44.10+",
            "startAt": "2026-12-15T00:00:00Z",
            "endAt": "2027-01-15T00:00:00Z",
            "prizePool": "Endurance Frame + 1,500 V-Bucks",
            "status": "live",
            "points": { "wave": 1, "missionComplete": 5 },
        }),
    ]
}

fn registrations_key(tournament_id: &str) -> String {
    format!("tournament:{tournament_id}:registration:")
}

/// `GET /api/projectr/tournaments`
pub async fn list_tournaments(
    State(state): State<Arc<AppState>>,
    Query(query): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let status_filter = query.get("status").map(|s| s.trim().to_ascii_lowercase());
    let mut tournaments = tournament_defs();
    for t in tournaments.iter_mut() {
        let id = t
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let regs = state
            .store
            .state_list_prefix(&format!("tournament:{id}:registration:"))
            .unwrap_or_default()
            .len();
        if let Some(obj) = t.as_object_mut() {
            obj.insert("registeredPlayers".to_string(), json!(regs));
        }
    }
    if let Some(filter) = status_filter.filter(|s| !s.is_empty() && s != "all") {
        tournaments.retain(|t| {
            t.get("status")
                .and_then(|v| v.as_str())
                .map(|s| s.eq_ignore_ascii_case(&filter))
                .unwrap_or(false)
        });
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "count": tournaments.len(),
            "tournaments": tournaments,
            "serverTime": Utc::now().to_rfc3339(),
        })),
    )
        .into_response()
}

fn leaderboard_seed(tournament_id: &str) -> Vec<Value> {
    let rows: [(&str, &str, u32, u32, &str); 5] = [
        ("ProjectR_Champion", "pc", 2, 18, "gold"),
        ("CabinRaider", "ps5", 1, 15, "silver"),
        ("ZeroBuildAce", "xbox_series", 1, 14, "bronze"),
        ("BlizzardBuilder", "switch", 0, 11, "top5"),
        ("SnowballSniper", "android", 0, 9, "top5"),
    ];
    rows.iter()
        .enumerate()
        .map(|(i, (name, platform, wins, points, tier))| {
            json!({
                "rank": i + 1,
                "accountId": name,
                "platform": platform,
                "wins": wins,
                "points": points,
                "tier": tier,
                "tournamentId": tournament_id,
            })
        })
        .collect()
}

/// `GET /api/projectr/tournaments/:id`
pub async fn get_tournament(
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let Some(mut tournament) = tournament_defs()
        .into_iter()
        .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(id.as_str()))
    else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("Tournament {id} was not found."),
        )
        .into_response();
    };
    let mut leaderboard = leaderboard_seed(&id);
    if let Ok(rows) = state
        .store
        .state_list_prefix(&format!("tournament:{id}:score:"))
    {
        for (_, value) in rows {
            if let Some(account_id) = value.get("accountId").and_then(|v| v.as_str()) {
                if let Some(existing) = leaderboard
                    .iter_mut()
                    .find(|r| r.get("accountId").and_then(|v| v.as_str()) == Some(account_id))
                {
                    let new_points = value.get("points").and_then(|v| v.as_u64()).unwrap_or(0);
                    let old_points = existing.get("points").and_then(|v| v.as_u64()).unwrap_or(0);
                    if new_points > old_points {
                        *existing = json!({
                            "rank": 0,
                            "accountId": account_id,
                            "platform": value.get("platform").cloned().unwrap_or(json!("pc")),
                            "wins": value.get("wins").and_then(|v| v.as_u64()).unwrap_or(0),
                            "points": new_points,
                            "tier": "contender",
                            "tournamentId": id,
                        });
                    }
                } else {
                    leaderboard.push(json!({
                        "rank": 0,
                        "accountId": account_id,
                        "platform": value.get("platform").cloned().unwrap_or(json!("pc")),
                        "wins": value.get("wins").and_then(|v| v.as_u64()).unwrap_or(0),
                        "points": value.get("points").and_then(|v| v.as_u64()).unwrap_or(0),
                        "tier": "contender",
                        "tournamentId": id,
                    }));
                }
            }
        }
        leaderboard.sort_by(|a, b| {
            let ap = a.get("points").and_then(|v| v.as_u64()).unwrap_or(0);
            let bp = b.get("points").and_then(|v| v.as_u64()).unwrap_or(0);
            bp.cmp(&ap)
        });
        for (i, row) in leaderboard.iter_mut().enumerate() {
            if let Some(obj) = row.as_object_mut() {
                obj.insert("rank".to_string(), json!(i + 1));
            }
        }
    }
    let registrations = state
        .store
        .state_list_prefix(&registrations_key(&id))
        .unwrap_or_default()
        .into_iter()
        .map(|(_, v)| v)
        .collect::<Vec<_>>();
    if let Some(obj) = tournament.as_object_mut() {
        obj.insert("leaderboard".to_string(), json!(leaderboard));
        obj.insert("registrations".to_string(), json!(registrations));
        obj.insert("registeredPlayers".to_string(), json!(registrations.len()));
    }
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "tournament": tournament })),
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterRequest {
    #[serde(default, alias = "account_id")]
    pub account_id: Option<String>,
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub team_name: Option<String>,
}

/// `POST /api/projectr/tournaments/:id/register`
pub async fn register_tournament(
    Path(id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(req): Json<RegisterRequest>,
) -> impl IntoResponse {
    if !tournament_defs()
        .iter()
        .any(|t| t.get("id").and_then(|v| v.as_str()) == Some(id.as_str()))
    {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("Tournament {id} was not found."),
        )
        .into_response();
    }
    let account_id = req
        .account_id
        .unwrap_or_else(|| "ProjectR_OfflineUser".to_string());
    if !valid_account(&account_id) {
        return api_error(StatusCode::BAD_REQUEST, "Invalid accountId.").into_response();
    }
    let platform = req
        .platform
        .unwrap_or_else(|| "pc".to_string())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(24)
        .collect::<String>()
        .to_ascii_lowercase();
    let key = format!("tournament:{id}:registration:{account_id}");
    let entry = json!({
        "tournamentId": id,
        "accountId": account_id,
        "platform": platform,
        "teamName": req.team_name.unwrap_or_default().chars().take(48).collect::<String>(),
        "registeredAt": Utc::now().to_rfc3339(),
        "status": "registered",
    });
    if let Err(e) = state.store.state_put(&key, &entry) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "registration": entry,
            "registrationsKey": registrations_key(&id),
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winterfest_has_fourteen_unique_presents() {
        let list = presents();
        assert_eq!(list.len(), 14);
        let mut ids: Vec<&str> = list
            .iter()
            .filter_map(|p| p.get("presentId").and_then(|v| v.as_str()))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 14);
    }

    #[test]
    fn tournament_ids_are_unique() {
        let defs = tournament_defs();
        let mut ids: Vec<&str> = defs
            .iter()
            .filter_map(|t| t.get("id").and_then(|v| v.as_str()))
            .collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total);
    }
}
