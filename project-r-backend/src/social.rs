//! Friends, presence, Party V1/V2 service, and XMPP notifications backed by redb.
//!
//! Party state changes are broadcast to connected XMPP clients as
//! `com.epicgames.social.party.notification.v0.*` stanzas so lobby members see
//! loadout, emote, ready, squad, and playlist changes in real time.

use crate::registry::KvTable;
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

// ---------------------------------------------------------------------------
// XMPP helpers
// ---------------------------------------------------------------------------

/// XML-escape text that goes into a stanza body.
pub fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Build a chat-style XMPP message that carries an Epic social JSON payload.
pub fn build_xmpp_notification(kind: &str, account_id: &str, payload: Value) -> String {
    let body = json!({
        "type": format!("com.epicgames.social.party.notification.v0.{kind}"),
        "payload": payload,
        "timestamp": Utc::now().to_rfc3339(),
    });
    let escaped = xml_escape(&body.to_string());
    format!(
        "<message from=\"xmpp-admin@projectr.local\" to=\"{}@projectr.local\" type=\"chat\"><body>{}</body></message>",
        xml_escape(account_id),
        escaped
    )
}

/// Build a social friends notification stanza.
pub fn build_friend_notification(kind: &str, account_id: &str, payload: Value) -> String {
    let body = json!({
        "type": format!("com.epicgames.social.friends.notification.v0.{kind}"),
        "payload": payload,
        "timestamp": Utc::now().to_rfc3339(),
    });
    let escaped = xml_escape(&body.to_string());
    format!(
        "<message from=\"xmpp-admin@projectr.local\" to=\"{}@projectr.local\" type=\"chat\"><body>{}</body></message>",
        xml_escape(account_id),
        escaped
    )
}

/// Broadcast a notification to every connected XMPP client.
pub fn broadcast_notification(state: &AppState, stanza: String) {
    let _ = state.xmpp_tx.send(stanza);
}

// ---------------------------------------------------------------------------
// Friends and presence
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FriendLink {
    pub account_id: String,
    #[serde(default)]
    pub alias: String,
    #[serde(default)]
    pub direction: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub last_seen: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FriendsState {
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub friends: Vec<FriendLink>,
    #[serde(default)]
    pub incoming: Vec<FriendLink>,
    #[serde(default)]
    pub outgoing: Vec<FriendLink>,
    #[serde(default)]
    pub recent: Vec<FriendLink>,
    #[serde(default)]
    pub blocklist: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PresenceEntry {
    pub account_id: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub playlist_id: String,
    #[serde(default)]
    pub party_id: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub updated_at: String,
}

pub struct SocialService {
    pub presence: DashMap<String, PresenceEntry>,
}

impl SocialService {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            presence: DashMap::new(),
        })
    }
}

fn load_friends(state: &AppState, account_id: &str) -> FriendsState {
    if let Ok(Some(raw)) = state.registry.kv_get(KvTable::Friends, account_id) {
        if let Ok(mut parsed) = serde_json::from_str::<FriendsState>(&raw) {
            parsed.account_id = account_id.to_string();
            return parsed;
        }
    }
    FriendsState {
        account_id: account_id.to_string(),
        ..Default::default()
    }
}

fn save_friends(state: &AppState, friends: &FriendsState) -> Result<(), String> {
    let raw = serde_json::to_string(friends)
        .map_err(|e| format!("Failed to serialize friends state: {e}"))?;
    state
        .registry
        .kv_put(KvTable::Friends, &friends.account_id, &raw)
}

fn add_link(list: &mut Vec<FriendLink>, account_id: &str) {
    if list
        .iter()
        .any(|f| f.account_id.eq_ignore_ascii_case(account_id))
    {
        return;
    }
    list.push(FriendLink {
        account_id: account_id.to_string(),
        alias: String::new(),
        direction: "accepted".to_string(),
        created_at: Utc::now().to_rfc3339(),
        favorite: false,
        last_seen: None,
    });
}

fn remove_link(list: &mut Vec<FriendLink>, account_id: &str) {
    list.retain(|f| !f.account_id.eq_ignore_ascii_case(account_id));
}

/// Resolve the SQLite-backed custom display name for an account without
/// creating a new vault. Legacy bracket tags are removed so every surface sees
/// the same clean name.
pub fn display_name_for(state: &AppState, account_id: &str) -> String {
    if let Ok(Some(link)) = state.store.discord_get_by_account_id(account_id) {
        if !link.display_name.trim().is_empty() {
            return crate::discord_auth::sanitize_display_name(&link.display_name, account_id);
        }
    }
    let raw = state
        .store
        .get_account(account_id)
        .ok()
        .flatten()
        .map(|vault| vault.display_name)
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| account_id.to_string());
    crate::discord_auth::sanitize_display_name(&raw, account_id)
}

