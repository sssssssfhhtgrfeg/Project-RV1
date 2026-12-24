use dashmap::DashMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;

pub type ClientTx = UnboundedSender<String>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresenceState {
    pub jid: String,
    pub account_id: String,
    pub status_json: Value,
    pub show: String,
}

#[derive(Default)]
pub struct XmppHub {
    pub sessions: DashMap<String, ClientTx>,
    pub presences: DashMap<String, PresenceState>,
    pub friends: DashMap<String, Vec<String>>,
}

impl XmppHub {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Register the live WebSocket sender for one authenticated account.
    pub fn register_session(&self, account_id: &str, tx: ClientTx) {
        let key = account_id.trim();
        if key.is_empty() {
            return;
        }
        self.sessions.insert(key.to_string(), tx);
    }

    /// Remove a session on disconnect, but never remove a newer reconnect for
    /// the same account that replaced the old sender.
    pub fn unregister_session(&self, account_id: &str, tx: &ClientTx) {
        let key = account_id.trim();
        if key.is_empty() {
            return;
        }
        let removed = self
            .sessions
            .remove_if(key, |_, current| current.same_channel(tx))
            .is_some();
        if removed {
            self.presences.remove(key);
        }
    }

    pub fn update_presence(&self, account_id: &str, jid: &str, raw_status: &str, show: &str) {
        let mut parsed: Value = serde_json::from_str(raw_status).unwrap_or_else(|_| {
            json!({
                "Status": "In Lobby",
                "bIsPlaying": true,
                "bIsJoinable": true,
                "bHasVoiceSupport": true,
                "ProductName": "Fortnite",
                "SessionId": "",
                "Properties": {
                    "party.joinInfo.data.286331153_j": {
                        "sourceId": account_id,
                        "sourceDisplayName": account_id,
                        "partyId": format!("party_{account_id}"),
                        "partyTypeId": 286331153,
                        "key": "PROJECTR",
                        "appId": "Fortnite",
                        "buildId": "1:3:",
                        "partyFlags": 286331158,
                        "notAcceptingReason": 0,
                        "pc": 1
                    },
                    "FortBasicInfo_j": { "homeBaseRating": 130 },
                    "FortLFG_I": "0",
                    "FortPartySize_i": 1,
                    "FortSubGame_i": 1,
                    "InUnjoinableMatch_b": false
                }
            })
        });

        if let Some(obj) = parsed.as_object_mut() {
            obj.entry("ProductName")
                .or_insert_with(|| json!("Fortnite"));
            obj.entry("SessionId").or_insert_with(|| json!(""));
        }

        let state = PresenceState {
            jid: jid.to_string(),
            account_id: account_id.to_string(),
            status_json: parsed.clone(),
            show: show.to_string(),
        };

        let escaped_status = quick_xml::escape::escape(&parsed.to_string()).to_string();
        let stanza = format!(
            r#"<presence from="{jid}" to="{{TO}}" xmlns="jabber:client"><show>{show}</show><status>{escaped_status}</status></presence>"#
        );

        if let Some(tx) = self.sessions.get(account_id) {
            let _ = tx.send(stanza.replace("{TO}", jid));
        }

        if let Some(friend_list) = self.friends.get(account_id) {
            for fid in friend_list.value() {
                if let Some(ftx) = self.sessions.get(fid) {
                    let target_jid = format!("{fid}@epicgames.com");
                    let _ = ftx.send(stanza.replace("{TO}", &target_jid));
                }
            }
        }

        self.presences.insert(account_id.to_string(), state);
    }

    pub fn send_profile_refresh(&self, account_id: &str, profile_id: &str) {
        let Some(tx) = self.sessions.get(account_id) else {
            return;
        };
        let payload = json!({
            "type": "com.epicgames.fortnite.core.game.commands.RefreshProfile",
            "payload": {
                "profileId": profile_id
            },
            "timestamp": chrono::Utc::now().to_rfc3339()
        });
        let escaped = quick_xml::escape::escape(&payload.to_string()).to_string();
        let msg = format!(
            r#"<message from="xmpp-admin@epicgames.com" to="{account_id}@epicgames.com" xmlns="jabber:client"><body>{escaped}</body></message>"#
        );
        let _ = tx.send(msg);
    }
}
