use project_r_shared::ProjectRConfig;
use serde_json::json;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
struct BotRuntimeState {
    backend_online: bool,
    discord_connected: bool,
    active_version: String,
    vbucks: i64,
    progression_mode: String,
}

fn http_get_json(addr: &str, path: &str) -> Option<serde_json::Value> {
    let mut stream = TcpStream::connect(addr).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = String::new();
    stream.read_to_string(&mut resp).ok()?;
    let (_, body) = resp.split_once("\r\n\r\n")?;
    serde_json::from_str(body).ok()
}

fn build_rich_presence_payload(
    cfg: &ProjectRConfig,
    state_text: &str,
    details_text: &str,
    start_ts: u64,
) -> String {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": std::process::id(),
            "activity": {
                "details": details_text,
                "state": state_text,
                "timestamps": { "start": start_ts },
                "assets": {
                    "large_image": "projectr_logo",
                    "large_text": format!("{} ({})", cfg.project.name, cfg.project.build_version)
                }
            }
        },
        "nonce": format!("projectr_{start_ts}")
    })
    .to_string()
}

#[cfg(windows)]
struct DiscordIpcClient {
    pipe: std::fs::File,
}

#[cfg(windows)]
impl DiscordIpcClient {
    fn connect(client_id: &str) -> Option<Self> {
        use std::fs::OpenOptions;

        for idx in 0..10 {
            let pipe_path = format!(r"\\.\pipe\discord-ipc-{idx}");
            if let Ok(mut pipe) = OpenOptions::new().read(true).write(true).open(&pipe_path) {
                let handshake = json!({
                    "v": 1,
                    "client_id": client_id
                })
                .to_string();
                if Self::write_frame(&mut pipe, 0, &handshake).is_ok()
                    && Self::read_frame(&mut pipe).is_some()
                {
                    return Some(Self { pipe });
                }
            }
        }
        None
    }

    fn write_frame(pipe: &mut std::fs::File, opcode: u32, payload: &str) -> std::io::Result<()> {
        let bytes = payload.as_bytes();
        let mut frame = Vec::with_capacity(8 + bytes.len());
        frame.extend_from_slice(&opcode.to_le_bytes());
        frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        frame.extend_from_slice(bytes);
        pipe.write_all(&frame)?;
        pipe.flush()
    }

    fn read_frame(pipe: &mut std::fs::File) -> Option<String> {
        let mut header = [0u8; 8];
        pipe.read_exact(&mut header).ok()?;
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if len > 1024 * 1024 {
            return None;
        }
        let mut buf = vec![0u8; len];
        pipe.read_exact(&mut buf).ok()?;
        Some(String::from_utf8_lossy(&buf).to_string())
    }

    fn set_activity(&mut self, payload: &str) -> bool {
        if Self::write_frame(&mut self.pipe, 1, payload).is_err() {
            return false;
        }
        let _ = Self::read_frame(&mut self.pipe);
        true
    }
}

fn spawn_bot_status_server(port: u16, shared: Arc<Mutex<BotRuntimeState>>) {
    std::thread::spawn(move || {
        let addr = format!("127.0.0.1:{port}");
        let Ok(listener) = TcpListener::bind(&addr) else {
            return;
        };
        for mut stream in listener.incoming().flatten() {
            let mut req_buf = [0u8; 1024];
            let _ = stream.read(&mut req_buf);
            let snapshot = shared
                .lock()
                .map(|g| {
                    json!({
                        "status": "ok",
                        "bot": "ProjectR-Bot",
                        "backendOnline": g.backend_online,
                        "discordConnected": g.discord_connected,
                        "activeVersion": g.active_version,
                        "vbucks": g.vbucks,
                        "progressionMode": g.progression_mode
                    })
                    .to_string()
                })
                .unwrap_or_else(|_| "{}".to_string());
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                snapshot.len(),
                snapshot
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let once = args.iter().any(|a| a == "--once");

    let cfg = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
    let http_addr = cfg.http_addr();
    let admin_addr = cfg.admin_addr();
    let start_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let shared = Arc::new(Mutex::new(BotRuntimeState {
        backend_online: false,
        discord_connected: false,
        active_version: cfg.project.build_version.clone(),
        vbucks: cfg.economy.starting_vbucks,
        progression_mode: "unlock_all".to_string(),
    }));

    if !once {
        spawn_bot_status_server(cfg.discord.ipc_port, shared.clone());
    }

    println!(
        "[ProjectR-Bot] Offline Discord Rich Presence & Companion started (127.0.0.1:{})",
        cfg.discord.ipc_port
    );

    #[cfg(windows)]
    let mut ipc_client: Option<DiscordIpcClient> = if cfg.discord.enabled {
        DiscordIpcClient::connect(&cfg.discord.client_id)
    } else {
        None
    };

    loop {
        let health = http_get_json(&http_addr, "/health");
        let vault = http_get_json(&admin_addr, "/api/projectr/admin/vault");

        let active_ver = health
            .as_ref()
            .and_then(|v| v["version"].as_str())
            .unwrap_or(&cfg.project.build_version)
            .to_string();
        let vbucks = vault
            .as_ref()
            .and_then(|v| v["vbucks"].as_i64())
            .unwrap_or(cfg.economy.starting_vbucks);
        let mode = vault
            .as_ref()
            .and_then(|v| v["progression_mode"].as_str())
            .unwrap_or("unlock_all")
            .to_string();

        let details = format!("Offline Preservation • v{active_ver}");
        let state_text = if health.is_some() {
            format!("Lobby / Match • {vbucks} V-Bucks ({mode})")
        } else {
            "Standby — Waiting for Backend".to_string()
        };
        let payload = build_rich_presence_payload(&cfg, &state_text, &details, start_ts);

        let mut discord_ok = false;
        #[cfg(windows)]
        {
            if cfg.discord.enabled {
                if ipc_client.is_none() {
                    ipc_client = DiscordIpcClient::connect(&cfg.discord.client_id);
                }
                if let Some(ref mut client) = ipc_client {
                    discord_ok = client.set_activity(&payload);
                    if !discord_ok {
                        ipc_client = None;
                    }
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = payload;
        }

        if let Ok(mut guard) = shared.lock() {
            guard.backend_online = health.is_some();
            guard.discord_connected = discord_ok;
            guard.active_version = active_ver;
            guard.vbucks = vbucks;
            guard.progression_mode = mode;
        }

        if once {
            println!(
                "[ProjectR-Bot] Backend={} | DiscordIPC={}",
                if health.is_some() { "online" } else { "offline" },
                if discord_ok { "connected" } else { "not_running" }
            );
            return;
        }

        std::thread::sleep(Duration::from_secs(cfg.discord.presence_update_secs.max(5)));
    }
}