fn friend_entry_view(state: &AppState, link: &FriendLink) -> Value {
    let presence = state.social.presence.get(&link.account_id);
    let online = presence.is_some();
    json!({
        "accountId": link.account_id,
        "alias": link.alias,
        "displayName": display_name_for(state, &link.account_id),
        "direction": "OUTGOING",
        "status": link.direction,
        "created": link.created_at,
        "favorite": link.favorite,
        "online": online,
        "presence": presence.as_ref().map(|p| json!({
            "status": p.status,
            "playlistId": p.playlist_id,
            "partyId": p.party_id,
            "region": p.region,
        })),
        "lastSeen": link.last_seen,
    })
}

/// `GET /friends/api/v1/:account_id/summary`
pub async fn friends_summary(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let fs = load_friends(&state, &account_id);
    let friends: Vec<Value> = fs
        .friends
        .iter()
        .map(|f| friend_entry_view(&state, f))
        .collect();
    let incoming: Vec<Value> = fs
        .incoming
        .iter()
        .map(|f| friend_entry_view(&state, f))
        .collect();
    let outgoing: Vec<Value> = fs
        .outgoing
        .iter()
        .map(|f| friend_entry_view(&state, f))
        .collect();
    Json(json!({
        "friends": friends,
        "incoming": incoming,
        "outgoing": outgoing,
        "suggested": [],
        "blocklist": fs.blocklist,
        "settings": { "acceptInvites": "public" },
    }))
}

/// `GET /friends/api/public/friends/:account_id`
pub async fn friends_list(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let fs = load_friends(&state, &account_id);
    Json(json!(fs
        .friends
        .iter()
        .map(|f| json!({
            "accountId": f.account_id,
            "alias": f.alias,
            "displayName": display_name_for(&state, &f.account_id),
            "created": f.created_at,
            "favorite": f.favorite,
            "direction": "OUTGOING",
        }))
        .collect::<Vec<_>>()))
}

/// `GET /friends/api/public/blocklist/:account_id`
pub async fn friends_blocklist(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let fs = load_friends(&state, &account_id);
    Json(json!({ "blockedAccountIds": fs.blocklist }))
}

/// `GET /friends/api/public/list/fortnite/:account_id/recentPlayers`
pub async fn friends_recent(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let fs = load_friends(&state, &account_id);
    Json(json!(fs
        .recent
        .iter()
        .map(|f| json!({ "accountId": f.account_id, "displayName": display_name_for(&state, &f.account_id), "lastSeen": f.last_seen }))
        .collect::<Vec<_>>()))
}

