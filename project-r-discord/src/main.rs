use futures_util::{SinkExt, StreamExt};
use project_r_shared::{
    generate_device_engine_ini, is_private_lan_ipv4, is_supported_build_version, ProjectRConfig,
    TargetDevicePlatform,
};
use reqwest::Client;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const DISCORD_API_BASE: &str = "https://discord.com/api/v10";
const DISCORD_GATEWAY_URL: &str = "wss://gateway.discord.gg/?v=10&encoding=json";

#[derive(Clone)]
struct BotRuntimeState {
    backend_online: bool,
    discord_ipc_connected: bool,
    discord_gateway_online: bool,
    active_version: String,
    vbucks: i64,
    progression_mode: String,
    registered_commands: usize,
}

fn http_get_json_sync(addr: &str, path: &str) -> Option<Value> {
    let mut stream = if let Ok(sock_addr) = addr.parse::<SocketAddr>() {
        TcpStream::connect_timeout(&sock_addr, Duration::from_millis(250)).ok()?
    } else {
        TcpStream::connect(addr).ok()?
    };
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
                        "discordConnected": g.discord_ipc_connected || g.discord_gateway_online,
                        "discordIpcConnected": g.discord_ipc_connected,
                        "discordGatewayOnline": g.discord_gateway_online,
                        "registeredCommands": g.registered_commands,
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

fn slash_command_definitions() -> Value {
    json!([
        {
            "name": "status",
            "description": "Show live Project R backend, active Fortnite season, and launcher status",
            "type": 1
        },
        {
            "name": "season",
            "description": "Switch the active Project R Fortnite build version (1.0.0 - 31.40)",
            "type": 1,
            "options": [{
                "name": "version",
                "description": "Target build version <= 31.40 (e.g. 31.40, 14.60, 12.61, 8.51, 3.50)",
                "type": 3,
                "required": true
            }]
        },
        {
            "name": "launcher",
            "description": "Control or check ProjectR-Launcher.exe session, playlist, and AI bots",
            "type": 1,
            "options": [
                {
                    "name": "action",
                    "description": "Action to send to ProjectR-Launcher.exe",
                    "type": 3,
                    "required": true,
                    "choices": [
                        { "name": "Status", "value": "status" },
                        { "name": "Prepare Build Folder", "value": "prepare" },
                        { "name": "Launch Game Session", "value": "launch" },
                        { "name": "Stop Game Session", "value": "stop" }
                    ]
                },
                {
                    "name": "playlist",
                    "description": "Game mode / playlist ID",
                    "type": 3,
                    "required": false,
                    "choices": [
                        { "name": "Battle Royale (Solo)", "value": "Playlist_DefaultSolo" },
                        { "name": "Zero Build (Solo)", "value": "Playlist_NoBuildBR_Solo" },
                        { "name": "Reload (Solo)", "value": "Playlist_BlastBerry_Solo" },
                        { "name": "Reload (Squads)", "value": "Playlist_BlastBerry_Squads" },
                        { "name": "Party Royale", "value": "Playlist_Papaya" },
                        { "name": "Creative", "value": "Playlist_PlaygroundV2" },
                        { "name": "Save the World (Twine Peaks)", "value": "Playlist_Campaign_TwinePeaks" }
                    ]
                },
                {
                    "name": "bots",
                    "description": "AI Bot Fill count (0 - 99)",
                    "type": 4,
                    "required": false,
                    "min_value": 0,
                    "max_value": 99
                },
                {
                    "name": "version",
                    "description": "Optional build version override (<= 31.40)",
                    "type": 3,
                    "required": false
                }
            ]
        },
        {
            "name": "locker",
            "description": "Toggle between 100% Unlock All and Progression mode",
            "type": 1,
            "options": [{
                "name": "mode",
                "description": "Locker progression mode",
                "type": 3,
                "required": true,
                "choices": [
                    { "name": "Unlock All (Alpha through v31.40)", "value": "unlock_all" },
                    { "name": "Progression Mode", "value": "progression" }
                ]
            }]
        },
        {
            "name": "grant",
            "description": "Grant a Fortnite cosmetic or item template ID to your offline locker",
            "type": 1,
            "options": [{
                "name": "template_id",
                "description": "Example: AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider",
                "type": 3,
                "required": true
            }]
        },
        {
            "name": "vbucks",
            "description": "Set your offline Project R V-Bucks balance",
            "type": 1,
            "options": [{
                "name": "amount",
                "description": "V-Bucks balance (0 - 1,000,000)",
                "type": 4,
                "required": true,
                "min_value": 0,
                "max_value": 1000000
            }]
        },
        {
            "name": "peely",
            "description": "Set Solid Gold Peely (to Level 350) or Scratched 8-Ball corruption %",
            "type": 1,
            "options": [
                {
                    "name": "skin",
                    "description": "Target progressive skin",
                    "type": 3,
                    "required": true,
                    "choices": [
                        { "name": "Golden Peely", "value": "peely" },
                        { "name": "Scratched 8-Ball", "value": "8ball" }
                    ]
                },
                {
                    "name": "percent",
                    "description": "Completion percentage (0 - 100)",
                    "type": 4,
                    "required": true,
                    "min_value": 0,
                    "max_value": 100
                }
            ]
        },
        {
            "name": "shop",
            "description": "View today's 24h ProjectR-ShopAI rotation or force a refresh",
            "type": 1,
            "options": [{
                "name": "rotate",
                "description": "Force a new 24h AI Item Shop rotation",
                "type": 5,
                "required": false
            }]
        },
        {
            "name": "stw",
            "description": "List playable Save the World missions (Stonewood through Twine Peaks PL 145)",
            "type": 1
        },
        {
            "name": "shield",
            "description": "Inspect ProjectR-Shield integrity and loopback endpoint bindings",
            "type": 1
        },
        {
            "name": "platform",
            "description": "Configure target device (Linux, Mac M1-M6+, Xbox Dev Mode, PS5, Laptop, Handheld)",
            "type": 1,
            "options": [
                {
                    "name": "device",
                    "description": "Target device profile",
                    "type": 3,
                    "required": true,
                    "choices": [
                        { "name": "Windows Desktop (x64)", "value": "windows_desktop" },
                        { "name": "Gaming Laptop (144Hz+ DX12)", "value": "gaming_laptop" },
                        { "name": "Windows Handheld (ROG Ally / Legion Go / Claw)", "value": "handheld_windows" },
                        { "name": "Linux Desktop (Ubuntu / Fedora / Arch / Proton)", "value": "linux_desktop" },
                        { "name": "Steam Deck / Linux Handheld (SteamOS)", "value": "handheld_linux" },
                        { "name": "Mac (Apple Silicon M1-M6+ & Intel)", "value": "mac_apple" },
                        { "name": "Xbox Dev Mode (Series X|S / One)", "value": "xbox_dev_mode" },
                        { "name": "Jailbroken PS5 (etaHEN / kstuff + Itemzflow)", "value": "ps5_jailbroken" }
                    ]
                },
                {
                    "name": "host_ip",
                    "description": "Private LAN IP of host Mac/PC (e.g. 192.168.1.50) for Xbox Dev Mode or PS5",
                    "type": 3,
                    "required": false
                }
            ]
        }
    ])
}

fn opt_str<'a>(options: &'a [Value], key: &str) -> Option<&'a str> {
    options
        .iter()
        .find(|o| o["name"].as_str() == Some(key))
        .and_then(|o| o["value"].as_str())
}

