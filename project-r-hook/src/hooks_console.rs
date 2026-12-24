//! Console command bridge.
//!
//! The Rust backend queues console and sandbox commands from the portal,
//! launcher, or local scripts. While the game runs, the hook polls
//! `GET /api/projectr/console/next`, splits the command line, calls
//! `ProjectR_GS_ApplyHostCommand` in `ProjectR_GS.dll`, and posts the result to
//! `POST /api/projectr/console/result`.
//!
//! The hook and the game server DLL must be loaded in the same game process.
//! Real-game execution is not verified in this build environment.

use serde::Deserialize;

pub const POLL_INTERVAL_MS: u64 = 250;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedCommand {
    pub id: String,
    #[serde(default)]
    pub seq: u64,
    pub command: String,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Deserialize)]
struct NextEnvelope {
    command: Option<ClaimedCommand>,
}

/// Parse the JSON body from `/api/projectr/console/next`. Returns `None` for
/// an empty queue, invalid JSON, or a command with no id or text.
pub fn parse_next_body(body: &str) -> Option<ClaimedCommand> {
    let envelope: NextEnvelope = serde_json::from_str(body).ok()?;
    envelope
        .command
        .filter(|c| !c.id.trim().is_empty() && !c.command.trim().is_empty())
}

/// Split an HTTP/1.x response into status code and body. Supports both
/// `Content-Length` and chunked bodies.
pub fn parse_http_response(raw: &[u8]) -> (u16, String) {
    let Some(split) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return (0, String::new());
    };
    let head = String::from_utf8_lossy(&raw[..split]);
    let body_bytes = &raw[split + 4..];
    let status = head
        .lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let chunked = head.lines().any(|line| {
        line.to_ascii_lowercase().starts_with("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });
    let body = if chunked {
        decode_chunked(body_bytes)
    } else {
        body_bytes.to_vec()
    };
    (status, String::from_utf8_lossy(&body).trim().to_string())
}

fn decode_chunked(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < input.len() {
        let Some(rel) = input[index..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let line = String::from_utf8_lossy(&input[index..index + rel]);
        let size =
            usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        index += rel + 2;
        if size == 0 {
            break;
        }
        if index + size > input.len() {
            out.extend_from_slice(&input[index..]);
            break;
        }
        out.extend_from_slice(&input[index..index + size]);
        index += size;
        if input.get(index..index + 2) == Some(b"\r\n") {
            index += 2;
        }
    }
    out
}

/// Split a command line into the first token and the remaining argument text.
/// A leading `!` is removed because `ApplyHostCommand` treats both forms alike.
pub fn split_command_line(line: &str) -> (String, String) {
    let trimmed = line.trim();
    let trimmed = trimmed.strip_prefix('!').unwrap_or(trimmed).trim_start();
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let command = parts.next().unwrap_or("").trim().to_string();
    let argument = parts.next().unwrap_or("").trim().to_string();
    (command, argument)
}

pub fn build_result_json(id: &str, ok: bool, message: &str) -> String {
    serde_json::json!({
        "id": id,
        "ok": ok,
        "message": message,
    })
    .to_string()
}

#[cfg(windows)]
pub mod win {
    use super::*;
    use std::ffi::CString;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;
    use windows::core::PCSTR;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    static BRIDGE_STOP: AtomicBool = AtomicBool::new(false);
    static BRIDGE_RUNNING: AtomicBool = AtomicBool::new(false);

    type ApplyHostCommandFn =
        unsafe extern "C" fn(*const std::ffi::c_char, *const std::ffi::c_char) -> bool;

    /// Start the background poll loop. Safe to call more than once.
    pub fn start_console_bridge() {
        if BRIDGE_RUNNING.swap(true, Ordering::SeqCst) {
            return;
        }
        BRIDGE_STOP.store(false, Ordering::SeqCst);
        thread::spawn(|| {
            while !BRIDGE_STOP.load(Ordering::Relaxed) {
                if let Some(claimed) = poll_next() {
                    let (ok, message) = execute_in_game(&claimed.command);
                    post_result(&claimed.id, ok, &message);
                    // Check again right away so queued scripts drain quickly.
                    continue;
                }
                thread::sleep(Duration::from_millis(POLL_INTERVAL_MS));
            }
            BRIDGE_RUNNING.store(false, Ordering::SeqCst);
        });
    }

    pub fn stop_console_bridge() {
        BRIDGE_STOP.store(true, Ordering::SeqCst);
    }

    fn http_roundtrip(method: &str, path: &str, json_body: Option<&str>) -> Option<(u16, String)> {
        let port = crate::hooks_network::backend_http_port();
        let addr: SocketAddr = format!("127.0.0.1:{port}").parse().ok()?;
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(80)).ok()?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
        let body = json_body.unwrap_or("");
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json\r\n"
        );
        if !body.is_empty() {
            request.push_str("Content-Type: application/json\r\n");
            request.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        request.push_str("\r\n");
        request.push_str(body);
        stream.write_all(request.as_bytes()).ok()?;
        stream.flush().ok()?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).ok()?;
        Some(parse_http_response(&raw))
    }

    fn poll_next() -> Option<ClaimedCommand> {
        let (status, body) = http_roundtrip("GET", "/api/projectr/console/next", None)?;
        if status != 200 {
            return None;
        }
        parse_next_body(&body)
    }

    fn post_result(id: &str, ok: bool, message: &str) {
        let body = build_result_json(id, ok, message);
        let _ = http_roundtrip("POST", "/api/projectr/console/result", Some(&body));
    }

    /// Send one command line to `ProjectR_GS.dll` in this process.
    pub fn execute_in_game(line: &str) -> (bool, String) {
        let (command, argument) = split_command_line(line);
        if command.is_empty() {
            return (false, "Empty console command.".to_string());
        }
        // StartRecordingReplay / StopRecordingReplay / replay CVars are always
        // forwarded; anti-cheat and MCP profile flags never filter them here.
        let replay_command = crate::hooks_replays::is_allowed_replay_function(&command);
        let display = if argument.is_empty() {
            command.clone()
        } else {
            format!("{command} {argument}")
        };
        let (Ok(c_command), Ok(c_argument)) = (CString::new(command), CString::new(argument))
        else {
            return (false, "Command contains a NUL byte.".to_string());
        };
        unsafe {
            let Ok(module) = GetModuleHandleA(PCSTR(b"ProjectR_GS.dll\0".as_ptr())) else {
                return (
                    false,
                    "ProjectR_GS.dll is not loaded in this game process.".to_string(),
                );
            };
            let Some(apply_addr) =
                GetProcAddress(module, PCSTR(b"ProjectR_GS_ApplyHostCommand\0".as_ptr()))
            else {
                return (
                    false,
                    "ProjectR_GS.dll has no ProjectR_GS_ApplyHostCommand export.".to_string(),
                );
            };
            let apply: ApplyHostCommandFn = std::mem::transmute(apply_addr);
            let ok = apply(c_command.as_ptr(), c_argument.as_ptr());
            if ok {
                (true, format!("Applied in ProjectR_GS: {display}"))
            } else if replay_command {
                (
                    false,
                    format!("ProjectR_GS rejected replay command '{display}'. Replay recording may be disabled or no match is running."),
                )
            } else {
                (
                    false,
                    format!("ProjectR_GS rejected '{display}'. Check the arguments and the active game session."),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_next_response_and_empty_queue() {
        let body = r#"{"command":{"id":"abc","seq":7,"command":"spawnboss Boss_Titan","source":"portal","status":"dispatched"}}"#;
        let claimed = parse_next_body(body).expect("valid command");
        assert_eq!(claimed.id, "abc");
        assert_eq!(claimed.seq, 7);
        assert_eq!(claimed.command, "spawnboss Boss_Titan");
        assert_eq!(claimed.source, "portal");
        assert!(parse_next_body(r#"{"command":null}"#).is_none());
        assert!(parse_next_body("").is_none());
        assert!(parse_next_body(r#"{"command":{"id":"","command":"god"}}"#).is_none());
        assert!(parse_next_body(r#"{"command":{"id":"x","command":"  "}}"#).is_none());
    }

    #[test]
    fn splits_command_lines_like_the_game_server() {
        assert_eq!(
            split_command_line("spawnboss Boss_Titan"),
            ("spawnboss".to_string(), "Boss_Titan".to_string())
        );
        assert_eq!(
            split_command_line("!god"),
            ("god".to_string(), String::new())
        );
        assert_eq!(
            split_command_line("  cheatscript god; infammo  "),
            ("cheatscript".to_string(), "god; infammo".to_string())
        );
        assert_eq!(
            split_command_line("giveweapon WID_Assault_Auto_Athena_SR 2"),
            (
                "giveweapon".to_string(),
                "WID_Assault_Auto_Athena_SR 2".to_string()
            )
        );
        assert_eq!(split_command_line("   "), (String::new(), String::new()));
    }

    #[test]
    fn parses_http_plain_and_chunked_responses() {
        let (status, body) = parse_http_response(
            b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 11\r\n\r\n{\"ok\":true}",
        );
        assert_eq!(status, 200);
        assert_eq!(body, r#"{"ok":true}"#);

        let (status, body) = parse_http_response(b"HTTP/1.1 204 No Content\r\n\r\n");
        assert_eq!(status, 204);
        assert_eq!(body, "");

        let (status, body) = parse_http_response(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n",
        );
        assert_eq!(status, 200);
        assert_eq!(body, "hello world");

        let (status, body) = parse_http_response(b"garbage");
        assert_eq!(status, 0);
        assert_eq!(body, "");
    }

    #[test]
    fn result_json_escapes_values() {
        let raw = build_result_json("id-1", false, "bad \"quote\"\nline");
        let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value["id"], "id-1");
        assert_eq!(value["ok"], false);
        assert_eq!(value["message"], "bad \"quote\"\nline");
    }
}
