pub mod presence;

use futures_util::{Sink, SinkExt, StreamExt};
use presence::XmppHub;
use project_r_shared::is_private_lan_ipv4;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc};
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};

fn xml_escape_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn xml_escape_attr(value: &str) -> String {
    xml_escape_text(value)
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Build the MCP profile-update message pushed after locker, shop, vault or
/// reward changes. The client sees `com.epicgames.mcp.profile_updated` and
/// refreshes the Athena profile without restarting the session.
pub fn build_profile_refresh_stanza(account_id: &str, reason: &str) -> String {
    build_profile_refresh_stanza_named(account_id, reason, None)
}

/// Profile refresh with an optional verified display name. The display name is
/// cleaned of legacy bracket tags and included in both a `<display-name>` child
/// and the JSON body so lobby, party chat, voice and scoreboard surfaces read
/// the player's custom name.
pub fn build_profile_refresh_stanza_named(
    account_id: &str,
    reason: &str,
    display_name: Option<&str>,
) -> String {
    let clean_name =
        display_name.map(|name| crate::discord_auth::sanitize_display_name(name, account_id));
    let body = serde_json::json!({
        "type": "com.epicgames.mcp.profile_updated",
        "profileId": "athena",
        "reason": reason,
        "refreshProfile": true,
        "displayName": clean_name,
        "display_name": clean_name,
        "accountId": account_id,
        "timestamp": chrono::Utc::now().to_rfc3339(),
    })
    .to_string();
    let display_tag = clean_name
        .as_deref()
        .map(|name| format!("<display-name>{}</display-name>", xml_escape_text(name)))
        .unwrap_or_default();
    format!(
        "<message from=\"xmpp-admin@projectr.local\" to=\"{}@projectr.local\" type=\"com.epicgames.mcp.profile_updated\">{}<body>{}</body></message>",
        xml_escape_attr(account_id),
        display_tag,
        xml_escape_text(&body)
    )
}

/// Server-wide announcement stanza for chapter rotations and maintenance.
pub fn build_server_announcement_stanza(message: &str) -> String {
    let body = serde_json::json!({
        "type": "com.epicgames.server.announcement",
        "message": message,
        "timestamp": chrono::Utc::now().to_rfc3339(),
    })
    .to_string();
    format!(
        "<message from=\"xmpp-admin@projectr.local\" to=\"projectr.local\" type=\"com.epicgames.server.announcement\"><body>{}</body></message>",
        xml_escape_text(&format!("{message}\n{body}"))
    )
}

/// Catalog-outdated push. Broadcast 5 seconds before the 01:00 UTC (8:00 PM
/// EST) shop reset so online clients flip their storefront live at 8 PM EST.
pub fn build_catalog_outdated_stanza(account_id: Option<&str>) -> String {
    crate::shop_engine::build_catalog_outdated_stanza(account_id, chrono::Utc::now())
}

/// Parsed view of one inbound XMPP stanza.
#[derive(Debug, Default, Clone)]
struct Stanza {
    tag: String,
    id: Option<String>,
    to: Option<String>,
    from: Option<String>,
    kind: Option<String>,
    text: Option<String>,
    child_tags: Vec<String>,
    raw: String,
}

fn record_element(
    stanza: &mut Stanza,
    depth: &mut usize,
    e: &quick_xml::events::BytesStart<'_>,
    opens: bool,
) {
    let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
    if *depth == 0 {
        stanza.tag = name;
    } else {
        stanza.child_tags.push(name);
    }
    for attr in e.attributes().flatten() {
        let key = String::from_utf8_lossy(attr.key.as_ref()).to_string();
        let value = String::from_utf8_lossy(&attr.value).to_string();
        match key.as_str() {
            "id" if stanza.id.is_none() => stanza.id = Some(value),
            "to" if stanza.to.is_none() => stanza.to = Some(value),
            "from" if stanza.from.is_none() => stanza.from = Some(value),
            "type" if stanza.kind.is_none() => stanza.kind = Some(value),
            _ => {}
        }
    }
    if opens {
        *depth += 1;
    }
}

fn parse_stanza(xml_text: &str) -> Option<Stanza> {
    let mut reader = Reader::from_str(xml_text);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut stanza = Stanza::default();
    let mut depth = 0usize;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                record_element(&mut stanza, &mut depth, &e, true);
            }
            Ok(Event::Empty(e)) => {
                record_element(&mut stanza, &mut depth, &e, false);
            }
            Ok(Event::End(_)) => {
                depth = depth.saturating_sub(1);
            }
            Ok(Event::Text(e)) => {
                stanza.text = Some(e.unescape().unwrap_or_default().into_owned());
            }
            Ok(Event::Eof) => {
                stanza.raw = xml_text.to_string();
                return if stanza.tag.is_empty() {
                    None
                } else {
                    Some(stanza)
                };
            }
            Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }
}