fn opt_i64(options: &[Value], key: &str) -> Option<i64> {
    options
        .iter()
        .find(|o| o["name"].as_str() == Some(key))
        .and_then(|o| o["value"].as_i64())
}

fn opt_bool(options: &[Value], key: &str) -> Option<bool> {
    options
        .iter()
        .find(|o| o["name"].as_str() == Some(key))
        .and_then(|o| o["value"].as_bool())
}

async fn execute_slash_command(
    client: &Client,
    cfg: &ProjectRConfig,
    command_name: &str,
    options: &[Value],
    invoker: &str,
) -> (String, String, u32) {
    let http_base = format!("http://{}", cfg.http_addr());
    let admin_base = format!("http://{}", cfg.admin_addr());
    const COLOR_GOLD: u32 = 0xF59E0B;
    const COLOR_GREEN: u32 = 0x16A34A;
    const COLOR_RED: u32 = 0xDC2626;

    match command_name {
        "status" => {
            let health = client.get(format!("{http_base}/health")).send().await;
            let vault = client
                .get(format!("{admin_base}/api/projectr/admin/vault"))
                .send()
                .await;
            let launcher = client
                .get(format!("{admin_base}/api/projectr/launcher/remote"))
                .send()
                .await;

            match health {
                Ok(resp) if resp.status().is_success() => {
                    let h: Value = resp.json().await.unwrap_or_default();
                    let v: Value = match vault {
                        Ok(vr) if vr.status().is_success() => vr.json().await.unwrap_or_default(),
                        _ => Value::Null,
                    };
                    let l: Value = match launcher {
                        Ok(lr) if lr.status().is_success() => lr.json().await.unwrap_or_default(),
                        _ => Value::Null,
                    };
                    let ver = h["version"].as_str().unwrap_or(&cfg.project.build_version);
                    let vbucks = v["vbucks"].as_i64().unwrap_or(cfg.economy.starting_vbucks);
                    let mode = v["progression_mode"].as_str().unwrap_or("unlock_all");
                    let session_on = l["session_active"].as_bool().unwrap_or(false);
                    let playlist = l["playlist_id"].as_str().unwrap_or("Playlist_DefaultSolo");
                    let bots = l["bot_count"].as_u64().unwrap_or(99);
                    (
                        format!("Project R Online — v{ver}"),
                        format!(
                            "**Backend:** `127.0.0.1:{}` (Online)\n**GameServer:** `127.0.0.1:{}` (`{} Hz`)\n**Launcher Session:** `{}`\n**Playlist / Bots:** `{playlist}` (`{bots}` AI bots)\n**Locker Mode:** `{mode}`\n**V-Bucks:** `{vbucks}`",
                            cfg.network.http_eos_port,
                            cfg.network.gameserver_udp_port,
                            cfg.network.net_tick_rate,
                            if session_on { "Running" } else { "Standby" }
                        ),
                        COLOR_GREEN,
                    )
                }
                _ => (
                    "Project R Backend Offline".to_string(),
                    "Start `ProjectR-Backend.exe` or `ProjectR-Launcher.exe` on Windows to connect `127.0.0.1:3551`.".to_string(),
                    COLOR_RED,
                ),
            }
        }
        "season" => {
            let version = opt_str(options, "version").unwrap_or("31.40").trim();
            if !is_supported_build_version(version) {
                return (
                    "Unsupported Season".to_string(),
                    format!("Version `{version}` is above the maximum supported `31.40`."),
                    COLOR_RED,
                );
            }
            match client
                .post(format!("{admin_base}/api/projectr/admin/season"))
                .json(&json!({ "build_version": version }))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => {
                    let body: Value = r.json().await.unwrap_or_default();
                    (
                        format!("Switched Active Season to v{version}"),
                        format!(
                            "Calendar & Athena profile updated to Season `{}` (`v{version}`).",
                            body["seasonNum"].as_u64().unwrap_or(31)
                        ),
                        COLOR_GREEN,
                    )
                }
                Ok(r) => (
                    "Season Switch Failed".to_string(),
                    format!("Backend returned HTTP {}", r.status()),
                    COLOR_RED,
                ),
                Err(e) => (
                    "Backend Unreachable".to_string(),
                    format!("Could not reach Admin API on 127.0.0.1:{}: {e}", cfg.network.admin_api_port),
                    COLOR_RED,
                ),
            }
        }
        "launcher" => {
            let action = opt_str(options, "action").unwrap_or("status");
            if action == "status" {
                match client
                    .get(format!("{admin_base}/api/projectr/launcher/remote"))
                    .send()
                    .await
                {
                    Ok(r) if r.status().is_success() => {
                        let s: Value = r.json().await.unwrap_or_default();
                        return (
                            "ProjectR-Launcher Status".to_string(),
                            format!(
                                "**Session Active:** `{}`\n**Version:** `v{}`\n**Playlist:** `{}`\n**AI Bot Fill:** `{}`\n**Pending Action:** `{}`",
                                s["session_active"].as_bool().unwrap_or(false),
                                s["build_version"].as_str().unwrap_or("31.40"),
                                s["playlist_id"].as_str().unwrap_or("Playlist_DefaultSolo"),
                                s["bot_count"].as_u64().unwrap_or(99),
                                s["pending_action"].as_str().unwrap_or("none")
                            ),
                            COLOR_GOLD,
                        );
                    }
                    _ => {
                        return (
                            "Launcher Status Unavailable".to_string(),
                            "Start `ProjectR-Backend.exe` and `ProjectR-Launcher.exe` first.".to_string(),
                            COLOR_RED,
                        );
                    }
                }
            }

            let playlist_opt = opt_str(options, "playlist");
            let bots_opt = opt_i64(options, "bots").map(|b| b.clamp(0, 99) as u32);
            let ver_opt = opt_str(options, "version").map(|v| v.trim().to_string());
            if let Some(ref v) = ver_opt {
                if !is_supported_build_version(v) {
                    return (
                        "Unsupported Build Version".to_string(),
                        format!("Version `{v}` exceeds maximum supported `31.40`."),
                        COLOR_RED,
                    );
                }
            }
            let payload = json!({
                "action": action,
                "playlist_id": playlist_opt,
                "bot_count": bots_opt,
                "build_version": ver_opt,
                "requested_by": invoker
            });
            match client
                .post(format!("{admin_base}/api/projectr/launcher/remote"))
                .json(&payload)
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => {
                    let s: Value = r.json().await.unwrap_or_default();
                    (
                        format!("Launcher Action Queued: {action}"),
                        format!(
                            "Sent `{action}` to `ProjectR-Launcher.exe` (Version `v{}`, Playlist `{}`, Bots `{}`).",
                            s["build_version"].as_str().unwrap_or("31.40"),
                            s["playlist_id"].as_str().unwrap_or("Playlist_DefaultSolo"),
                            s["bot_count"].as_u64().unwrap_or(99)
                        ),
                        COLOR_GREEN,
                    )
                }
                Ok(r) => (
                    "Launcher Command Rejected".to_string(),
                    format!("Backend returned HTTP {}", r.status()),
                    COLOR_RED,
                ),
                Err(e) => (
                    "Backend Offline".to_string(),
                    format!("Start `ProjectR-Launcher.exe` & `ProjectR-Backend.exe`: {e}"),
                    COLOR_RED,
                ),
            }
        }
        "locker" => {
            let mode = opt_str(options, "mode").unwrap_or("unlock_all");
            match client
                .post(format!("{admin_base}/api/projectr/admin/mode"))
                .json(&json!({ "progression_mode": mode }))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => {
                    let body: Value = r.json().await.unwrap_or_default();
                    (
                        format!("Locker Mode Updated: {mode}"),
                        format!(
                            "Athena items synced (`{}` unlocked items). Live XMPP refresh pushed.",
                            body["athenaItemCount"].as_u64().unwrap_or(0)
                        ),
                        COLOR_GREEN,
                    )
                }
                Ok(r) => (
                    "Locker Mode Error".to_string(),
                    format!("HTTP {}", r.status()),
                    COLOR_RED,
                ),
                Err(e) => ("Backend Offline".to_string(), format!("{e}"), COLOR_RED),
            }
        }
        "grant" => {
            let tid = opt_str(options, "template_id").unwrap_or("").trim();
            if tid.is_empty() || tid.len() > 160 {
                return (
                    "Invalid Template ID".to_string(),
                    "Provide a valid Fortnite template ID like `AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider`.".to_string(),
                    COLOR_RED,
                );
            }
            match client
                .post(format!("{admin_base}/api/projectr/admin/locker/grant"))
                .json(&json!({ "template_id": tid }))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => (
                    "Cosmetic Granted".to_string(),
                    format!("Granted `{tid}` to your offline Locker with live XMPP refresh."),
                    COLOR_GREEN,
                ),
                Ok(r) => ("Grant Failed".to_string(), format!("HTTP {}", r.status()), COLOR_RED),
                Err(e) => ("Backend Offline".to_string(), format!("{e}"), COLOR_RED),
            }
        }
        "vbucks" => {
            let amount = opt_i64(options, "amount").unwrap_or(13500).clamp(0, 1_000_000);
            match client
                .post(format!("{admin_base}/api/projectr/admin/locker/set_vbucks"))
                .json(&json!({ "amount": amount }))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => (
                    "V-Bucks Updated".to_string(),
                    format!("Offline balance set to **{amount} V-Bucks**."),
                    COLOR_GREEN,
                ),
                Ok(r) => ("Update Failed".to_string(), format!("HTTP {}", r.status()), COLOR_RED),
                Err(e) => ("Backend Offline".to_string(), format!("{e}"), COLOR_RED),
            }
        }
        "peely" => {
            let skin = opt_str(options, "skin").unwrap_or("peely");
            let pct = opt_i64(options, "percent").unwrap_or(100).clamp(0, 100) as u32;
            let (tid, level, label) = if skin == "8ball" {
                (
                    "AthenaCharacter:CID_563_Athena_Commando_M_8Ball",
                    pct,
                    "Scratched 8-Ball",
                )
            } else {
                (
                    "AthenaCharacter:CID_694_Athena_Commando_M_BananaAgent_Gold",
                    (pct * 350) / 100,
                    "Solid Gold Peely",
                )
            };
            match client
                .post(format!(
                    "{admin_base}/api/projectr/admin/locker/progressive_level"
                ))
                .json(&json!({ "template_id": tid, "level": level }))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => (
                    format!("{label} Updated"),
                    format!("Set **{label}** to **{pct}%** (Level `{level}`)."),
                    COLOR_GREEN,
                ),
                Ok(r) => ("Update Failed".to_string(), format!("HTTP {}", r.status()), COLOR_RED),
                Err(e) => ("Backend Offline".to_string(), format!("{e}"), COLOR_RED),
            }
        }
        "shop" => {
            let rotate = opt_bool(options, "rotate").unwrap_or(false);
            let resp = if rotate {
                client
                    .post(format!("{http_base}/api/projectr/shop/rotate"))
                    .json(&json!({}))
                    .send()
                    .await
            } else {
                client
                    .get(format!("{http_base}/fortnite/api/storefront/v2/catalog"))
                    .send()
                    .await
            };
            match resp {
                Ok(r) if r.status().is_success() => {
                    let s: Value = r.json().await.unwrap_or_default();
                    let mut lines = Vec::new();
                    for section in ["featured", "daily", "curated_bundles"] {
                        if let Some(arr) = s[section].as_array() {
                            for item in arr.iter().take(4) {
                                let title = item["title"].as_str().unwrap_or("Item");
                                let price = item["price_vbucks"].as_i64().unwrap_or(0);
                                lines.push(format!("• **{title}** — `{price} V-Bucks`"));
                            }
                        }
                    }
                    let summary = s["curator_summary"].as_str().unwrap_or("ProjectR-ShopAI Catalog");
                    (
                        if rotate {
                            "ProjectR-ShopAI Rotated".to_string()
                        } else {
                            "ProjectR-ShopAI 24h Item Shop".to_string()
                        },
                        format!("{summary}\n\n{}", lines.join("\n")),
                        COLOR_GOLD,
                    )
                }
                Ok(r) => ("Shop Error".to_string(), format!("HTTP {}", r.status()), COLOR_RED),
                Err(e) => ("Backend Offline".to_string(), format!("{e}"), COLOR_RED),
            }
        }
        "stw" => match client
            .get(format!("{http_base}/api/projectr/stw/missions"))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => {
                let s: Value = r.json().await.unwrap_or_default();
                let pl = s["powerLevel"].as_u64().unwrap_or(145);
                let mut lines = Vec::new();
                if let Some(missions) = s["missions"].as_array() {
                    for m in missions {
                        let zone = m["zone_name"].as_str().unwrap_or("Zone");
                        let name = m["mission_name"].as_str().unwrap_or("Mission");
                        let vb = m["vbucks_reward"].as_i64().unwrap_or(200);
                        lines.push(format!("• **{zone}**: {name} (`+{vb} V-Bucks`)"));
                    }
                }
                (
                    format!("Save the World — Power Level {pl}"),
                    format!("Twine Peaks & 144 Schematics Unlocked:\n\n{}", lines.join("\n")),
                    COLOR_GOLD,
                )
            }
            Ok(r) => ("STW Error".to_string(), format!("HTTP {}", r.status()), COLOR_RED),
            Err(e) => ("Backend Offline".to_string(), format!("{e}"), COLOR_RED),
        },
        "shield" => match client
            .get(format!("{admin_base}/api/projectr/shield/status"))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => {
                let s: Value = r.json().await.unwrap_or_default();
                let ver = s["shield_version"].as_str().unwrap_or("ProjectR-Shield");
                let isolated = s["offline_isolated"].as_bool().unwrap_or(true);
                let events = s["total_events"].as_u64().unwrap_or(0);
                let last = s["last_event"]["message"].as_str().unwrap_or("Nominal");
                (
                    ver.to_string(),
                    format!(
                        "**Loopback Isolation:** `{isolated}`\n**Telemetry Events:** `{events}`\n**Latest:** {last}"
                    ),
                    COLOR_GREEN,
                )
            }
            Ok(r) => ("Shield Error".to_string(), format!("HTTP {}", r.status()), COLOR_RED),
            Err(e) => ("Backend Offline".to_string(), format!("{e}"), COLOR_RED),
        },
        "platform" => {
            let dev_raw = opt_str(options, "device").unwrap_or("windows_desktop");
            let Some(device) = TargetDevicePlatform::parse(dev_raw) else {
                return (
                    "Unsupported Platform".to_string(),
                    format!("Unknown target device `{dev_raw}`."),
                    COLOR_RED,
                );
            };
            let host_ip = opt_str(options, "host_ip").map(|s| s.trim()).unwrap_or("");
            if !host_ip.is_empty() && !is_private_lan_ipv4(host_ip) {
                return (
                    "Invalid LAN Host IP".to_string(),
                    "Use a private LAN IPv4 address (192.168.x.x, 10.x.x.x, 172.16.x.x, or 127.0.0.1).".to_string(),
                    COLOR_RED,
                );
            }
            let effective_ip = if host_ip.is_empty() {
                cfg.advertised_host()
            } else {
                host_ip
            };
            let payload = json!({
                "target_device": device,
                "lan_host_ip": effective_ip,
                "requested_by": invoker
            });
            match client
                .post(format!("{admin_base}/api/projectr/launcher/remote"))
                .json(&payload)
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => {
                    let ini_preview = generate_device_engine_ini(
                        effective_ip,
                        cfg.network.http_eos_port,
                        cfg.network.xmpp_ws_port,
                    );
                    let extra = if device == TargetDevicePlatform::Ps5Jailbroken {
                        "\n**PS5 PKG Fix:** Do NOT install native PS5 builds as `.pkg` (causes `CE-100028-1`). Copy decrypted folder to `/data/games/ProjectR/` or exFAT USB + enable `kstuff` -> launch directly via **Itemzflow**."
                    } else {
                        ""
                    };
                    (
                        format!("Target Device: {}", device.label()),
                        format!(
                            "**Delivery:** {}\n**Bridge Host:** `{effective_ip}:{}`{extra}\n\n```ini\n{ini_preview}```",
                            device.delivery_method(),
                            cfg.network.http_eos_port
                        ),
                        COLOR_GREEN,
                    )
                }
                Ok(r) => ("Platform Update Rejected".to_string(), format!("HTTP {}", r.status()), COLOR_RED),
                Err(e) => ("Backend Offline".to_string(), format!("Start `ProjectR-Backend` / `ProjectR-Launcher`: {e}"), COLOR_RED),
            }
        }
        other => (
            "Unknown Command".to_string(),
            format!("Unrecognized command `{other}`."),
            COLOR_RED,
        ),
    }
}