/// `POST /friends/api/v1/:account_id/friends/:friend_id` — add (auto-accept locally).
pub async fn friends_add(
    Path((account_id, friend_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    if account_id.eq_ignore_ascii_case(&friend_id) {
        return api_error(
            StatusCode::BAD_REQUEST,
            "You cannot add yourself as a friend.",
        )
        .into_response();
    }
    let mut mine = load_friends(&state, &account_id);
    mine.blocklist
        .retain(|b| !b.eq_ignore_ascii_case(&friend_id));
    mine.incoming
        .retain(|f| !f.account_id.eq_ignore_ascii_case(&friend_id));
    mine.outgoing
        .retain(|f| !f.account_id.eq_ignore_ascii_case(&friend_id));
    add_link(&mut mine.friends, &friend_id);
    let mut theirs = load_friends(&state, &friend_id);
    add_link(&mut theirs.friends, &account_id);
    if let Err(e) = save_friends(&state, &mine).and_then(|_| save_friends(&state, &theirs)) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    broadcast_notification(
        &state,
        build_friend_notification(
            "FRIEND_ADDED",
            &friend_id,
            json!({ "accountId": account_id, "direction": "ACCEPTED" }),
        ),
    );
    (StatusCode::NO_CONTENT, "").into_response()
}

/// `DELETE /friends/api/v1/:account_id/friends/:friend_id`
pub async fn friends_remove(
    Path((account_id, friend_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let mut mine = load_friends(&state, &account_id);
    remove_link(&mut mine.friends, &friend_id);
    remove_link(&mut mine.incoming, &friend_id);
    remove_link(&mut mine.outgoing, &friend_id);
    let mut theirs = load_friends(&state, &friend_id);
    remove_link(&mut theirs.friends, &account_id);
    if let Err(e) = save_friends(&state, &mine).and_then(|_| save_friends(&state, &theirs)) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    broadcast_notification(
        &state,
        build_friend_notification(
            "FRIEND_REMOVED",
            &friend_id,
            json!({ "accountId": account_id }),
        ),
    );
    (StatusCode::NO_CONTENT, "").into_response()
}

/// `POST /friends/api/v1/:account_id/blocklist/:target_id`
pub async fn friends_block(
    Path((account_id, target_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let mut mine = load_friends(&state, &account_id);
    remove_link(&mut mine.friends, &target_id);
    remove_link(&mut mine.incoming, &target_id);
    remove_link(&mut mine.outgoing, &target_id);
    if !mine
        .blocklist
        .iter()
        .any(|b| b.eq_ignore_ascii_case(&target_id))
    {
        mine.blocklist.push(target_id.clone());
    }
    if let Err(e) = save_friends(&state, &mine) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    (StatusCode::NO_CONTENT, "").into_response()
}

/// `DELETE /friends/api/v1/:account_id/blocklist/:target_id`
pub async fn friends_unblock(
    Path((account_id, target_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let mut mine = load_friends(&state, &account_id);
    mine.blocklist
        .retain(|b| !b.eq_ignore_ascii_case(&target_id));
    if let Err(e) = save_friends(&state, &mine) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    (StatusCode::NO_CONTENT, "").into_response()
}

// ---------------------------------------------------------------------------
// Parties (V2 + V1-compatible shapes)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PartyMember {
    pub account_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub joined_at: String,
    #[serde(default)]
    pub ready: bool,
    #[serde(default)]
    pub team_index: u8,
    #[serde(default)]
    pub squad_id: u8,
    #[serde(default)]
    pub emotes: Vec<String>,
    #[serde(default)]
    pub selected_playlist: Option<String>,
    #[serde(default)]
    pub loadout: Value,
    #[serde(default)]
    pub in_matchmaking: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PartyInvite {
    pub account_id: String,
    #[serde(default)]
    pub invited_by: String,
    #[serde(default)]
    pub sent_at: String,
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Party {
    pub id: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub config: Value,
    #[serde(default)]
    pub meta: Value,
    #[serde(default)]
    pub leader_id: String,
    #[serde(default)]
    pub members: Vec<PartyMember>,
    #[serde(default)]
    pub invites: Vec<PartyInvite>,
    #[serde(default)]
    pub chat: Vec<Value>,
}

impl Party {
    fn member(&self, account_id: &str) -> Option<&PartyMember> {
        self.members
            .iter()
            .find(|m| m.account_id.eq_ignore_ascii_case(account_id))
    }

    fn member_mut(&mut self, account_id: &str) -> Option<&mut PartyMember> {
        self.members
            .iter_mut()
            .find(|m| m.account_id.eq_ignore_ascii_case(account_id))
    }

    fn view(&self) -> Value {
        let member_ids: Vec<&str> = self.members.iter().map(|m| m.account_id.as_str()).collect();
        json!({
            "id": self.id,
            "partyId": self.id,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "config": self.config,
            "meta": self.meta,
            "leader_id": self.leader_id,
            "members": self.members,
            "applicants": [],
            "invitees": self.invites.iter().map(|i| json!({
                "account_id": i.account_id,
                "status": i.status,
                "sent_at": i.sent_at,
                "invited_by": i.invited_by,
            })).collect::<Vec<_>>(),
            "invites": self.invites,
            "chat": self.chat,
            "party_state_overrides": {},
            "memberCount": member_ids.len(),
            "maxSize": self.config.get("max_size").and_then(|v| v.as_u64()).unwrap_or(16),
        })
    }
}

fn default_party_config() -> Value {
    json!({
        "joinability": "OPEN",
        "discoverability": "ALL",
        "max_size": 16,
        "sub_type": "default",
        "type": "DEFAULT",
        "invite_ttl": -1,
        "join_confirmation": false,
        "rejoinability": true,
        "region": "LOCAL",
        "party_flags": 0,
    })
}

fn load_party(state: &AppState, party_id: &str) -> Option<Party> {
    state
        .registry
        .kv_get(KvTable::Parties, party_id)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<Party>(&raw).ok())
}

fn save_party(state: &AppState, party: &Party) -> Result<(), String> {
    let raw =
        serde_json::to_string(party).map_err(|e| format!("Failed to serialize party: {e}"))?;
    state.registry.kv_put(KvTable::Parties, &party.id, &raw)
}

fn all_parties(state: &AppState) -> Vec<Party> {
    state
        .registry
        .kv_list(KvTable::Parties)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, raw)| serde_json::from_str::<Party>(&raw).ok())
        .collect()
}

/// Remove an account from every party except `keep_party`.
fn detach_from_other_parties(state: &AppState, account_id: &str, keep_party: &str) {
    for mut party in all_parties(state) {
        if party.id == keep_party {
            continue;
        }
        if party.member(account_id).is_some() {
            party
                .members
                .retain(|m| !m.account_id.eq_ignore_ascii_case(account_id));
            if party.leader_id.eq_ignore_ascii_case(account_id) {
                party.leader_id = party
                    .members
                    .first()
                    .map(|m| m.account_id.clone())
                    .unwrap_or_default();
                if let Some(next) = party
                    .members
                    .iter_mut()
                    .find(|m| m.account_id == party.leader_id)
                {
                    next.role = "Leader".to_string();
                }
            }
            if party.members.is_empty() {
                let _ = state.registry.kv_delete(KvTable::Parties, &party.id);
            } else {
                party.updated_at = Utc::now().to_rfc3339();
                let _ = save_party(state, &party);
                broadcast_notification(
                    state,
                    build_xmpp_notification("PARTY_UPDATED", account_id, party.view()),
                );
            }
        }
    }
}

fn next_squad_slot(party: &Party) -> (u8, u8) {
    (party.members.len() as u8, party.members.len() as u8)
}

fn notify_party_members(state: &AppState, kind: &str, party: &Party, extra: Value) {
    let mut payload = party.view();
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("notification".to_string(), json!(kind));
        if !extra.is_null() {
            obj.insert("event".to_string(), extra);
        }
    }
    let stanza = build_xmpp_notification(kind, &party.id, payload);
    broadcast_notification(state, stanza);
}

fn new_party(leader: &str, config: Option<Value>, meta: Option<Value>) -> Party {
    let now = Utc::now().to_rfc3339();
    let mut cfg = default_party_config();
    if let (Some(obj), Some(patch)) = (
        cfg.as_object_mut(),
        config.as_ref().and_then(|c| c.as_object()),
    ) {
        for (k, v) in patch {
            obj.insert(k.clone(), v.clone());
        }
    }
    Party {
        id: format!("pr-{}", uuid::Uuid::new_v4()),
        created_at: now.clone(),
        updated_at: now.clone(),
        config: cfg,
        meta: meta.unwrap_or_else(|| json!({})),
        leader_id: leader.to_string(),
        members: vec![PartyMember {
            account_id: leader.to_string(),
            display_name: String::new(),
            role: "Leader".to_string(),
            joined_at: now,
            ready: true,
            team_index: 0,
            squad_id: 0,
            emotes: Vec::new(),
            selected_playlist: None,
            loadout: Value::Null,
            in_matchmaking: false,
        }],
        invites: Vec::new(),
        chat: Vec::new(),
    }
}

fn refresh_party_display_names(state: &AppState, party: &mut Party) {
    for member in &mut party.members {
        member.display_name = display_name_for(state, &member.account_id);
    }
}

fn attach_member(party: &mut Party, account_id: &str) {
    if party.member(account_id).is_some() {
        return;
    }
    let max_size = party
        .config
        .get("max_size")
        .and_then(|v| v.as_u64())
        .unwrap_or(16) as usize;
    if party.members.len() >= max_size.max(1) {
        return;
    }
    let (squad_id, team_index) = next_squad_slot(party);
    party.members.push(PartyMember {
        account_id: account_id.to_string(),
        display_name: String::new(),
        role: "Member".to_string(),
        joined_at: Utc::now().to_rfc3339(),
        ready: false,
        team_index,
        squad_id,
        emotes: Vec::new(),
        selected_playlist: party
            .meta
            .get("playlist")
            .and_then(|v| v.as_str())
            .map(ToString::to_string),
        loadout: Value::Null,
        in_matchmaking: false,
    });
    party
        .invites
        .retain(|i| !i.account_id.eq_ignore_ascii_case(account_id));
    party.updated_at = Utc::now().to_rfc3339();
}

fn parse_body(body: &Bytes) -> Value {
    if body.is_empty() {
        return json!({});
    }
    serde_json::from_slice::<Value>(body).unwrap_or_else(|_| json!({}))
}

fn party_not_found() -> (StatusCode, Json<Value>) {
    api_error(
        StatusCode::NOT_FOUND,
        "Party not found. It may have been disbanded.",
    )
}

/// `POST /party/api/v1/Fortnite/parties`
pub async fn party_create(State(state): State<Arc<AppState>>, body: Bytes) -> impl IntoResponse {
    let payload = parse_body(&body);
    let config = payload.get("config").cloned();
    let meta = payload.get("meta").cloned();
    let leader = payload
        .get("leaderId")
        .or_else(|| payload.get("accountId"))
        .and_then(|v| v.as_str())
        .or_else(|| {
            payload
                .get("members")
                .and_then(|m| m.as_array())
                .and_then(|arr| arr.first())
                .and_then(|m| m.get("account_id").or_else(|| m.get("accountId")))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("ProjectR_OfflineUser")
        .to_string();

    detach_from_other_parties(&state, &leader, "");
    let mut party = new_party(&leader, config, meta);
    refresh_party_display_names(&state, &mut party);
    // Extra members sent at creation time are joined right away.
    if let Some(arr) = payload.get("members").and_then(|m| m.as_array()) {
        for m in arr {
            if let Some(id) = m
                .get("account_id")
                .or_else(|| m.get("accountId"))
                .and_then(|v| v.as_str())
            {
                if !id.eq_ignore_ascii_case(&leader) {
                    attach_member(&mut party, id);
                    refresh_party_display_names(&state, &mut party);
                }
            }
        }
    }
    if let Err(e) = save_party(&state, &party) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    notify_party_members(&state, "PARTY_CREATED", &party, Value::Null);
    let cfg = state.config.clone();
    broadcast_notification(
        &state,
        build_xmpp_notification("MEMBER_JOINED", &leader, party.view()),
    );
    let _ = cfg;
    (StatusCode::OK, Json(party.view())).into_response()
}

/// `GET /party/api/v1/Fortnite/parties/:party_id`
pub async fn party_get(
    Path(party_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match load_party(&state, &party_id) {
        Some(party) => (StatusCode::OK, Json(party.view())).into_response(),
        None => party_not_found().into_response(),
    }
}

/// `PATCH /party/api/v1/Fortnite/parties/:party_id`
pub async fn party_patch(
    Path(party_id): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let Some(mut party) = load_party(&state, &party_id) else {
        return party_not_found().into_response();
    };
    let payload = parse_body(&body);
    if let Some(cfg) = payload.get("config").and_then(|c| c.as_object()) {
        if let Some(obj) = party.config.as_object_mut() {
            for (k, v) in cfg {
                obj.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(meta) = payload.get("meta").and_then(|m| m.as_object()) {
        if !party.meta.is_object() {
            party.meta = json!({});
        }
        if let Some(obj) = party.meta.as_object_mut() {
            for (k, v) in meta {
                obj.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(arr) = payload.get("members").and_then(|m| m.as_array()) {
        for m in arr {
            let Some(id) = m
                .get("account_id")
                .or_else(|| m.get("accountId"))
                .and_then(|v| v.as_str())
            else {
                continue;
            };
            let patch = m.get("meta").unwrap_or(m);
            if let Some(member) = party.member_mut(id) {
                if let Some(ready) = patch.get("ready").and_then(|v| v.as_bool()) {
                    member.ready = ready;
                }
                if let Some(emote) = patch.get("emote").and_then(|v| v.as_str()) {
                    member.emotes.push(emote.to_string());
                }
                if let Some(squad) = patch
                    .get("squadId")
                    .or_else(|| patch.get("teamIndex"))
                    .and_then(|v| v.as_u64())
                {
                    member.squad_id = squad.min(255) as u8;
                    member.team_index = squad.min(255) as u8;
                }
                if let Some(playlist) = patch
                    .get("selectedPlaylist")
                    .or_else(|| patch.get("playlistId"))
                    .and_then(|v| v.as_str())
                {
                    member.selected_playlist = Some(playlist.to_string());
                }
                if let Some(loadout) = patch.get("loadout") {
                    member.loadout = loadout.clone();
                }
            }
        }
    }
    if let Some(leader) = payload
        .get("leaderId")
        .or_else(|| payload.get("leader_id"))
        .and_then(|v| v.as_str())
    {
        if party.member(leader).is_some() {
            for m in &mut party.members {
                m.role = if m.account_id.eq_ignore_ascii_case(leader) {
                    "Leader".to_string()
                } else {
                    "Member".to_string()
                };
            }
            party.leader_id = leader.to_string();
        }
    }
    party.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_party(&state, &party) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    notify_party_members(&state, "PARTY_UPDATED", &party, Value::Null);
    (StatusCode::OK, Json(party.view())).into_response()
}

/// `POST /party/api/v1/Fortnite/parties/:party_id/members/:account_id/join`
pub async fn party_join(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let Some(mut party) = load_party(&state, &party_id) else {
        return party_not_found().into_response();
    };
    let fs = load_friends(&state, &account_id);
    if fs.blocklist.iter().any(|b| {
        party
            .members
            .iter()
            .any(|m| m.account_id.eq_ignore_ascii_case(b))
    }) {
        return api_error(StatusCode::FORBIDDEN, "You blocked a member of this party.")
            .into_response();
    }
    let max_size = party
        .config
        .get("max_size")
        .and_then(|v| v.as_u64())
        .unwrap_or(16) as usize;
    if party.member(&account_id).is_none() && party.members.len() >= max_size.max(1) {
        return api_error(StatusCode::CONFLICT, "Party is full.").into_response();
    }
    detach_from_other_parties(&state, &account_id, &party_id);
    attach_member(&mut party, &account_id);
    refresh_party_display_names(&state, &mut party);
    party.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_party(&state, &party) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    notify_party_members(
        &state,
        "MEMBER_JOINED",
        &party,
        json!({ "accountId": account_id }),
    );
    (StatusCode::OK, Json(party.view())).into_response()
}

fn remove_party_member(
    state: &AppState,
    party_id: &str,
    account_id: &str,
    kind: &str,
) -> Result<Party, (StatusCode, Json<Value>)> {
    let Some(mut party) = load_party(state, party_id) else {
        return Err(party_not_found());
    };
    if party.member(account_id).is_none() {
        return Err(api_error(
            StatusCode::NOT_FOUND,
            "Account is not in this party.",
        ));
    }
    party
        .members
        .retain(|m| !m.account_id.eq_ignore_ascii_case(account_id));
    if party.members.is_empty() {
        let _ = state.registry.kv_delete(KvTable::Parties, party_id);
        notify_party_members(
            state,
            kind,
            &party,
            json!({ "accountId": account_id, "disbanded": true }),
        );
        return Ok(party);
    }
    if party.leader_id.eq_ignore_ascii_case(account_id) {
        party.leader_id = party.members[0].account_id.clone();
        party.members[0].role = "Leader".to_string();
    }
    party.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_party(state, &party) {
        return Err(api_error(StatusCode::INTERNAL_SERVER_ERROR, e));
    }
    notify_party_members(state, kind, &party, json!({ "accountId": account_id }));
    Ok(party)
}

/// `DELETE /party/api/v1/Fortnite/parties/:party_id/members/:account_id` (leave)
pub async fn party_leave(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match remove_party_member(&state, &party_id, &account_id, "MEMBER_LEFT") {
        Ok(party) => (StatusCode::OK, Json(party.view())).into_response(),
        Err(e) => e.into_response(),
    }
}

/// `POST /party/api/v1/Fortnite/parties/:party_id/members/:account_id/kick`
pub async fn party_kick(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match remove_party_member(&state, &party_id, &account_id, "MEMBER_KICKED") {
        Ok(party) => (StatusCode::OK, Json(party.view())).into_response(),
        Err(e) => e.into_response(),
    }
}

/// `POST /party/api/v1/Fortnite/parties/:party_id/members/:account_id/promote`
pub async fn party_promote(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let Some(mut party) = load_party(&state, &party_id) else {
        return party_not_found().into_response();
    };
    if party.member(&account_id).is_none() {
        return api_error(StatusCode::NOT_FOUND, "Account is not in this party.").into_response();
    }
    for m in &mut party.members {
        m.role = if m.account_id.eq_ignore_ascii_case(&account_id) {
            "Leader".to_string()
        } else {
            "Member".to_string()
        };
    }
    party.leader_id = account_id.clone();
    party.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_party(&state, &party) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    notify_party_members(
        &state,
        "MEMBER_PROMOTED",
        &party,
        json!({ "accountId": account_id }),
    );
    (StatusCode::OK, Json(party.view())).into_response()
}

/// `POST /party/api/v1/Fortnite/parties/:party_id/invites/:account_id`
pub async fn party_invite(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let Some(mut party) = load_party(&state, &party_id) else {
        return party_not_found().into_response();
    };
    let payload = parse_body(&body);
    let invited_by = payload
        .get("invitedBy")
        .or_else(|| payload.get("accountId"))
        .and_then(|v| v.as_str())
        .map(ToString::to_string)
        .unwrap_or_else(|| party.leader_id.clone());
    if party.member(&account_id).is_some() {
        return api_error(StatusCode::CONFLICT, "Account is already in this party.")
            .into_response();
    }
    if let Some(existing) = party
        .invites
        .iter_mut()
        .find(|i| i.account_id.eq_ignore_ascii_case(&account_id))
    {
        existing.status = "pending".to_string();
        existing.invited_by = invited_by.clone();
        existing.sent_at = Utc::now().to_rfc3339();
    } else {
        party.invites.push(PartyInvite {
            account_id: account_id.clone(),
            invited_by: invited_by.clone(),
            sent_at: Utc::now().to_rfc3339(),
            status: "pending".to_string(),
        });
    }
    party.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_party(&state, &party) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    broadcast_notification(
        &state,
        build_xmpp_notification(
            "PARTY_INVITE",
            &account_id,
            json!({
                "partyId": party.id,
                "invitedBy": invited_by,
                "leaderId": party.leader_id,
                "playlist": party.meta.get("playlist").cloned().unwrap_or(Value::Null),
            }),
        ),
    );
    notify_party_members(
        &state,
        "PARTY_UPDATED",
        &party,
        json!({ "invited": account_id }),
    );
    (StatusCode::OK, Json(party.view())).into_response()
}

/// `DELETE /party/api/v1/Fortnite/parties/:party_id/invites/:account_id`
pub async fn party_invite_delete(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let Some(mut party) = load_party(&state, &party_id) else {
        return party_not_found().into_response();
    };
    party
        .invites
        .retain(|i| !i.account_id.eq_ignore_ascii_case(&account_id));
    party.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_party(&state, &party) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    notify_party_members(
        &state,
        "PARTY_UPDATED",
        &party,
        json!({ "inviteRemoved": account_id }),
    );
    (StatusCode::OK, Json(party.view())).into_response()
}

/// `POST /party/api/v1/Fortnite/parties/:party_id/invites/:account_id/confirm`
pub async fn party_invite_confirm(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let Some(mut party) = load_party(&state, &party_id) else {
        return party_not_found().into_response();
    };
    let invite = party
        .invites
        .iter_mut()
        .find(|i| i.account_id.eq_ignore_ascii_case(&account_id));
    match invite {
        Some(inv) if inv.status == "pending" => inv.status = "accepted".to_string(),
        Some(_) => {
            return api_error(StatusCode::CONFLICT, "Invite is not pending.").into_response()
        }
        None => return api_error(StatusCode::NOT_FOUND, "Invite not found.").into_response(),
    }
    detach_from_other_parties(&state, &account_id, &party_id);
    attach_member(&mut party, &account_id);
    refresh_party_display_names(&state, &mut party);
    party.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_party(&state, &party) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    notify_party_members(
        &state,
        "MEMBER_JOINED",
        &party,
        json!({ "accountId": account_id }),
    );
    (StatusCode::OK, Json(party.view())).into_response()
}

/// `GET /party/api/v1/Fortnite/user/:account_id`
pub async fn party_user_state(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let parties = all_parties(&state);
    let current: Vec<Value> = parties
        .iter()
        .filter(|p| p.member(&account_id).is_some())
        .map(|p| p.view())
        .collect();
    let invites: Vec<Value> = parties
        .iter()
        .flat_map(|p| {
            p.invites
                .iter()
                .filter(|i| i.account_id.eq_ignore_ascii_case(&account_id) && i.status == "pending")
                .map(move |i| {
                    json!({
                        "partyId": p.id,
                        "party_id": p.id,
                        "sent_by": i.invited_by,
                        "sent_at": i.sent_at,
                        "status": i.status,
                        "meta": p.meta,
                        "members_count": p.members.len(),
                    })
                })
        })
        .collect();
    // Legacy V1 key `current` holds a list just like V2; Chapter 1/2 clients read `current[0]`.
    Json(json!({
        "current": current,
        "pending": [],
        "invites": invites,
        "pings": [],
        "accountId": account_id,
    }))
}

// ---------------------------------------------------------------------------
// Lobby sync endpoints (used by the C++ game server, portal, and bot)
// ---------------------------------------------------------------------------

fn with_party_member<F>(
    state: &AppState,
    party_id: &str,
    account_id: &str,
    kind: &str,
    f: F,
) -> Result<Party, (StatusCode, Json<Value>)>
where
    F: FnOnce(&mut PartyMember),
{
    let Some(mut party) = load_party(state, party_id) else {
        return Err(party_not_found());
    };
    if party.member(account_id).is_none() {
        return Err(api_error(
            StatusCode::NOT_FOUND,
            "Account is not in this party.",
        ));
    }
    let mut extra = Value::Null;
    if let Some(member) = party.member_mut(account_id) {
        f(member);
        extra = json!({ "accountId": account_id });
    }
    party.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_party(state, &party) {
        return Err(api_error(StatusCode::INTERNAL_SERVER_ERROR, e));
    }
    notify_party_members(state, kind, &party, extra);
    Ok(party)
}

/// `POST /party/api/v1/Fortnite/parties/:party_id/ready`
pub async fn party_ready(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    let ready = payload
        .get("ready")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    match with_party_member(
        &state,
        &party_id,
        &account_id,
        "MEMBER_STATE_UPDATED",
        |m| m.ready = ready,
    ) {
        Ok(party) => (StatusCode::OK, Json(party.view())).into_response(),
        Err(e) => e.into_response(),
    }
}

/// `POST /party/api/v1/Fortnite/parties/:party_id/emote`
pub async fn party_emote(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    let emote = payload
        .get("emote")
        .or_else(|| payload.get("itemId"))
        .and_then(|v| v.as_str())
        .unwrap_or("AthenaDance:EID_Floss")
        .to_string();
    match with_party_member(
        &state,
        &party_id,
        &account_id,
        "MEMBER_STATE_UPDATED",
        |m| {
            m.emotes.push(emote.clone());
            if m.emotes.len() > 16 {
                let drop = m.emotes.len() - 16;
                m.emotes.drain(0..drop);
            }
        },
    ) {
        Ok(party) => (StatusCode::OK, Json(party.view())).into_response(),
        Err(e) => e.into_response(),
    }
}

/// `POST /party/api/v1/Fortnite/parties/:party_id/squad`
pub async fn party_squad(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    let squad = payload
        .get("squadId")
        .or_else(|| payload.get("teamIndex"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        .min(255) as u8;
    match with_party_member(
        &state,
        &party_id,
        &account_id,
        "MEMBER_STATE_UPDATED",
        |m| {
            m.squad_id = squad;
            m.team_index = squad;
        },
    ) {
        Ok(party) => (StatusCode::OK, Json(party.view())).into_response(),
        Err(e) => e.into_response(),
    }
}

/// `POST /party/api/v1/Fortnite/parties/:party_id/playlist`
pub async fn party_playlist(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    let playlist = payload
        .get("playlistId")
        .or_else(|| payload.get("playlist"))
        .and_then(|v| v.as_str())
        .unwrap_or("Playlist_DefaultSolo")
        .to_string();
    let custom_key = payload
        .get("customKey")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty());
    let rules = state.registry.resolve_rules(&playlist);
    let Some(mut party) = load_party(&state, &party_id) else {
        return party_not_found().into_response();
    };
    if party.member(&account_id).is_none() {
        return api_error(StatusCode::NOT_FOUND, "Account is not in this party.").into_response();
    }
    if !party.meta.is_object() {
        party.meta = json!({});
    }
    if let Some(obj) = party.meta.as_object_mut() {
        obj.insert("playlist".to_string(), json!(playlist));
        obj.insert("playlistId".to_string(), json!(playlist));
        if let Some(key) = &custom_key {
            obj.insert("customKey".to_string(), json!(key));
        } else {
            obj.remove("customKey");
        }
        if let Some(def) = &rules {
            obj.insert("playlistFamily".to_string(), json!(def.family));
            obj.insert(
                "maxPlayers".to_string(),
                json!((def.rules.max_teams * u16::from(def.rules.team_size)).max(1)),
            );
        }
    }
    for m in &mut party.members {
        m.selected_playlist = Some(playlist.clone());
        m.ready = false;
    }
    if let Some(member) = party.member_mut(&account_id) {
        member.ready = true;
    }
    party.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_party(&state, &party) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    notify_party_members(
        &state,
        "PARTY_UPDATED",
        &party,
        json!({ "playlistId": playlist, "customKey": custom_key }),
    );
    (
        StatusCode::OK,
        Json(json!({
            "party": party.view(),
            "playlist": playlist,
            "customKey": custom_key,
            "rules": rules.map(|d| d.rules),
        })),
    )
        .into_response()
}

/// `POST /party/api/v1/Fortnite/parties/:party_id/chat`
pub async fn party_chat(
    Path((party_id, account_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    let message = payload
        .get("message")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();
    if message.is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "Chat message is empty.").into_response();
    }
    let Some(mut party) = load_party(&state, &party_id) else {
        return party_not_found().into_response();
    };
    let entry = json!({
        "sender": account_id,
        "message": message.chars().take(400).collect::<String>(),
        "sentAt": Utc::now().to_rfc3339(),
    });
    party.chat.push(entry.clone());
    if party.chat.len() > 100 {
        let drop = party.chat.len() - 100;
        party.chat.drain(0..drop);
    }
    party.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_party(&state, &party) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
    }
    notify_party_members(&state, "CHAT_MESSAGE", &party, entry);
    (StatusCode::OK, Json(party.view())).into_response()
}

/// `POST /api/projectr/social/presence/:account_id`
pub async fn set_presence(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload = parse_body(&body);
    let show = payload
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("online");
    state.xmpp_hub.update_presence(
        &account_id,
        &format!("{account_id}@epicgames.com"),
        &payload.to_string(),
        show,
    );
    let entry = PresenceEntry {
        account_id: account_id.clone(),
        status: payload
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("online")
            .to_string(),
        playlist_id: payload
            .get("playlistId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        party_id: payload
            .get("partyId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        region: payload
            .get("region")
            .and_then(|v| v.as_str())
            .unwrap_or("LOCAL")
            .to_string(),
        updated_at: Utc::now().to_rfc3339(),
    };
    let _ = state.registry.kv_put(
        KvTable::SocialPresence,
        &account_id,
        &serde_json::to_string(&entry).unwrap_or_default(),
    );
    state
        .social
        .presence
        .insert(account_id.clone(), entry.clone());
    broadcast_notification(
        &state,
        build_friend_notification(
            "PRESENCE_UPDATED",
            &account_id,
            serde_json::to_value(&entry).unwrap_or_default(),
        ),
    );
    (StatusCode::OK, Json(json!(entry)))
}

/// `GET /api/projectr/social/summary` — friends, parties, presence overview.
pub async fn social_summary(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    let parties = all_parties(&state);
    let friends: Vec<Value> = state
        .registry
        .kv_list(KvTable::Friends)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(_, raw)| serde_json::from_str::<FriendsState>(&raw).ok())
        .map(|f| {
            json!({
                "accountId": f.account_id,
                "friends": f.friends.len(),
                "blocked": f.blocklist.len(),
                "recent": f.recent.len(),
            })
        })
        .collect();
    Json(json!({
        "friends": friends,
        "parties": parties.iter().map(|p| p.view()).collect::<Vec<_>>(),
        "presence": state.social.presence.iter().map(|p| p.value().clone()).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xmpp_notification_contains_epic_type_and_escapes_body() {
        let stanza =
            build_xmpp_notification("PARTY_UPDATED", "alice", json!({"note": "<hi & bye>"}));
        assert!(stanza.contains("com.epicgames.social.party.notification.v0.PARTY_UPDATED"));
        assert!(stanza.contains("&lt;hi &amp; bye&gt;"));
        assert!(!stanza.contains("<hi & bye>"));
        assert!(stanza.contains("to=\"alice@projectr.local\""));
    }

    #[test]
    fn new_party_has_leader_and_default_config() {
        let party = new_party("alice", Some(json!({"max_size": 4})), None);
        assert_eq!(party.leader_id, "alice");
        assert_eq!(party.members.len(), 1);
        assert_eq!(party.members[0].role, "Leader");
        assert_eq!(party.config["max_size"], 4);
        assert_eq!(party.config["joinability"], "OPEN");
    }

    #[test]
    fn attach_member_assigns_squad_slots_and_skips_duplicates() {
        let mut party = new_party("alice", None, None);
        attach_member(&mut party, "bob");
        attach_member(&mut party, "bob");
        attach_member(&mut party, "carol");
        assert_eq!(party.members.len(), 3);
        assert_eq!(party.members[1].squad_id, 1);
        assert_eq!(party.members[2].squad_id, 2);
        assert_eq!(party.members[1].role, "Member");
    }

    #[test]
    fn party_view_exposes_count_and_max_size() {
        let mut party = new_party(
            "alice",
            Some(json!({"max_size": 8})),
            Some(json!({"playlist": "Playlist_NoBuildBR_Solo"})),
        );
        attach_member(&mut party, "bob");
        let view = party.view();
        assert_eq!(view["memberCount"], 2);
        assert_eq!(view["maxSize"], 8);
        assert_eq!(view["meta"]["playlist"], "Playlist_NoBuildBR_Solo");
    }
}
