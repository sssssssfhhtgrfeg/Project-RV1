//! Live map event catalog and triggers (`!event <name>` / admin API).
//! The C++ game server mirrors this catalog in `events.cpp` and applies the
//! gameplay modifiers across builds.

use crate::registry::KvTable;
use crate::{api_error, matches, AppState};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LiveEventDef {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub min_version: String,
    pub max_version: String,
    pub modifier: String,
    pub description: String,
}

/// (id, display name, kind, min build, max build, modifier)
const EVENT_TABLE: &[(&str, &str, &str, &str, &str, &str)] = &[
    (
        "storm_surge",
        "Storm Surge",
        "ltm",
        "OT1",
        "44.10+",
        "storm_surge",
    ),
    (
        "supply_drop",
        "Supply Drop",
        "ltm",
        "OT1",
        "44.10+",
        "supply_drop",
    ),
    (
        "meteor_shower",
        "Meteor Shower",
        "ltm",
        "OT5",
        "44.10+",
        "meteor_shower",
    ),
    (
        "gold_rush",
        "Gold Rush",
        "ltm",
        "OT1",
        "44.10+",
        "gold_rush",
    ),
    (
        "zero_point",
        "Zero Point",
        "live",
        "13.00",
        "44.10+",
        "low_gravity",
    ),
    (
        "doomsday",
        "Doomsday Device",
        "live",
        "12.00",
        "44.10+",
        "storm_surge",
    ),
    (
        "galactus",
        "Galactus Event",
        "live",
        "14.00",
        "44.10+",
        "low_gravity",
    ),
    (
        "travis_scott",
        "Astronomical",
        "live",
        "12.50",
        "44.10+",
        "low_gravity",
    ),
    (
        "rift_tour",
        "Rift Tour",
        "live",
        "17.40",
        "44.10+",
        "sky_fire",
    ),
    (
        "collision",
        "Collision",
        "live",
        "20.40",
        "44.10+",
        "meteor_shower",
    ),
    ("fracture", "Fracture", "live", "22.30", "44.10+", "the_end"),
    ("the_end", "The End", "live", "OT11", "14.10", "the_end"),
    (
        "butter_barn",
        "Butter Barn Live",
        "live",
        "OT1",
        "44.10+",
        "supply_drop",
    ),
    (
        "device",
        "The Device",
        "live",
        "12.00",
        "44.10+",
        "storm_surge",
    ),
    (
        "sky_fire", "Sky Fire", "live", "19.00", "44.10+", "sky_fire",
    ),
    (
        "ice_storm",
        "Ice Storm",
        "ltm",
        "7.20",
        "44.10+",
        "ice_storm",
    ),
    (
        "kamehameha",
        "Kamehameha",
        "live",
        "21.40",
        "44.10+",
        "gold_rush",
    ),
    (
        "star_wars",
        "Star Wars Awakening",
        "live",
        "OT1",
        "44.10+",
        "supply_drop",
    ),
];

pub fn catalog() -> Vec<LiveEventDef> {
    EVENT_TABLE
        .iter()
        .map(|(id, name, kind, min, max, modifier)| LiveEventDef {
            id: (*id).to_string(),
            name: (*name).to_string(),
            kind: (*kind).to_string(),
            min_version: (*min).to_string(),
            max_version: (*max).to_string(),
            modifier: (*modifier).to_string(),
            description: format!(
                "{name}: triggers the {modifier} gameplay modifier and its reflected world actors."
            ),
        })
        .collect()
}