async fn register_discord_slash_commands(
    client: &Client,
    token: &str,
    cfg: &ProjectRConfig,
) -> Result<usize, String> {
    let auth_header = format!("Bot {token}");
    let app_id = match client
        .get(format!("{DISCORD_API_BASE}/oauth2/applications/@me"))
        .header("Authorization", &auth_header)
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let val: Value = resp.json().await.unwrap_or_default();
            val["id"]
                .as_str()
                .map(ToString::to_string)
                .unwrap_or_else(|| cfg.discord.client_id.clone())
        }
        _ => cfg.discord.client_id.clone(),
    };

    let commands = slash_command_definitions();
    let count = commands.as_array().map(|a| a.len()).unwrap_or(0);

    let url = if !cfg.discord.guild_id.trim().is_empty()
        && cfg.discord.guild_id.trim().chars().all(|c| c.is_ascii_digit())
    {
        format!(
            "{DISCORD_API_BASE}/applications/{app_id}/guilds/{}/commands",
            cfg.discord.guild_id.trim()
        )
    } else {
        format!("{DISCORD_API_BASE}/applications/{app_id}/commands")
    };

    let resp = client
        .put(&url)
        .header("Authorization", &auth_header)
        .header("User-Agent", "DiscordBot (ProjectR, 0.31.40)")
        .json(&commands)
        .send()
        .await
        .map_err(|e| format!("Failed registering slash commands: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Discord command sync HTTP {status}: {text}"));
    }

    Ok(count)
}

