use project_r_shared::ProjectRConfig;
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn fetch_backend_health(addr: &str) -> Result<String, String> {
    let mut stream =
        TcpStream::connect(addr).map_err(|e| format!("Backend connect failed ({addr}): {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let req = format!("GET /health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Write failed: {e}"))?;
    let mut resp = String::new();
    stream
        .read_to_string(&mut resp)
        .map_err(|e| format!("Read failed: {e}"))?;
    Ok(resp)
}

fn build_rich_presence_payload(cfg: &ProjectRConfig, state_text: &str, details_text: &str) -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": std::process::id(),
            "activity": {
                "details": details_text,
                "state": state_text,
                "timestamps": { "start": ts },
                "assets": {
                    "large_image": "projectr_v31_40",
                    "large_text": format!("{} ({})", cfg.project.name, cfg.project.build_version)
                }
            }
        },
        "nonce": format!("projectr_{ts}")
    })
    .to_string()
}

#[cfg(windows)]
fn send_discord_ipc_frame(payload: &str) -> bool {
    use std::fs::OpenOptions;
    let Ok(mut pipe) = OpenOptions::new().read(true).write(true).open(r"\\.\pipe\discord-ipc-0") else {
        return false;
    };
    let bytes = payload.as_bytes();
    let mut frame = Vec::with_capacity(8 + bytes.len());
    frame.extend_from_slice(&(1u32).to_le_bytes()); // Frame opcode
    frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    frame.extend_from_slice(bytes);
    pipe.write_all(&frame).is_ok()
}

#[cfg(not(windows))]
fn send_discord_ipc_frame(_payload: &str) -> bool {
    false
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let once = args.iter().any(|a| a == "--once");

    let cfg = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
    let addr = cfg.http_addr();

    println!(
        "[ProjectR-Bot] Offline Rich Presence & Bot Companion started ({} v{})",
        cfg.project.name, cfg.project.build_version
    );

    let health_ok = fetch_backend_health(&addr).is_ok();
    let presence = build_rich_presence_payload(
        &cfg,
        if health_ok {
            "Offline Preservation Lobby (127.0.0.1)"
        } else {
            "Standby Mode"
        },
        "Chapter 5 Season 4 (v31.40)",
    );

    let ipc_sent = send_discord_ipc_frame(&presence);
    println!(
        "[ProjectR-Bot] Backend={} | DiscordIPC={}",
        if health_ok { "online" } else { "offline" },
        if ipc_sent { "connected" } else { "not_running" }
    );

    if once {
        return;
    }

    loop {
        std::thread::sleep(Duration::from_secs(15));
        let ok = fetch_backend_health(&addr).is_ok();
        let frame = build_rich_presence_payload(
            &cfg,
            if ok {
                "In Offline Match / Lobby"
            } else {
                "Awaiting Backend"
            },
            "Project R v31.40",
        );
        let _ = send_discord_ipc_frame(&frame);
    }
}