/// Normalize an event id or display name (`"Rift Tour"` → `rift_tour`).
pub fn normalize_event(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>()
        .split('_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

pub fn find_event(raw: &str) -> Option<LiveEventDef> {
    let wanted = normalize_event(raw);
    catalog()
        .into_iter()
        .find(|def| def.id == wanted || normalize_event(&def.name) == wanted)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveEvent {
    pub scope: String,
    pub event_id: String,
    pub name: String,
    pub modifier: String,
    pub triggered_by: String,
    pub triggered_at: String,
}

fn load_active(state: &AppState) -> BTreeMap<String, ActiveEvent> {
    state
        .registry
        .kv_get(KvTable::RuntimeMeta, "active_events")
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_active(state: &AppState, active: &BTreeMap<String, ActiveEvent>) -> Result<(), String> {
    let raw = serde_json::to_string(active).map_err(|e| e.to_string())?;
    state
        .registry
        .kv_put(KvTable::RuntimeMeta, "active_events", &raw)
}

/// Trigger a live event globally or on one custom match key.
pub fn trigger_event(
    state: &AppState,
    key: Option<&str>,
    raw_event: &str,
    triggered_by: &str,
) -> Result<ActiveEvent, String> {
    let def = find_event(raw_event).ok_or_else(|| {
        format!(
            "Unknown live event '{raw_event}'. Use one of: {}",
            catalog()
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })?;
    let scope = key
        .map(|k| matches::normalize_key(k).unwrap_or_else(|_| k.trim().to_ascii_uppercase()))
        .filter(|k| !k.is_empty())
        .unwrap_or_else(|| "GLOBAL".to_string());
    let event = ActiveEvent {
        scope: scope.clone(),
        event_id: def.id.clone(),
        name: def.name.clone(),
        modifier: def.modifier.clone(),
        triggered_by: triggered_by.to_string(),
        triggered_at: Utc::now().to_rfc3339(),
    };
    let mut active = load_active(state);
    active.insert(scope.clone(), event.clone());
    save_active(state, &active)?;
    if scope != "GLOBAL" {
        let _ = matches::set_active_event(state, &scope, &def.id);
    }
    Ok(event)
}

/// Clear a live event (or all events when `key` is `GLOBAL`).
pub fn clear_event(state: &AppState, key: &str) -> Result<bool, String> {
    let scope = key.trim().to_ascii_uppercase();
    let mut active = load_active(state);
    let removed = if scope == "GLOBAL" || scope == "ALL" {
        let had = !active.is_empty();
        active.clear();
        had
    } else {
        active.remove(&scope).is_some()
    };
    save_active(state, &active)?;
    if scope != "GLOBAL" && scope != "ALL" {
        let _ = matches::set_active_event(state, &scope, "");
    }
    Ok(removed)
}

pub fn snapshot(state: &AppState) -> Value {
    let active = load_active(state);
    json!({
        "catalog": catalog(),
        "active": active.values().cloned().collect::<Vec<_>>(),
    })
}

/// `GET /api/projectr/events`
pub async fn get_events(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(snapshot(&state))
}

/// `POST /api/projectr/events/trigger` — admin only.
/// Body: `{ "event": "rift_tour", "key": "SCRIMS1" }` (key optional → GLOBAL).
pub async fn post_event_trigger(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let event = payload.get("event").and_then(|v| v.as_str()).unwrap_or("");
    if event.trim().is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "event is required.").into_response();
    }
    let key = payload
        .get("key")
        .and_then(|v| v.as_str())
        .filter(|k| !k.trim().is_empty());
    match trigger_event(&state, key, event, "admin") {
        Ok(active) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "active": active, "events": snapshot(&state) })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::BAD_REQUEST, err).into_response(),
    }
}

/// `POST /api/projectr/events/clear` — admin only.
pub async fn post_event_clear(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    if !state.shield.is_admin(&headers, None) {
        return api_error(StatusCode::UNAUTHORIZED, "Admin bearer token required.").into_response();
    }
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let key = payload.get("key").and_then(|v| v.as_str()).unwrap_or("ALL");
    match clear_event(&state, key) {
        Ok(removed) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "removed": removed, "events": snapshot(&state) })),
        )
            .into_response(),
        Err(err) => api_error(StatusCode::INTERNAL_SERVER_ERROR, err).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_live_and_ltm_events_with_unique_ids() {
        let events = catalog();
        assert!(events.len() >= 16);
        let mut ids: Vec<&str> = events.iter().map(|e| e.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), events.len());
        for expected in [
            "storm_surge",
            "zero_point",
            "galactus",
            "rift_tour",
            "fracture",
            "the_end",
            "sky_fire",
            "ice_storm",
        ] {
            assert!(find_event(expected).is_some(), "missing {expected}");
        }
    }

    #[test]
    fn names_normalize_to_ids() {
        assert_eq!(normalize_event("Rift Tour"), "rift_tour");
        assert_eq!(normalize_event("  storm-surge "), "storm_surge");
        assert_eq!(find_event("The End").unwrap().id, "the_end");
        assert_eq!(find_event("Astronomical").unwrap().id, "travis_scott");
        assert!(find_event("not_a_real_event").is_none());
    }
}