async fn run_discord_gateway_loop(
    token: String,
    cfg: ProjectRConfig,
    shared: Arc<Mutex<BotRuntimeState>>,
) {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_else(|_| Client::new());

    match register_discord_slash_commands(&client, &token, &cfg).await {
        Ok(count) => {
            println!("[ProjectR-Bot] Registered {count} Discord slash commands.");
            if let Ok(mut g) = shared.lock() {
                g.registered_commands = count;
            }
        }
        Err(e) => {
            eprintln!("[ProjectR-Bot] {e}");
        }
    }

    loop {
        let ws_res = tokio_tungstenite::connect_async(DISCORD_GATEWAY_URL).await;
        let Ok((ws_stream, _)) = ws_res else {
            eprintln!("[ProjectR-Bot] Gateway connect retry in 5s...");
            if let Ok(mut g) = shared.lock() {
                g.discord_gateway_online = false;
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        };

        let (mut write, mut read) = ws_stream.split();
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();

        let writer_task = tokio::spawn(async move {
            while let Some(msg) = rx.recv().await {
                if write.send(Message::Text(msg)).await.is_err() {
                    break;
                }
            }
        });

        let mut heartbeat_handle: Option<tokio::task::JoinHandle<()>> = None;
        let last_seq = Arc::new(Mutex::new(None::<u64>));

        while let Some(inbound) = read.next().await {
            let Ok(Message::Text(raw)) = inbound else {
                if matches!(inbound, Ok(Message::Close(_)) | Err(_)) {
                    break;
                }
                continue;
            };
            let Ok(payload) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            if let Some(seq) = payload["s"].as_u64() {
                if let Ok(mut g) = last_seq.lock() {
                    *g = Some(seq);
                }
            }
            let op = payload["op"].as_u64().unwrap_or(99);
            match op {
                10 => {
                    let interval_ms = payload["d"]["heartbeat_interval"].as_u64().unwrap_or(41250);
                    if let Some(h) = heartbeat_handle.take() {
                        h.abort();
                    }
                    let hb_tx = tx.clone();
                    let hb_seq = last_seq.clone();
                    heartbeat_handle = Some(tokio::spawn(async move {
                        let mut ticker = tokio::time::interval(Duration::from_millis(interval_ms));
                        ticker.tick().await;
                        loop {
                            ticker.tick().await;
                            let seq_val = hb_seq.lock().ok().and_then(|g| *g);
                            let hb = json!({ "op": 1, "d": seq_val }).to_string();
                            if hb_tx.send(hb).is_err() {
                                break;
                            }
                        }
                    }));

                    let identify = json!({
                        "op": 2,
                        "d": {
                            "token": token.as_str(),
                            "intents": 0,
                            "properties": {
                                "os": "windows",
                                "browser": "projectr-bot",
                                "device": "projectr-bot"
                            },
                            "presence": {
                                "status": "online",
                                "afk": false,
                                "activities": [{
                                    "name": format!("Project R (v{})", cfg.project.build_version),
                                    "type": 0
                                }]
                            }
                        }
                    })
                    .to_string();
                    let _ = tx.send(identify);
                }
                1 => {
                    let seq_val = last_seq.lock().ok().and_then(|g| *g);
                    let _ = tx.send(json!({ "op": 1, "d": seq_val }).to_string());
                }
                7 | 9 => break,
                0 => {
                    let event_name = payload["t"].as_str().unwrap_or("");
                    if event_name == "READY" {
                        if let Ok(mut g) = shared.lock() {
                            g.discord_gateway_online = true;
                        }
                        println!("[ProjectR-Bot] Discord Bot Gateway connected and ONLINE.");
                    } else if event_name == "INTERACTION_CREATE" {
                        let data = payload["d"].clone();
                        if data["type"].as_u64() == Some(2) {
                            let rest_client = client.clone();
                            let cfg_clone = cfg.clone();
                            tokio::spawn(async move {
                                let id = data["id"].as_str().unwrap_or("");
                                let token_str = data["token"].as_str().unwrap_or("");
                                let cmd_name = data["data"]["name"].as_str().unwrap_or("");
                                let options = data["data"]["options"]
                                    .as_array()
                                    .cloned()
                                    .unwrap_or_default();
                                let invoker = data["member"]["user"]["username"]
                                    .as_str()
                                    .or_else(|| data["user"]["username"].as_str())
                                    .unwrap_or("DiscordUser");

                                let (title, desc, color) = execute_slash_command(
                                    &rest_client,
                                    &cfg_clone,
                                    cmd_name,
                                    &options,
                                    invoker,
                                )
                                .await;

                                let cb_url = format!(
                                    "{DISCORD_API_BASE}/interactions/{id}/{token_str}/callback"
                                );
                                let _ = rest_client
                                    .post(&cb_url)
                                    .json(&json!({
                                        "type": 4,
                                        "data": {
                                            "embeds": [{
                                                "title": title,
                                                "description": desc,
                                                "color": color
                                            }]
                                        }
                                    }))
                                    .send()
                                    .await;
                            });
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some(h) = heartbeat_handle.take() {
            h.abort();
        }
        writer_task.abort();
        if let Ok(mut g) = shared.lock() {
            g.discord_gateway_online = false;
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

#[tokio::main]
async fn main() {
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
        discord_ipc_connected: false,
        discord_gateway_online: false,
        active_version: cfg.project.build_version.clone(),
        vbucks: cfg.economy.starting_vbucks,
        progression_mode: "unlock_all".to_string(),
        registered_commands: 0,
    }));

    if !once {
        spawn_bot_status_server(cfg.discord.ipc_port, shared.clone());
    }

    println!(
        "[ProjectR-Bot] Discord Rich Presence & Bot Bridge started (127.0.0.1:{})",
        cfg.discord.ipc_port
    );

    if !once {
        let token_env = cfg.discord.bot_token_env.trim();
        if let Ok(bot_token) = std::env::var(if token_env.is_empty() {
            "DISCORD_BOT_TOKEN"
        } else {
            token_env
        }) {
            if !bot_token.trim().is_empty() {
                let gw_cfg = cfg.clone();
                let gw_shared = shared.clone();
                tokio::spawn(async move {
                    run_discord_gateway_loop(bot_token.trim().to_string(), gw_cfg, gw_shared).await;
                });
            }
        }
    }

    #[cfg(windows)]
    let mut ipc_client: Option<DiscordIpcClient> = if cfg.discord.enabled {
        DiscordIpcClient::connect(&cfg.discord.client_id)
    } else {
        None
    };

    loop {
        let health = http_get_json_sync(&http_addr, "/health");
        let vault = http_get_json_sync(&admin_addr, "/api/projectr/admin/vault");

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

        let mut discord_ipc_ok = false;
        #[cfg(windows)]
        {
            if cfg.discord.enabled {
                if ipc_client.is_none() {
                    ipc_client = DiscordIpcClient::connect(&cfg.discord.client_id);
                }
                if let Some(ref mut client) = ipc_client {
                    discord_ipc_ok = client.set_activity(&payload);
                    if !discord_ipc_ok {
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
            guard.discord_ipc_connected = discord_ipc_ok;
            guard.active_version = active_ver;
            guard.vbucks = vbucks;
            guard.progression_mode = mode;
        }

        if once {
            println!(
                "[ProjectR-Bot] Backend={} | DiscordIPC={}",
                if health.is_some() { "online" } else { "offline" },
                if discord_ipc_ok { "connected" } else { "not_running" }
            );
            return;
        }

        tokio::time::sleep(Duration::from_secs(cfg.discord.presence_update_secs.max(5))).await;
    }
}