fn decode_base64(value: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(value.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for &byte in value.as_bytes() {
        if byte == b'=' {
            break;
        }
        let val = match byte {
            b'A'..=b'Z' => (byte - b'A') as u32,
            b'a'..=b'z' => (byte - b'a' + 26) as u32,
            b'0'..=b'9' => (byte - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// Decode the SASL PLAIN password (the issued OAuth access token) after
/// validating the authzid and username fields.
fn xmpp_auth_token(auth_text: Option<&str>) -> Option<String> {
    let raw = auth_text?;
    let decoded = decode_base64(raw)?;
    let mut fields = decoded.splitn(3, |byte| *byte == 0);
    let authzid = fields.next()?;
    let username = fields.next()?;
    let password = fields.next()?;
    if !authzid.is_empty() || (username != b"ProjectRUser" && username != b"ProjectR_OfflineUser") {
        return None;
    }
    let token = std::str::from_utf8(password).ok()?.trim();
    if token.is_empty() {
        return None;
    }
    Some(token.to_string())
}

fn is_valid_xmpp_auth(auth_text: Option<&str>, tokens: &HashMap<String, i64>) -> bool {
    let Some(token) = xmpp_auth_token(auth_text) else {
        return false;
    };
    tokens
        .get(&token)
        .is_some_and(|expires_at| *expires_at > chrono::Utc::now().timestamp())
}

/// Resolve the account ID bound to an issued access token. Legacy callers
/// without an owner entry fall back to the offline account so old tests and
/// single-player clients keep working.
fn resolve_xmpp_account(
    auth_text: Option<&str>,
    tokens: &HashMap<String, i64>,
    owners: Option<&HashMap<String, String>>,
) -> Option<String> {
    if !is_valid_xmpp_auth(auth_text, tokens) {
        return None;
    }
    let token = xmpp_auth_token(auth_text)?;
    let account = owners
        .and_then(|map| map.get(&token))
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or("ProjectR_OfflineUser");
    Some(account.to_string())
}

fn jid_for(account_id: &str, resource: &str) -> String {
    format!("{account_id}@projectr.local/{resource}")
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Build the reply for one stanza. Returns `None` when no reply is required.
fn build_reply(
    stanza: &Stanza,
    authenticated: bool,
    resource: &str,
    tokens: &HashMap<String, i64>,
    allow_private_lan: bool,
    account_id: Option<&str>,
) -> Option<String> {
    let _ = (allow_private_lan, tokens);
    let account = account_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("ProjectR_OfflineUser");
    match stanza.tag.as_str() {
        "open" | "stream:stream" => Some(
            "<open xmlns='urn:ietf:params:xml:ns:xmpp-framing' from='projectr.local' id='projectr_xmpp_1' version='1.0'/>".to_string(),
        ),
        "auth" => Some(if authenticated {
            "<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>".to_string()
        } else {
            "<failure xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><not-authorized/></failure>".to_string()
        }),
        "iq" => {
            let iq_id = stanza.id.clone().unwrap_or_else(|| "iq_1".to_string());
            let to = stanza.to.clone().unwrap_or_else(|| "projectr.local".to_string());
            let wants_bind = stanza.child_tags.iter().any(|c| c == "bind");
            let wants_session = stanza.child_tags.iter().any(|c| c == "session");
            let wants_roster = stanza.child_tags.iter().any(|c| c == "query");
            if wants_bind {
                Some(format!(
                    "<iq type='result' id='{iq_id}' from='projectr.local' to='{}'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><jid>{}</jid></bind></iq>",
                    xml_escape(&to),
                    jid_for(account, resource)
                ))
            } else if wants_session {
                Some(format!(
                    "<iq type='result' id='{iq_id}' from='projectr.local' to='{}'/>",
                    xml_escape(&to)
                ))
            } else if wants_roster {
                Some(format!(
                    "<iq type='result' id='{iq_id}' from='projectr.local' to='{}'><query xmlns='jabber:iq:roster'/></iq>",
                    xml_escape(&to)
                ))
            } else {
                Some(format!(
                    "<iq type='result' id='{iq_id}' from='projectr.local' to='{}'/>",
                    xml_escape(&to)
                ))
            }
        }
        "presence" => {
            if stanza.kind.as_deref() == Some("unavailable") {
                Some(format!(
                    "<presence from='{}' type='unavailable'/>",
                    jid_for(account, resource)
                ))
            } else {
                let to = stanza.to.clone().unwrap_or_else(|| "projectr.local".to_string());
                Some(format!(
                    "<presence from='{}' to='{}'/>",
                    jid_for(account, resource),
                    xml_escape(&to)
                ))
            }
        }
        "message" => {
            // Direct chat relay: echo a chat message to its recipient JID through the broadcast bus.
            let to = stanza.to.clone().unwrap_or_default();
            let body = stanza.text.clone().unwrap_or_default();
            if to.contains('@') && !body.is_empty() {
                let from_jid = stanza
                    .from
                    .clone()
                    .unwrap_or_else(|| jid_for(account, resource));
                Some(format!(
                    "<message from='{}' to='{}' type='{}'><body>{}</body></message>",
                    xml_escape(&from_jid),
                    xml_escape(&to),
                    xml_escape(stanza.kind.as_deref().unwrap_or("chat")),
                    xml_escape(&body)
                ))
            } else {
                None
            }
        }
        "close" => Some(
            "<close xmlns='urn:ietf:params:xml:ns:xmpp-framing'/>".to_string(),
        ),
        _ => None,
    }
}

enum FrameAction {
    Reply(String),
    Relay(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PresenceUpdate {
    account_id: String,
    jid: String,
    raw_status: String,
    show: String,
}

#[derive(Default)]
struct FrameOutcome {
    actions: Vec<FrameAction>,
    disconnect: bool,
    authenticated_account: Option<String>,
    presence: Option<PresenceUpdate>,
}

/// Process one frame in the legacy tests/helpers without a token-owner map.
#[cfg(test)]
fn process_frame(
    frame: &str,
    authenticated: &mut bool,
    resource: &str,
    access_tokens: &RwLock<HashMap<String, i64>>,
    allow_private_lan: bool,
) -> FrameOutcome {
    let mut account = None;
    process_frame_with_context(
        frame,
        authenticated,
        &mut account,
        resource,
        access_tokens,
        None,
        allow_private_lan,
    )
}

/// Process one WebSocket text or binary frame with the same stanza rules.
/// Stream open and auth are allowed before login; every other stanza needs a
/// valid token, and the reply uses the resolved account and live token
/// snapshot. Successful auth returns the account bound to the issued token so
/// the connection can register itself in `XmppHub`.
fn process_frame_with_context(
    frame: &str,
    authenticated: &mut bool,
    account: &mut Option<String>,
    resource: &str,
    access_tokens: &RwLock<HashMap<String, i64>>,
    token_owners: Option<&HashMap<String, String>>,
    allow_private_lan: bool,
) -> FrameOutcome {
    let mut outcome = FrameOutcome::default();
    for chunk in split_stanzas(frame) {
        let Some(stanza) = parse_stanza(&chunk) else {
            continue;
        };
        if stanza.tag.starts_with('/') || stanza.tag == "close" {
            outcome.actions.push(FrameAction::Reply(
                "<close xmlns='urn:ietf:params:xml:ns:xmpp-framing'/>".to_string(),
            ));
            outcome.disconnect = true;
            return outcome;
        }
        let tokens_snapshot = access_tokens
            .read()
            .map(|tokens| tokens.clone())
            .unwrap_or_default();
        let auth_ok = if stanza.tag == "auth" {
            match resolve_xmpp_account(stanza.text.as_deref(), &tokens_snapshot, token_owners) {
                Some(resolved_account) => {
                    *authenticated = true;
                    *account = Some(resolved_account.clone());
                    outcome.authenticated_account = Some(resolved_account);
                    true
                }
                None => {
                    *authenticated = false;
                    *account = None;
                    false
                }
            }
        } else {
            *authenticated
        };
        if !*authenticated
            && stanza.tag != "auth"
            && stanza.tag != "open"
            && stanza.tag != "stream:stream"
        {
            outcome.actions.push(FrameAction::Reply(
                "<failure xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><not-authorized/></failure>"
                    .to_string(),
            ));
            outcome.disconnect = true;
            return outcome;
        }
        let reply = build_reply(
            &stanza,
            auth_ok,
            resource,
            &tokens_snapshot,
            allow_private_lan,
            account.as_deref(),
        );
        if let Some(reply_text) = reply {
            if stanza.tag == "message" && reply_text.contains("type='chat'") {
                outcome.actions.push(FrameAction::Relay(reply_text));
            } else {
                outcome.actions.push(FrameAction::Reply(reply_text));
            }
        }
        if stanza.tag == "presence" {
            let effective_account = account
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("ProjectR_OfflineUser");
            let show = match stanza.kind.as_deref() {
                Some("away") => "away",
                Some("dnd") => "dnd",
                _ => "chat",
            };
            outcome.presence = Some(PresenceUpdate {
                account_id: effective_account.to_string(),
                jid: jid_for(effective_account, resource),
                raw_status: stanza.text.clone().unwrap_or_default(),
                show: show.to_string(),
            });
        }
    }
    outcome
}

/// Send or relay the actions from one frame. Returns false when the
/// connection must close.
async fn apply_frame_outcome<S>(
    outcome: FrameOutcome,
    write: &mut S,
    relay_tx: &broadcast::Sender<String>,
) -> bool
where
    S: Sink<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    for action in outcome.actions {
        match action {
            FrameAction::Reply(text) => {
                if write.send(Message::Text(text)).await.is_err() {
                    return false;
                }
            }
            FrameAction::Relay(text) => {
                let _ = relay_tx.send(text);
            }
        }
    }
    !outcome.disconnect
}

async fn handle_xmpp_connection(
    stream: TcpStream,
    mut refresh_rx: broadcast::Receiver<String>,
    relay_tx: broadcast::Sender<String>,
    allow_private_lan: bool,
    access_tokens: Arc<RwLock<HashMap<String, i64>>>,
    token_owners: Arc<RwLock<HashMap<String, String>>>,
    hub: Arc<XmppHub>,
) {
    let peer_is_allowed = stream
        .peer_addr()
        .map(|addr| {
            let ip = addr.ip();
            ip.is_loopback()
                || (allow_private_lan && ip.is_ipv4() && is_private_lan_ipv4(&ip.to_string()))
        })
        .unwrap_or(false);
    if !peer_is_allowed {
        return;
    }
    let ws = match tokio_tungstenite::accept_async(stream).await {
        Ok(ws) => ws,
        Err(err) => {
            warn!("[ProjectR-XMPP] WebSocket handshake failed: {err}");
            return;
        }
    };

    let (mut write, mut read) = ws.split();
    let (client_tx, mut client_rx) = mpsc::unbounded_channel::<String>();
    let mut authenticated = false;
    let mut session_account: Option<String> = None;
    let mut registered_account: Option<String> = None;
    let resource = "V31_40";

    loop {
        tokio::select! {
            inbound = read.next() => {
                let text_frame = match inbound {
                    Some(Ok(Message::Text(txt))) => Some(txt),
                    Some(Ok(Message::Binary(bin))) => Some(String::from_utf8_lossy(&bin).into_owned()),
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => None,
                };
                let Some(txt) = text_frame else { continue; };
                let owners_snapshot = token_owners
                    .read()
                    .map(|owners| owners.clone())
                    .unwrap_or_default();
                let outcome = process_frame_with_context(
                    &txt,
                    &mut authenticated,
                    &mut session_account,
                    resource,
                    &access_tokens,
                    Some(&owners_snapshot),
                    allow_private_lan,
                );
                if let Some(account) = outcome.authenticated_account.as_deref() {
                    if let Some(previous) = registered_account.take() {
                        if previous != account {
                            hub.unregister_session(&previous, &client_tx);
                        }
                    }
                    hub.register_session(account, client_tx.clone());
                    registered_account = Some(account.to_string());
                }
                if let Some(presence) = outcome.presence.as_ref() {
                    hub.update_presence(
                        &presence.account_id,
                        &presence.jid,
                        &presence.raw_status,
                        &presence.show,
                    );
                }
                if !apply_frame_outcome(outcome, &mut write, &relay_tx).await {
                    break;
                }
            }
            hub_msg = client_rx.recv() => {
                match hub_msg {
                    Some(stanza) => {
                        if write.send(Message::Text(stanza)).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            broadcast_msg = refresh_rx.recv() => {
                if let Ok(stanza) = broadcast_msg {
                    if write.send(Message::Text(stanza)).await.is_err() {
                        break;
                    }
                }
            }
        }
    }

    if let Some(account) = registered_account.as_deref() {
        hub.unregister_session(account, &client_tx);
    }
}

/// Some clients pack several stanzas into one WebSocket frame. Split on top-level
/// element boundaries without a full XML tree walk.
fn split_stanzas(frame: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    let bytes = frame.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                depth -= 1;
            } else if i + 1 < bytes.len() && (bytes[i + 1] == b'?' || bytes[i + 1] == b'!') {
                // Processing instruction or comment: skip to '>'.
                if let Some(rel) = frame[i..].find('>') {
                    i += rel + 1;
                    continue;
                }
            } else {
                depth += 1;
            }
            if let Some(rel) = frame[i..].find('>') {
                let end = i + rel;
                let self_closing = end > i && bytes[end - 1] == b'/';
                if self_closing {
                    depth -= 1;
                }
                if depth == 0 && end + 1 > start {
                    let piece = frame[start..=end].trim();
                    if !piece.is_empty() {
                        out.push(piece.to_string());
                    }
                    start = end + 1;
                }
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    if start < frame.len() {
        let rest = frame[start..].trim();
        if !rest.is_empty() {
            out.push(rest.to_string());
        }
    }
    if out.is_empty() {
        out.push(frame.trim().to_string());
    }
    out
}

/// Start the XMPP WebSocket server with the shared session/presence hub and
/// token-owner registry used by the HTTP OAuth handlers.
pub async fn run_xmpp_server_with_hub(
    addr: String,
    tx: broadcast::Sender<String>,
    allow_private_lan: bool,
    access_tokens: Arc<RwLock<HashMap<String, i64>>>,
    token_owners: Arc<RwLock<HashMap<String, String>>>,
    hub: Arc<XmppHub>,
) -> Result<(), String> {
    let listener = TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("Failed to bind XMPP WebSocket on {addr}: {e}"))?;
    info!("[ProjectR-XMPP] Local XMPP WebSocket listening on ws://{addr}");

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let rx = tx.subscribe();
                let relay = tx.clone();
                tokio::spawn(handle_xmpp_connection(
                    stream,
                    rx,
                    relay,
                    allow_private_lan,
                    access_tokens.clone(),
                    token_owners.clone(),
                    hub.clone(),
                ));
            }
            Err(err) => {
                warn!("[ProjectR-XMPP] Accept error: {err}");
            }
        }
    }
}

/// Backwards-compatible entry point for callers that do not have a shared hub.
#[allow(dead_code)]
pub async fn run_xmpp_server(
    addr: String,
    tx: broadcast::Sender<String>,
    allow_private_lan: bool,
    access_tokens: Arc<RwLock<HashMap<String, i64>>>,
) -> Result<(), String> {
    let token_owners = Arc::new(RwLock::new(HashMap::new()));
    let hub = XmppHub::new();
    run_xmpp_server_with_hub(
        addr,
        tx,
        allow_private_lan,
        access_tokens,
        token_owners,
        hub,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn accepts_a_registered_sasl_access_token() {
        let tokens = HashMap::from([("projectr_token_test".to_string(), i64::MAX)]);
        assert!(is_valid_xmpp_auth(
            Some("AFByb2plY3RSVXNlcgBwcm9qZWN0cl90b2tlbl90ZXN0"),
            &tokens
        ));
    }

    #[test]
    fn rejects_unissued_tokens_and_spoofed_passwords() {
        let tokens = HashMap::new();
        assert!(!is_valid_xmpp_auth(
            Some("AGp1bmsAanVuay1wcm9qZWN0cl9vZmZsaW5lLWp1bms="),
            &tokens
        ));
        assert!(!is_valid_xmpp_auth(
            Some("AFByb2plY3RSVXNlcgBwcm9qZWN0cl90b2tlbl90ZXN0"),
            &tokens
        ));
    }

    #[test]
    fn rejects_expired_access_tokens() {
        let tokens = HashMap::from([("projectr_token_test".to_string(), 0)]);
        assert!(!is_valid_xmpp_auth(
            Some("AFByb2plY3RSVXNlcgBwcm9qZWN0cl90b2tlbl90ZXN0"),
            &tokens
        ));
    }

    #[test]
    fn parses_presence_and_bind_iq_stanzas() {
        let presence =
            parse_stanza("<presence to='alice@projectr.local' type='available'/>").unwrap();
        assert_eq!(presence.tag, "presence");
        assert_eq!(presence.to.as_deref(), Some("alice@projectr.local"));
        assert_eq!(presence.kind.as_deref(), Some("available"));

        let iq = "<iq type='set' id='bind_1'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><resource>V31_40</resource></bind></iq>";
        let stanza = parse_stanza(iq).unwrap();
        assert_eq!(stanza.tag, "iq");
        assert_eq!(stanza.id.as_deref(), Some("bind_1"));
        assert!(stanza.child_tags.iter().any(|c| c == "bind"));
        let reply = build_reply(&stanza, true, "V31_40", &HashMap::new(), false, None).unwrap();
        assert!(reply.contains("<bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'>"));
        assert!(reply.contains("ProjectR_OfflineUser@projectr.local/V31_40"));
    }

    #[test]
    fn builds_mcp_profile_updated_refresh_stanza() {
        let reason = "CustomShop_Updated & <test> > ok";
        let stanza = build_profile_refresh_stanza("acct_1", reason);
        assert!(stanza.contains("type=\"com.epicgames.mcp.profile_updated\""));
        assert!(stanza.contains("to=\"acct_1@projectr.local\""));
        assert!(stanza.contains("&amp;"));
        assert!(stanza.contains("&lt;test&gt;"));
        let body = stanza
            .split_once("<body>")
            .and_then(|(_, rest)| rest.split_once("</body>"))
            .map(|(body, _)| {
                body.replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&")
            })
            .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["profileId"], "athena");
        assert_eq!(parsed["refreshProfile"], true);
        assert_eq!(parsed["reason"], reason);
    }

    #[test]
    fn stream_open_and_auth_work_before_login_and_iq_needs_auth() {
        let tokens = RwLock::new(HashMap::from([(
            "projectr_token_test".to_string(),
            i64::MAX,
        )]));
        let mut authenticated = false;

        let opened = process_frame(
            "<open xmlns='urn:ietf:params:xml:ns:xmpp-framing'/>",
            &mut authenticated,
            "V31_40",
            &tokens,
            false,
        );
        assert!(!opened.disconnect);
        assert!(
            matches!(opened.actions.first(), Some(FrameAction::Reply(r)) if r.contains("<open "))
        );
        assert!(!authenticated);

        // A stanza before auth is still rejected and closes the stream.
        let denied = process_frame(
            "<iq type='get' id='bind_1'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'/></iq>",
            &mut authenticated,
            "V31_40",
            &tokens,
            false,
        );
        assert!(denied.disconnect);
        assert!(!authenticated);

        let authed = process_frame(
            "<auth mechanism='PLAIN'>AFByb2plY3RSVXNlcgBwcm9qZWN0cl90b2tlbl90ZXN0</auth>",
            &mut authenticated,
            "V31_40",
            &tokens,
            false,
        );
        assert!(authenticated);
        assert!(!authed.disconnect);
        assert!(
            matches!(authed.actions.first(), Some(FrameAction::Reply(r)) if r.contains("<success "))
        );

        let bind = process_frame(
            "<iq type='set' id='bind_2'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'/></iq>",
            &mut authenticated,
            "V31_40",
            &tokens,
            false,
        );
        assert!(!bind.disconnect);
        assert!(matches!(bind.actions.first(), Some(FrameAction::Reply(r)) if r.contains("<jid>")));
    }

    #[test]
    fn resolves_account_from_token_owner_and_returns_account_jid() {
        let tokens = RwLock::new(HashMap::from([(
            "projectr_token_test".to_string(),
            i64::MAX,
        )]));
        let owners = HashMap::from([("projectr_token_test".to_string(), "acct_alice".to_string())]);
        let auth_xml =
            "<auth mechanism='PLAIN'>AFByb2plY3RSVXNlcgBwcm9qZWN0cl90b2tlbl90ZXN0</auth>";
        assert_eq!(
            resolve_xmpp_account(
                Some("AFByb2plY3RSVXNlcgBwcm9qZWN0cl90b2tlbl90ZXN0"),
                &tokens.read().unwrap(),
                Some(&owners)
            ),
            Some("acct_alice".to_string())
        );
        assert_eq!(
            resolve_xmpp_account(
                Some("AFByb2plY3RSVXNlcgBwcm9qZWN0cl90b2tlbl90ZXN0"),
                &tokens.read().unwrap(),
                None
            ),
            Some("ProjectR_OfflineUser".to_string())
        );

        let mut authenticated = false;
        let mut account = None;
        let authed = process_frame_with_context(
            auth_xml,
            &mut authenticated,
            &mut account,
            "V31_40",
            &tokens,
            Some(&owners),
            false,
        );
        assert!(authenticated);
        assert_eq!(account.as_deref(), Some("acct_alice"));
        assert_eq!(authed.authenticated_account.as_deref(), Some("acct_alice"));
        assert!(matches!(
            authed.actions.first(),
            Some(FrameAction::Reply(reply)) if reply.contains("<success ")
        ));

        let bind = process_frame_with_context(
            "<iq type='set' id='bind_acct'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'/></iq>",
            &mut authenticated,
            &mut account,
            "V31_40",
            &tokens,
            Some(&owners),
            false,
        );
        assert!(matches!(
            bind.actions.first(),
            Some(FrameAction::Reply(reply)) if reply.contains("acct_alice@projectr.local/V31_40")
        ));
    }

    #[test]
    fn presence_stanza_emits_hub_update_and_hub_routes_messages() {
        let tokens = RwLock::new(HashMap::from([(
            "projectr_token_test".to_string(),
            i64::MAX,
        )]));
        let owners = HashMap::from([("projectr_token_test".to_string(), "acct_alice".to_string())]);
        let mut authenticated = false;
        let mut account = None;
        let _ = process_frame_with_context(
            "<auth mechanism='PLAIN'>AFByb2plY3RSVXNlcgBwcm9qZWN0cl90b2tlbl90ZXN0</auth>",
            &mut authenticated,
            &mut account,
            "V31_40",
            &tokens,
            Some(&owners),
            false,
        );
        let presence = process_frame_with_context(
            "<presence type='available'><show>chat</show><status>{\"Status\":\"In Game\"}</status></presence>",
            &mut authenticated,
            &mut account,
            "V31_40",
            &tokens,
            Some(&owners),
            false,
        );
        let update = presence.presence.expect("presence update");
        assert_eq!(update.account_id, "acct_alice");
        assert_eq!(update.jid, "acct_alice@projectr.local/V31_40");
        assert_eq!(update.show, "chat");
        assert!(update.raw_status.contains("In Game"));

        let hub = XmppHub::new();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        hub.register_session("acct_alice", tx.clone());
        assert!(hub.sessions.contains_key("acct_alice"));
        hub.update_presence(
            &update.account_id,
            &update.jid,
            &update.raw_status,
            &update.show,
        );
        let presence_msg = rx.try_recv().expect("hub presence delivery");
        assert!(presence_msg.contains("acct_alice@projectr.local/V31_40"));
        assert!(presence_msg.contains("In Game"));
        hub.send_profile_refresh("acct_alice", "athena");
        let refresh_msg = rx.try_recv().expect("hub profile refresh delivery");
        assert!(refresh_msg.contains("RefreshProfile"));
        assert!(hub.presences.contains_key("acct_alice"));

        // A reconnect replaces the sender; the old sender must not remove it.
        let (new_tx, mut new_rx) = mpsc::unbounded_channel::<String>();
        hub.register_session("acct_alice", new_tx.clone());
        hub.unregister_session("acct_alice", &tx);
        assert!(hub.sessions.contains_key("acct_alice"));
        hub.send_profile_refresh("acct_alice", "campaign");
        assert!(new_rx.try_recv().is_ok());
        hub.unregister_session("acct_alice", &new_tx);
        assert!(!hub.sessions.contains_key("acct_alice"));
        assert!(!hub.presences.contains_key("acct_alice"));
    }

    #[test]
    fn splits_packed_stanzas_and_relays_chat() {
        let frame = "<presence to='a@projectr.local'/><message to='b@projectr.local' type='chat'><body>hello</body></message>";
        let chunks = split_stanzas(frame);
        assert_eq!(chunks.len(), 2);
        let msg = parse_stanza(&chunks[1]).unwrap();
        assert_eq!(msg.tag, "message");
        assert_eq!(msg.text.as_deref(), Some("hello"));
        let reply = build_reply(&msg, true, "V31_40", &HashMap::new(), false, None).unwrap();
        assert!(reply.contains("to='b@projectr.local'"));
        assert!(reply.contains("<body>hello</body>"));
    }
}
