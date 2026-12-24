use futures_util::{SinkExt, StreamExt};
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};
use project_r_shared::is_private_lan_ipv4;
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, RwLock};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};

pub fn build_profile_refresh_stanza(account_id: &str, reason: &str) -> String {
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let to_jid = format!("{account_id}@projectr.local");
    let mut msg = BytesStart::new("message");
    msg.push_attribute(("from", "xmpp-admin@projectr.local"));
    msg.push_attribute(("to", to_jid.as_str()));
    msg.push_attribute(("type", "chat"));
    let _ = writer.write_event(Event::Start(msg));

    let _ = writer.write_event(Event::Start(BytesStart::new("body")));
    let payload = format!(
        "{{\"type\":\"com.epicgames.gift.received\",\"payload\":{{\"reason\":\"{reason}\",\"refreshProfile\":true}},\"timestamp\":\"{}\"}}",
        chrono::Utc::now().to_rfc3339()
    );
    let _ = writer.write_event(Event::Text(BytesText::new(&payload)));
    let _ = writer.write_event(Event::End(BytesEnd::new("body")));
    let _ = writer.write_event(Event::End(BytesEnd::new("message")));

    String::from_utf8(writer.into_inner().into_inner()).unwrap_or_default()
}

fn parse_stanza_action(xml_text: &str) -> Option<(String, Option<String>, Option<String>)> {
    let mut reader = Reader::from_str(xml_text);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut tag = None;
    let mut id = None;
    let mut text = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                if tag.is_none() {
                    tag = Some(String::from_utf8_lossy(e.name().as_ref()).to_string());
                }
                for attr in e.attributes().flatten() {
                    if attr.key.as_ref() == b"id" && id.is_none() {
                        id = Some(String::from_utf8_lossy(&attr.value).to_string());
                    }
                }
            }
            Ok(Event::Text(e)) => text = Some(e.unescape().unwrap_or_default().into_owned()),
            Ok(Event::Eof) => return tag.map(|tag| (tag, id, text)),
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
        if byte == b'=' { break; }
        let val = match byte {
            b'A'..=b'Z' => (byte - b'A') as u32,
            b'a'..=b'z' => (byte - b'a' + 26) as u32,
            b'0'..=b'9' => (byte - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | val as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

fn authenticate_xmpp_user(auth_text: Option<&str>, tokens: &HashMap<String, i64>) -> Option<String> {
    let raw = auth_text?;
    let decoded = decode_base64(raw)?;
    let mut fields = decoded.splitn(3, |byte| *byte == 0);
    let authzid = fields.next()?;
    let username = fields.next()?;
    let password = fields.next()?;
    if !authzid.is_empty() || username.is_empty() {
        return None;
    }
    let user_str = std::str::from_utf8(username).ok()?;
    if user_str != "ProjectRUser" && user_str != "ProjectR_OfflineUser" {
        return None;
    }
    let token = std::str::from_utf8(password).ok()?;
    let valid = tokens
        .get(token)
        .is_some_and(|expires_at| *expires_at > chrono::Utc::now().timestamp());
    valid.then(|| user_str.to_string())
}

#[cfg(test)]
fn is_valid_xmpp_auth(auth_text: Option<&str>, tokens: &HashMap<String, i64>) -> bool {
    authenticate_xmpp_user(auth_text, tokens).is_some()
}

fn build_presence_stanza(account_id: &str, resource: &str) -> String {
    let mut writer = Writer::new(Cursor::new(Vec::new()));
    let from_jid = format!("{account_id}@projectr.local/{resource}");
    let to_jid = format!("{account_id}@projectr.local");
    let mut pres = BytesStart::new("presence");
    pres.push_attribute(("from", from_jid.as_str()));
    pres.push_attribute(("to", to_jid.as_str()));
    let _ = writer.write_event(Event::Start(pres));
    let _ = writer.write_event(Event::Start(BytesStart::new("status")));
    let payload = format!(
        "{{\"Status\":\"Online\",\"SessionId\":\"projectr\",\"bHasVoiceSupport\":false,\"Timestamp\":\"{}\"}}",
        chrono::Utc::now().to_rfc3339()
    );
    let _ = writer.write_event(Event::Text(BytesText::new(&payload)));
    let _ = writer.write_event(Event::End(BytesEnd::new("status")));
    let _ = writer.write_event(Event::End(BytesEnd::new("presence")));
    String::from_utf8(writer.into_inner().into_inner()).unwrap_or_default()
}

async fn handle_xmpp_connection(
    stream: TcpStream,
    tx: broadcast::Sender<String>,
    mut refresh_rx: broadcast::Receiver<String>,
    allow_private_lan: bool,
    access_tokens: Arc<RwLock<HashMap<String, i64>>>,
) {
    let peer_is_allowed = stream.peer_addr().map(|addr| {
        let ip = addr.ip();
        ip.is_loopback() || (allow_private_lan && ip.is_ipv4() && is_private_lan_ipv4(&ip.to_string()))
    }).unwrap_or(false);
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
    let mut authenticated_user: Option<String> = None;

    loop {
        tokio::select! {
            inbound = read.next() => {
                match inbound {
                    Some(Ok(Message::Text(txt))) => {
                        if let Some((tag, id, auth_text)) = parse_stanza_action(&txt) {
                            let reply = match tag.as_str() {
                                "open" | "stream:stream" => {
                                    "<open xmlns='urn:ietf:params:xml:ns:xmpp-framing' from='projectr.local' id='projectr_xmpp_1' version='1.0'/>".to_string()
                                }
                                "auth" => {
                                    let authed = access_tokens
                                        .read()
                                        .ok()
                                        .and_then(|tokens| authenticate_xmpp_user(auth_text.as_deref(), &tokens));
                                    if let Some(user) = authed {
                                        authenticated_user = Some(user);
                                        "<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>".to_string()
                                    } else {
                                        "<failure xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><not-authorized/></failure>".to_string()
                                    }
                                }
                                "iq" => {
                                    let iq_id = id.unwrap_or_else(|| "iq_1".to_string());
                                    format!("<iq type='result' id='{iq_id}' from='projectr.local'/>")
                                }
                                "presence" => {
                                    if let Some(ref user) = authenticated_user {
                                        let stanza = build_presence_stanza(user, "ProjectR");
                                        let _ = tx.send(stanza.clone());
                                        stanza
                                    } else {
                                        String::new()
                                    }
                                }
                                _ => String::new(),
                            };
                            if !reply.is_empty() && write.send(Message::Text(reply)).await.is_err() {
                                break;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                    _ => {}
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
}

pub async fn run_xmpp_server(
    addr: String,
    tx: broadcast::Sender<String>,
    allow_private_lan: bool,
    access_tokens: Arc<RwLock<HashMap<String, i64>>>,
) -> Result<(), String> {
    let listener = TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("Failed to bind XMPP WebSocket on {addr}: {e}"))?;
    info!("[ProjectR-XMPP] Local XMPP WebSocket listening on ws://{addr}");

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let rx = tx.subscribe();
                let tx_clone = tx.clone();
                tokio::spawn(handle_xmpp_connection(
                    stream,
                    tx_clone,
                    rx,
                    allow_private_lan,
                    access_tokens.clone(),
                ));
            }
            Err(err) => {
                warn!("[ProjectR-XMPP] Accept error: {err}");
            }
        }

    }
}

#[cfg(test)]
mod tests {
    use super::is_valid_xmpp_auth;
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
}
