use futures_util::{SinkExt, StreamExt};
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};
use std::io::Cursor;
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

fn parse_stanza_action(xml_text: &str) -> Option<(String, Option<String>)> {
    let mut reader = Reader::from_str(xml_text);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                let mut id = None;
                for attr in e.attributes().flatten() {
                    if attr.key.as_ref() == b"id" {
                        id = Some(String::from_utf8_lossy(&attr.value).to_string());
                    }
                }
                return Some((tag, id));
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }
}

async fn handle_xmpp_connection(
    stream: TcpStream,
    mut refresh_rx: broadcast::Receiver<String>,
) {
    let ws = match tokio_tungstenite::accept_async(stream).await {
        Ok(ws) => ws,
        Err(err) => {
            warn!("[ProjectR-XMPP] WebSocket handshake failed: {err}");
            return;
        }
    };

    let (mut write, mut read) = ws.split();

    loop {
        tokio::select! {
            inbound = read.next() => {
                match inbound {
                    Some(Ok(Message::Text(txt))) => {
                        if let Some((tag, id)) = parse_stanza_action(&txt) {
                            let reply = match tag.as_str() {
                                "open" | "stream:stream" => {
                                    "<open xmlns='urn:ietf:params:xml:ns:xmpp-framing' from='projectr.local' id='projectr_xmpp_1' version='1.0'/>".to_string()
                                }
                                "auth" => {
                                    "<success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>".to_string()
                                }
                                "iq" => {
                                    let iq_id = id.unwrap_or_else(|| "iq_1".to_string());
                                    format!("<iq type='result' id='{iq_id}' from='projectr.local'/>")
                                }
                                "presence" => {
                                    "<presence from='ProjectR_OfflineUser@projectr.local/V31_40' to='ProjectR_OfflineUser@projectr.local'/>".to_string()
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

pub async fn run_xmpp_server(addr: String, tx: broadcast::Sender<String>) -> Result<(), String> {
    let listener = TcpListener::bind(&addr)
        .await
        .map_err(|e| format!("Failed to bind XMPP WebSocket on {addr}: {e}"))?;
    info!("[ProjectR-XMPP] Local XMPP WebSocket listening on ws://{addr}");

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let rx = tx.subscribe();
                tokio::spawn(handle_xmpp_connection(stream, rx));
            }
            Err(err) => {
                warn!("[ProjectR-XMPP] Accept error: {err}");
            }
        }
    }
}
