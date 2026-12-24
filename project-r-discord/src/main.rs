#![recursion_limit = "1024"]

mod locker_image;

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
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

const DISCORD_API_BASE: &str = "https://discord.com/api/v10";
const DISCORD_GATEWAY_URL: &str = "wss://gateway.discord.gg/?v=10&encoding=json";
const COLOR_RED: u32 = 0xDC2626;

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
            "name": "stats",
            "description": "View or modify Locker items, V-Bucks, Wins, Eliminations, and BP Level without launching the game",
            "type": 1,
            "options": [
                {
                    "name": "wins",
                    "description": "Set Career Victory Royales count",
                    "type": 4,
                    "required": false,
                    "min_value": 0,
                    "max_value": 100000
                },
                {
                    "name": "eliminations",
                    "description": "Set Career Eliminations count",
                    "type": 4,
                    "required": false,
                    "min_value": 0,
                    "max_value": 1000000
                },
                {
                    "name": "level",
                    "description": "Set Battle Pass Level (1 - 1000)",
                    "type": 4,
                    "required": false,
                    "min_value": 1,
                    "max_value": 1000
                }
            ]
        },
        {
            "name": "season",
            "description": "Switch the live chapter finale build or run /season advance",
            "type": 1,
            "options": [
                {
                    "name": "version",
                    "description": "Target build version OT1 - 44.10 (e.g. 44.10, 31.40, 12.61, 8.51, OT6.5) or 'advance'",
                    "type": 3,
                    "required": false
                },
                {
                    "name": "advance",
                    "description": "Archive the current chapter and switch the server to the next chapter finale",
                    "type": 5,
                    "required": false
                }
            ]
        },
        {
            "name": "launcher",
            "description": "Control or check ProjectR-Launcher.exe session, playlist, and bot fill (or use /play)",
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
                    "description": "Bot Fill count (0 - 99, placeholder bots)",
                    "type": 4,
                    "required": false,
                    "min_value": 0,
                    "max_value": 99
                },
                {
                    "name": "version",
                    "description": "Optional build version override (OT1 - 44.10)",
                    "type": 3,
                    "required": false
                }
            ]
        },
        {
            "name": "locker",
            "description": "Generate an AK47 x Fortnite.gg locker collage PNG (or toggle unlock_all/progression)",
            "type": 1,
            "options": [
                {
                    "name": "source",
                    "description": "Locker data source",
                    "type": 3,
                    "required": false,
                    "choices": [
                        { "name": "Account", "value": "account" },
                        { "name": "Fortnite.gg ID/URL", "value": "fortnite_gg" },
                        { "name": "athena.json", "value": "athena_json" }
                    ]
                },
                {
                    "name": "target",
                    "description": "Optional: Fortnite.gg ID/URL, custom athena.json path, or leave blank for synced Vault",
                    "type": 3,
                    "required": false
                },
                {
                    "name": "theme",
                    "description": "Visual renderer theme",
                    "type": 3,
                    "required": false,
                    "choices": [
                        { "name": "AK47 (1:1)", "value": "ak47" },
                        { "name": "Fortnite.gg Grid", "value": "fortnite_gg" }
                    ]
                },
                {
                    "name": "category",
                    "description": "Category section filter",
                    "type": 3,
                    "required": false,
                    "choices": [
                        { "name": "All", "value": "all" },
                        { "name": "Outfits", "value": "outfits" },
                        { "name": "Back Blings", "value": "back_blings" },
                        { "name": "Pickaxes", "value": "pickaxes" },
                        { "name": "Gliders", "value": "gliders" },
                        { "name": "Emotes", "value": "emotes" },
                        { "name": "Wraps", "value": "wraps" },
                        { "name": "Kicks", "value": "kicks" },
                        { "name": "Vehicles", "value": "vehicles" },
                        { "name": "Jam Tracks", "value": "jam_tracks" },
                        { "name": "Extras", "value": "extras" },
                        { "name": "Exclusives", "value": "exclusives" }
                    ]
                },
                {
                    "name": "sort",
                    "description": "Item sort order",
                    "type": 3,
                    "required": false,
                    "choices": [
                        { "name": "Rarity", "value": "rarity" },
                        { "name": "Price (V-Bucks)", "value": "price" },
                        { "name": "Season", "value": "season" },
                        { "name": "Alphabetical", "value": "alphabetical" }
                    ]
                },
                {
                    "name": "exclusives_only",
                    "description": "Only show OG / Exclusive highlighted items",
                    "type": 5,
                    "required": false
                },
                {
                    "name": "mode",
                    "description": "Optional: toggle vault mode without generating an image",
                    "type": 3,
                    "required": false,
                    "choices": [
                        { "name": "Unlock All (OT1 through v44.10)", "value": "unlock_all" },
                        { "name": "Progression Mode", "value": "progression" }
                    ]
                }
            ]
        },
        {
            "name": "grant",
            "description": "Grant a Fortnite cosmetic or item template ID to your offline locker (find IDs with /search)",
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
            "description": "View today's ProjectR-ShopAI rotation (changes daily at 8 PM), force a refresh, or buy with /buy",
            "type": 1,
            "options": [{
                "name": "rotate",
                "description": "Force a new AI Item Shop rotation",
                "type": 5,
                "required": false
            }]
        },
        {
            "name": "offline",
            "description": "Switch this account to Offline Unlock-All mode (no HMAC rewards)",
            "type": 1
        },
        {
            "name": "online",
            "description": "Switch this account to Online Progression mode with signed match rewards",
            "type": 1
        },
        {
            "name": "multiplayer",
            "description": "Show the separate multiplayer edition details or queue a multiplayer session",
            "type": 1,
            "options": [
                {
                    "name": "action",
                    "description": "Show status or queue/stop the game session",
                    "type": 3,
                    "required": false,
                    "choices": [
                        { "name": "Status", "value": "status" },
                        { "name": "Queue Session", "value": "queue" },
                        { "name": "Stop Session", "value": "stop" }
                    ]
                },
                {
                    "name": "playlist",
                    "description": "Optional playlist ID for the queued multiplayer session",
                    "type": 3,
                    "required": false
                }
            ]
        },
        {
            "name": "stw",
            "description": "Save the World: list missions, show campaign profile, or claim a venture level",
            "type": 1,
            "options": [
                {
                    "name": "action",
                    "description": "Save the World action (default: missions)",
                    "type": 3,
                    "required": false,
                    "choices": [
                        { "name": "Missions", "value": "missions" },
                        { "name": "Campaign Profile", "value": "profile" },
                        { "name": "Claim Venture Level", "value": "claim_venture" }
                    ]
                },
                {
                    "name": "level",
                    "description": "Venture level to claim (1 - 100), used with Claim Venture Level",
                    "type": 4,
                    "required": false,
                    "min_value": 1,
                    "max_value": 100
                }
            ]
        },
        {
            "name": "shield",
            "description": "Inspect loopback isolation, anti-cheat status and local endpoint bindings",
            "type": 1
        },
        {
            "name": "platform",
            "description": "Configure target device (PC, virtual machine, handheld, Linux, Mac, console, iOS, Android)",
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
                        { "name": "Workstation Desktop (Xeon / Threadripper / RTX / Radeon Pro)", "value": "workstation_desktop" },
                        { "name": "Workstation Laptop (Mobile Workstation)", "value": "workstation_laptop" },
                        { "name": "Virtual Machine (VMware / VirtualBox / Hyper-V / KVM / QEMU / Proxmox / Parallels)", "value": "virtual_machine" },
                        { "name": "Windows Handheld (ROG Ally / Legion Go / Claw)", "value": "handheld_windows" },
                        { "name": "Linux Desktop (Ubuntu / Fedora / Arch / Proton)", "value": "linux_desktop" },
                        { "name": "Steam Deck / Linux Handheld (SteamOS)", "value": "handheld_linux" },
                        { "name": "Chromebook (ChromeOS Linux / Crostini / Android)", "value": "chromebook" },
                        { "name": "Mac (MacBook / iMac / mini / Studio / Pro — M1-M6+ & Intel)", "value": "mac_apple" },
                        { "name": "Xbox Dev Mode (Series X|S, One X|S, One)", "value": "xbox_dev_mode" },
                        { "name": "Jailbroken PS4 (PS4 / Slim / Pro — GoldHEN)", "value": "ps4_jailbroken" },
                        { "name": "Jailbroken PS5 (PS5 / Slim / Pro — etaHEN + Itemzflow)", "value": "ps5_jailbroken" },
                        { "name": "Nintendo Switch (Switch 1 / Lite / OLED / Switch 2 — Homebrew)", "value": "switch_jailbroken" },
                        { "name": "iOS (iPhone / iPad — all builds OT1-44.10)", "value": "ios_ch1_s3" },
                        { "name": "Android (APK — LAN Bridge)", "value": "android" }
                    ]
                },
                {
                    "name": "host_ip",
                    "description": "Private LAN IP of host (e.g. 192.168.1.50 or Tailscale 100.x) for LAN bridge targets",
                    "type": 3,
                    "required": false
                }
            ]
        },
        {
            "name": "link",
            "description": "Link your Discord account to a Project R account (creates one if omitted)",
            "type": 1,
            "options": [
                {
                    "name": "account_id",
                    "description": "Existing Project R account ID to link (optional)",
                    "type": 3,
                    "required": false
                }
            ]
        },
        {
            "name": "profile",
            "description": "Show your linked account display name, role, V-Bucks and claimed packs",
            "type": 1
        },
        {
            "name": "pack",
            "description": "Grant a Special Pack to your linked account with GiftBox delivery",
            "type": 1,
            "options": [
                {
                    "name": "pack_id",
                    "description": "Special pack to grant",
                    "type": 3,
                    "required": true,
                    "choices": [
                        { "name": "First-Time Join Pack", "value": "first_time_join" },
                        { "name": "Christmas Pack 2026", "value": "christmas_pack_2026" },
                        { "name": "New Year's Pack 2027", "value": "new_years_pack_2027" }
                    ]
                }
            ]
        },
        {
            "name": "devname",
            "description": "Set your linked account custom display name",
            "type": 1,
            "options": [
                {
                    "name": "name",
                    "description": "New custom display name (3-32 chars; letters, digits, spaces, _ - .)",
                    "type": 3,
                    "required": true
                }
            ]
        },
        {
            "name": "help",
            "description": "Show every Project R command, categories, and quick tips",
            "type": 1
        },
        {
            "name": "play",
            "description": "Set playlist, bot fill, or version and queue an offline game session in one step",
            "type": 1,
            "options": [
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
                    "description": "Bot Fill count (0 - 99, placeholder bots)",
                    "type": 4,
                    "required": false,
                    "min_value": 0,
                    "max_value": 99
                },
                {
                    "name": "version",
                    "description": "Optional build version override (OT1 - 44.10)",
                    "type": 3,
                    "required": false
                }
            ]
        },
        {
            "name": "seasons",
            "description": "List supported Fortnite build versions (OT1 - 44.10) and the active season",
            "type": 1
        },
        {
            "name": "loadout",
            "description": "View your equipped loadout, or equip a cosmetic by slot and template ID",
            "type": 1,
            "options": [
                {
                    "name": "slot",
                    "description": "Loadout slot to view or change",
                    "type": 3,
                    "required": false,
                    "choices": [
                        { "name": "Outfit", "value": "outfit" },
                        { "name": "Back Bling", "value": "back_bling" },
                        { "name": "Pickaxe", "value": "pickaxe" },
                        { "name": "Glider", "value": "glider" },
                        { "name": "Emote", "value": "emote" },
                        { "name": "Wrap", "value": "wrap" },
                        { "name": "Kicks", "value": "shoes" },
                        { "name": "Vehicle", "value": "vehicle" }
                    ]
                },
                {
                    "name": "template_id",
                    "description": "Template ID to equip (find IDs with /search)",
                    "type": 3,
                    "required": false
                }
            ]
        },
        {
            "name": "search",
            "description": "Search the cosmetic index by name and return template IDs for /grant and /loadout",
            "type": 1,
            "options": [
                {
                    "name": "query",
                    "description": "Cosmetic name or ID text to search for",
                    "type": 3,
                    "required": true
                },
                {
                    "name": "category",
                    "description": "Optional category filter",
                    "type": 3,
                    "required": false,
                    "choices": [
                        { "name": "All", "value": "all" },
                        { "name": "Outfits", "value": "outfits" },
                        { "name": "Back Blings", "value": "back_blings" },
                        { "name": "Pickaxes", "value": "pickaxes" },
                        { "name": "Gliders", "value": "gliders" },
                        { "name": "Emotes", "value": "emotes" },
                        { "name": "Wraps", "value": "wraps" },
                        { "name": "Kicks", "value": "kicks" },
                        { "name": "Vehicles", "value": "vehicles" },
                        { "name": "Jam Tracks", "value": "jam_tracks" },
                        { "name": "Extras", "value": "extras" },
                        { "name": "Exclusives", "value": "exclusives" }
                    ]
                },
                {
                    "name": "limit",
                    "description": "Maximum results to show (1 - 15, default 8)",
                    "type": 4,
                    "required": false,
                    "min_value": 1,
                    "max_value": 15
                }
            ]
        },
        {
            "name": "revoke",
            "description": "Remove a granted cosmetic template ID from your offline locker",
            "type": 1,
            "options": [
                {
                    "name": "template_id",
                    "description": "Template ID to remove from granted items",
                    "type": 3,
                    "required": true
                }
            ]
        },
        {
            "name": "buy",
            "description": "Buy an item from the current Item Shop using your offline V-Bucks",
            "type": 1,
            "options": [
                {
                    "name": "item",
                    "description": "Item title or offer ID from /shop",
                    "type": 3,
                    "required": true
                }
            ]
        },
        {
            "name": "ping",
            "description": "Check bot gateway, vault speed, and backend reachability",
            "type": 1
        },
        {
            "name": "news",
            "description": "Preview or post the Project R holiday and 12.41 multiplayer teaser",
            "type": 1,
            "options": [
                {
                    "name": "post",
                    "description": "Post the news embed to the configured news channel (default true)",
                    "type": 5,
                    "required": false
                },
                {
                    "name": "message",
                    "description": "Optional custom announcement text (default is the holiday/12.41 teaser)",
                    "type": 3,
                    "required": false
                },
                {
                    "name": "channel_id",
                    "description": "Optional target channel ID (defaults to DISCORD_NEWS_CHANNEL_ID)",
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

const PORTAL_VAULT_PATH: &str = "ProjectR_Data/portal_vault.json";

fn infer_item_category(template_id: &str) -> &'static str {
    let prefix = template_id.split(':').next().unwrap_or("");
    match prefix {
        "AthenaCharacter" => "Outfit",
        "AthenaBackpack" => "Back Bling",
        "AthenaPickaxe" => "Pickaxe",
        "AthenaGlider" => "Glider",
        "AthenaDance" => "Emote",
        "AthenaItemWrap" => "Wrap",
        "CosmeticShoes" => "Kicks",
        p if p.starts_with("VehicleCosmetics") => "Vehicle",
        p if p.starts_with("Sparks") => "Instrument",
        _ => "Other",
    }
}

fn prettify_template_name(template_id: &str) -> String {
    let tail = template_id.split(':').nth(1).unwrap_or(template_id);
    let cleaned = tail.replace('_', " ");
    if cleaned.trim().is_empty() {
        template_id.to_string()
    } else {
        cleaned.trim().to_string()
    }
}

fn load_or_init_portal_vault(cfg: &ProjectRConfig) -> Value {
    if let Ok(raw) = std::fs::read_to_string(PORTAL_VAULT_PATH) {
        if let Ok(mut val) = serde_json::from_str::<Value>(&raw) {
            if cfg.project.is_multiplayer() {
                val["progressionMode"] = json!("progression");
            }
            return val;
        }
    }
    json!({
        "accountId": "ProjectR_Offline_Account",
        "displayName": "ProjectRPlayer",
        "buildVersion": cfg.project.build_version,
        "progressionMode": if cfg.project.is_multiplayer() { "progression" } else { "unlock_all" },
        "vbucks": cfg.economy.starting_vbucks,
        "returnTickets": 3,
        "battlePassLevel": 200,
        "xp": 16000000,
        "solidGoldPeelyPercent": 100,
        "scratched8BallPercent": 100,
        "stwPowerLevel": 145,
        "stwTwinePeaksUnlocked": true,
        "targetDevice": "windows_desktop",
        "lanHostIp": "127.0.0.1",
        "playlistId": "Playlist_DefaultSolo",
        "botCount": 99,
        "launcherPendingAction": Value::Null,
        "sessionActive": false,
        "lastModifiedBy": "ProjectR-Bot",
        "stats": {
            "wins": 42,
            "eliminations": 618,
            "matchesPlayed": 114,
            "stwMissionsCompleted": 29,
            "creativeMinutes": 240
        },
        "equipped": {
            "character": "AthenaCharacter:CID_690_Athena_Commando_M_Midas_Gold",
            "backpack": "AthenaBackpack:BID_004_BlackKnight",
            "pickaxe": "AthenaPickaxe:HalloweenScythe",
            "glider": "AthenaGlider:Glider_ID_001_Shark",
            "emote": "AthenaDance:EID_TakeTheL",
            "wrap": "AthenaItemWrap:Wrap_042_Gold",
            "shoes": "CosmeticShoes:Shoes_AirJordan1_Chicago",
            "vehicle": "VehicleCosmetics_Body:CarBody_Octane_Classic"
        },
        "grantedItems": [],
        "shopOffers": [
            { "offerId": "offer_default_0", "title": "Renegade Raider", "section": "Featured", "priceVbucks": 1200 },
            { "offerId": "offer_default_1", "title": "Skull Trooper (Purple Glow)", "section": "Featured", "priceVbucks": 1500 },
            { "offerId": "offer_default_2", "title": "Star Wand", "section": "Daily", "priceVbucks": 800 },
            { "offerId": "offer_default_3", "title": "Griddy", "section": "Daily", "priceVbucks": 500 }
        ]
    })
}

fn save_portal_vault(vault: &mut Value, actor: &str) {
    vault["lastModifiedBy"] = Value::String(actor.to_string());
    if let Some(parent) = Path::new(PORTAL_VAULT_PATH).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(vault) {
        let _ = std::fs::write(PORTAL_VAULT_PATH, serialized);
    }
}

const LOADOUT_SLOTS: &[(&str, &str, &str)] = &[
    ("outfit", "character", "Outfit"),
    ("back_bling", "backpack", "Back Bling"),
    ("pickaxe", "pickaxe", "Pickaxe"),
    ("glider", "glider", "Glider"),
    ("emote", "emote", "Emote"),
    ("wrap", "wrap", "Wrap"),
    ("shoes", "shoes", "Kicks"),
    ("vehicle", "vehicle", "Vehicle"),
];

fn season_milestones() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "44.10",
            "v44.10 — Current Season (Fortnite Infinite S1 / Winterfest)",
        ),
        ("31.40", "v31.40 — Chapter 5 Season 4 (Absolute Doom)"),
        ("27.00", "v27.00 — Fortnite OG"),
        ("17.50", "v17.50 — Chapter 2 Season 7 (Invasion)"),
        ("12.61", "v12.61 — Chapter 2 Season 2 (Golden Peely)"),
        ("8.51", "v8.51 — Chapter 1 Season 8"),
        ("3.50", "v3.50 — Chapter 1 Season 3 (iOS v3.5 target)"),
        ("OT6.5", "OT6.5 — Online Test 6.5 (Alpha)"),
        ("OT1", "OT1 — Online Test 1 (Earliest Alpha)"),
    ]
}

fn portal_url() -> String {
    std::env::var("PROJECTR_PORTAL_URL").unwrap_or_else(|_| "http://127.0.0.1:3000".to_string())
}

fn portal_components() -> Value {
    json!([{
        "type": 1,
        "components": [{
            "type": 2,
            "style": 5,
            "label": "Open Web Portal",
            "url": portal_url()
        }]
    }])
}

fn slash_command_count() -> usize {
    slash_command_definitions()
        .as_array()
        .map(|a| a.len())
        .unwrap_or(0)
}

fn embed_footer() -> Value {
    json!({
        "text": format!("Project R • /help lists all {} commands", slash_command_count())
    })
}

fn build_embed(title: String, description: String, color: u32) -> Value {
    json!({
        "title": title,
        "description": description,
        "color": color,
        "footer": embed_footer()
    })
}

fn item_display_name(v: &Value, template_id: &str) -> String {
    if let Some(arr) = v["grantedItems"].as_array() {
        for it in arr {
            if it["templateId"]
                .as_str()
                .map(|s| s.eq_ignore_ascii_case(template_id))
                .unwrap_or(false)
            {
                if let Some(name) = it["name"].as_str() {
                    return name.to_string();
                }
            }
        }
    }
    prettify_template_name(template_id)
}

const DEFAULT_NEWS_TEXT: &str = "🎄 **Project R Holiday Update — 12.41 Multiplayer arrives Late January 2027**\n\n• 🎁 **v12.41 Multiplayer** — target window is Late January 2027. Shared lobby work is in progress; live two-player play is not verified yet.\n• 🔐 **Accounts** — launcher register/login and per-login OAuth mapping so two local or LAN clients keep separate profiles and vaults.\n• 🧥 **Era-aware lockers** — v12.41 gets legacy categories only; Kicks, Jam Tracks, Cars and other modern slots stay hidden until a modern build such as v44.10 asks for them.\n• ⚙️ **Hardware auto-tuning** — new CPU/NUMA, GPU/VRAM, RAM and storage probe picks safe profiles from 8 GB laptops up to workstations. Run `ProjectR-Launcher.exe --hardware-report`.\n• 🖼️ **Shop refresh** — all 24 shop tiles now use real fetched Fortnite cosmetic artwork.\n• 🌐 Site: https://project-r-b6qqdc.freebuff.site\n• 🤝 Built with FortForge: https://fortforge.co.uk\n\n🎅 Happy holidays from Project R! Get the release: https://github.com/sssssssfhhtgrfeg/Project-RV1/releases";

fn news_embed_payload(text: &str) -> Value {
    json!({
        "embeds": [{
            "title": "🎄 Project R Holiday News",
            "url": "https://project-r-b6qqdc.freebuff.site",
            "description": text,
            "color": 0x16A34A,
            "footer": { "text": "Project R • FortForge • 12.41 Multiplayer — Late January 2027" }
        }]
    })
}

async fn post_news_to_discord(
    client: &Client,
    cfg: &ProjectRConfig,
    channel_override: Option<&str>,
    text: &str,
) -> Result<String, String> {
    let token_env = if cfg.discord.bot_token_env.trim().is_empty() {
        "DISCORD_BOT_TOKEN"
    } else {
        cfg.discord.bot_token_env.trim()
    };
    let token = std::env::var(token_env)
        .ok()
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| format!("{token_env} is not set for the bot."))?;
    let channel = channel_override
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("DISCORD_NEWS_CHANNEL_ID")
                .ok()
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
        })
        .ok_or_else(|| {
            "Set DISCORD_NEWS_CHANNEL_ID or pass channel_id to post news.".to_string()
        })?;
    if !channel.chars().all(|c| c.is_ascii_digit()) {
        return Err("News channel ID must be numeric.".to_string());
    }
    let resp = client
        .post(format!("{DISCORD_API_BASE}/channels/{channel}/messages"))
        .header("Authorization", format!("Bot {}", token.trim()))
        .json(&news_embed_payload(text))
        .send()
        .await
        .map_err(|e| format!("Discord request failed: {e}"))?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_default();
    if !status.is_success() {
        let msg = body["message"].as_str().unwrap_or("unknown Discord error");
        return Err(format!("Discord returned {} ({msg}).", status.as_u16()));
    }
    let msg_id = body["id"].as_str().unwrap_or("unknown");
    Ok(format!(
        "Posted news embed to <#{channel}> (message `{msg_id}`)."
    ))
}

fn admin_token() -> Option<String> {
    ["PROJECTR_ADMIN_API_KEY", "PROJECTR_ADMIN_TOKEN"]
        .iter()
        .find_map(|key| {
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
}

fn admin_http_client(client: &Client) -> Client {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(token) = admin_token() {
        if let Ok(value) = format!("Bearer {token}").parse() {
            headers.insert(reqwest::header::AUTHORIZATION, value);
        }
    }
    Client::builder()
        .default_headers(headers)
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap_or_else(|_| client.clone())
}

async fn execute_slash_command(
    client: &Client,
    cfg: &ProjectRConfig,
    command_name: &str,
    options: &[Value],
    invoker: &str,
    invoker_id: &str,
) -> (String, String, u32) {
    let http_base = format!("http://{}", cfg.http_addr());
    let admin_base = format!("http://{}", cfg.admin_addr());
    let admin_http = admin_http_client(client);
    let actor = format!("Discord (@{invoker})");
    const COLOR_GOLD: u32 = 0xF59E0B;
    const COLOR_GREEN: u32 = 0x16A34A;
    const COLOR_RED: u32 = 0xDC2626;

    match command_name {
        "link" => {
            if invoker_id.is_empty() || !invoker_id.chars().all(|c| c.is_ascii_digit()) {
                return (
                    "Link Failed".to_string(),
                    "Could not read your Discord user ID from this interaction.".to_string(),
                    COLOR_RED,
                );
            }
            let mut payload = json!({ "discordId": invoker_id, "username": invoker });
            if let Some(account_id) =
                opt_str(options, "account_id").filter(|s| !s.trim().is_empty())
            {
                payload["accountId"] = json!(account_id.trim());
            }
            match admin_http
                .post(format!("{admin_base}/api/admin/discord/link"))
                .json(&payload)
                .send()
                .await
            {
                Ok(resp) => {
                    let status = resp.status();
                    let body: Value = resp.json().await.unwrap_or_default();
                    if status.is_success() {
                        (
                            "Discord Account Linked".to_string(),
                            format!(
                                "**Account:** `{}`\n**Display Name:** `{}`\n**Role:** `{}`\n**Bot Owner:** `{}`",
                                body["accountId"].as_str().unwrap_or("?"),
                                body["displayName"].as_str().unwrap_or("?"),
                                body["role"].as_str().unwrap_or("player"),
                                if body["isBotOwner"].as_bool().unwrap_or(false) { "yes" } else { "no" }
                            ),
                            COLOR_GREEN,
                        )
                    } else {
                        (
                            "Link Failed".to_string(),
                            body["error"]
                                .as_str()
                                .unwrap_or("Backend rejected the link request.")
                                .to_string(),
                            COLOR_RED,
                        )
                    }
                }
                Err(e) => (
                    "Backend Offline".to_string(),
                    format!("Could not reach the Rust backend: {e}"),
                    COLOR_RED,
                ),
            }
        }
        "profile" => {
            match admin_http
                .get(format!(
                    "{admin_base}/api/admin/discord/lookup?discordId={invoker_id}"
                ))
                .send()
                .await
            {
                Ok(resp) => {
                    let status = resp.status();
                    let body: Value = resp.json().await.unwrap_or_default();
                    if status.is_success() {
                        let account = &body["account"];
                        let packs = account["claimedSpecialPacks"]
                            .as_array()
                            .map(|a| {
                                if a.is_empty() {
                                    "none".to_string()
                                } else {
                                    a.iter()
                                        .filter_map(|p| p["packId"].as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                }
                            })
                            .unwrap_or_else(|| "none".to_string());
                        (
                            format!("Project R Profile — {}", account["displayName"].as_str().unwrap_or("Unknown")),
                            format!(
                                "**Account:** `{}`\n**Role:** `{}` | **Bot Owner:** `{}`\n**Mode:** `{}`\n**V-Bucks:** `{}` | **BP Level:** `{}`\n**Claimed Packs:** {}",
                                account["accountId"].as_str().unwrap_or("?"),
                                account["role"].as_str().unwrap_or("player"),
                                if account["isBotOwner"].as_bool().unwrap_or(false) { "yes" } else { "no" },
                                account["progressionMode"].as_str().unwrap_or("Progression"),
                                account["vbucks"].as_i64().unwrap_or(0),
                                account["battlePassLevel"].as_i64().unwrap_or(1),
                                packs
                            ),
                            COLOR_GREEN,
                        )
                    } else {
                        (
                            "Profile Not Linked".to_string(),
                            body["error"]
                                .as_str()
                                .unwrap_or("Use /link first to connect your Discord account.")
                                .to_string(),
                            COLOR_RED,
                        )
                    }
                }
                Err(e) => (
                    "Backend Offline".to_string(),
                    format!("Could not reach the Rust backend: {e}"),
                    COLOR_RED,
                ),
            }
        }
        "pack" => {
            if invoker_id.is_empty() || !invoker_id.chars().all(|c| c.is_ascii_digit()) {
                return (
                    "Pack Failed".to_string(),
                    "Could not read your Discord user ID from this interaction.".to_string(),
                    COLOR_RED,
                );
            }
            let Some(pack_id) = opt_str(options, "pack_id") else {
                return (
                    "Pack Failed".to_string(),
                    "Choose a pack to grant.".to_string(),
                    COLOR_RED,
                );
            };
            match admin_http
                .post(format!("{admin_base}/api/admin/packs/grant"))
                .json(&json!({ "discordId": invoker_id, "packId": pack_id }))
                .send()
                .await
            {
                Ok(resp) => {
                    let status = resp.status();
                    let body: Value = resp.json().await.unwrap_or_default();
                    if status.is_success() {
                        (
                            format!("Special Pack Granted — {pack_id}"),
                            format!(
                                "**Account:** `{}`\n**Grants:** `{}` item grants\n**V-Bucks Balance:** `{}`\n**GiftBox:** `{}` (XMPP refresh sent)",
                                body["accountId"].as_str().unwrap_or("?"),
                                body["itemCount"].as_u64().unwrap_or(0),
                                body["vbucks"].as_i64().unwrap_or(0),
                                body["giftBoxTemplate"].as_str().unwrap_or("GiftBox:GB_MakeGood")
                            ),
                            COLOR_GREEN,
                        )
                    } else {
                        (
                            "Pack Failed".to_string(),
                            body["error"]
                                .as_str()
                                .unwrap_or("Backend rejected the pack grant.")
                                .to_string(),
                            COLOR_RED,
                        )
                    }
                }
                Err(e) => (
                    "Backend Offline".to_string(),
                    format!("Could not reach the Rust backend: {e}"),
                    COLOR_RED,
                ),
            }
        }
        "devname" => {
            if invoker_id.is_empty() || !invoker_id.chars().all(|c| c.is_ascii_digit()) {
                return (
                    "Display Name Failed".to_string(),
                    "Could not read your Discord user ID from this interaction.".to_string(),
                    COLOR_RED,
                );
            }
            let Some(name) = opt_str(options, "name") else {
                return (
                    "Display Name Failed".to_string(),
                    "Provide a display name.".to_string(),
                    COLOR_RED,
                );
            };
            match admin_http
                .post(format!("{admin_base}/api/admin/account/display-name"))
                .json(&json!({ "discordId": invoker_id, "displayName": name }))
                .send()
                .await
            {
                Ok(resp) => {
                    let status = resp.status();
                    let body: Value = resp.json().await.unwrap_or_default();
                    if status.is_success() {
                        (
                            "Display Name Updated".to_string(),
                            format!(
                                "**Account:** `{}`\n**Display Name:** `{}`\n**Role:** `{}`\nXMPP profile refresh sent.",
                                body["accountId"].as_str().unwrap_or("?"),
                                body["displayName"].as_str().unwrap_or("?"),
                                body["role"].as_str().unwrap_or("player")
                            ),
                            COLOR_GREEN,
                        )
                    } else {
                        (
                            "Display Name Rejected".to_string(),
                            body["error"]
                                .as_str()
                                .unwrap_or("Backend rejected the display name.")
                                .to_string(),
                            COLOR_RED,
                        )
                    }
                }
                Err(e) => (
                    "Backend Offline".to_string(),
                    format!("Could not reach the Rust backend: {e}"),
                    COLOR_RED,
                ),
            }
        }
        "status" => {
            let health = client.get(format!("{http_base}/health")).send().await;
            let vault = admin_http
                .get(format!("{admin_base}/api/projectr/admin/vault"))
                .send()
                .await;
            let launcher = admin_http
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
                            "**Backend:** `127.0.0.1:{}` (Online)\n**GameServer:** `127.0.0.1:{}` (`{} Hz`)\n**Launcher Session:** `{}`\n**Playlist / Bots:** `{playlist}` (`{bots}` Bot Fill)\n**Locker Mode:** `{mode}`\n**V-Bucks:** `{vbucks}`",
                            cfg.network.http_eos_port,
                            cfg.network.gameserver_udp_port,
                            cfg.network.net_tick_rate,
                            if session_on { "Running" } else { "Standby" }
                        ),
                        COLOR_GREEN,
                    )
                }
                _ => {
                    let v = load_or_init_portal_vault(cfg);
                    let ver = v["buildVersion"]
                        .as_str()
                        .unwrap_or(&cfg.project.build_version);
                    let mode = v["progressionMode"].as_str().unwrap_or("unlock_all");
                    let vbucks = v["vbucks"].as_i64().unwrap_or(cfg.economy.starting_vbucks);
                    let level = v["battlePassLevel"].as_i64().unwrap_or(200);
                    let device = v["targetDevice"].as_str().unwrap_or("windows_desktop");
                    let playlist = v["playlistId"].as_str().unwrap_or("Playlist_DefaultSolo");
                    let bots = v["botCount"].as_u64().unwrap_or(99);
                    let item_count = v["grantedItems"].as_array().map(|a| a.len()).unwrap_or(0);
                    (
                        format!("Project R Vault (Standby) — v{ver}"),
                        format!(
                            "**Game Client:** `Closed / Standby` (Edits apply directly without launching)\n**Locker Mode:** `{mode}` (`{item_count}` tracked items)\n**V-Bucks:** `{vbucks}` | **BP Level:** `{level}`\n**Target Device:** `{device}` | **Playlist:** `{playlist}` (`{bots}` Bot Fill)"
                        ),
                        COLOR_GOLD,
                    )
                }
            }
        }
        "stats" => {
            let mut v = load_or_init_portal_vault(cfg);
            let set_wins = opt_i64(options, "wins");
            let set_elims = opt_i64(options, "eliminations");
            let set_level = opt_i64(options, "level");
            let updated_any = set_wins.is_some() || set_elims.is_some() || set_level.is_some();

            if let Some(w) = set_wins {
                v["stats"]["wins"] = json!(w.clamp(0, 100_000));
            }
            if let Some(e) = set_elims {
                v["stats"]["eliminations"] = json!(e.clamp(0, 1_000_000));
            }
            if let Some(lvl) = set_level {
                let clamped = lvl.clamp(1, 1_000);
                v["battlePassLevel"] = json!(clamped);
                v["xp"] = json!(clamped * 80_000);
            }
            if updated_any {
                save_portal_vault(&mut v, &actor);
            }

            let name = v["displayName"].as_str().unwrap_or("ProjectRPlayer");
            let ver = v["buildVersion"]
                .as_str()
                .unwrap_or(&cfg.project.build_version);
            let mode = v["progressionMode"].as_str().unwrap_or("unlock_all");
            let vbucks = v["vbucks"].as_i64().unwrap_or(13500);
            let level = v["battlePassLevel"].as_i64().unwrap_or(200);
            let wins = v["stats"]["wins"].as_i64().unwrap_or(0);
            let elims = v["stats"]["eliminations"].as_i64().unwrap_or(0);
            let matches = v["stats"]["matchesPlayed"].as_i64().unwrap_or(0);
            let peely = v["solidGoldPeelyPercent"].as_i64().unwrap_or(100);
            let eight_ball = v["scratched8BallPercent"].as_i64().unwrap_or(100);
            let stw_pl = v["stwPowerLevel"].as_i64().unwrap_or(145);

            (
                if updated_any {
                    format!("Updated Locker & Career Stats — {name}")
                } else {
                    format!("Locker & Career Stats — {name}")
                },
                format!(
                    "**Active Season:** `v{ver}` | **Locker Mode:** `{mode}`\n**V-Bucks:** `{vbucks}` | **BP Level:** `{level}`\n**Wins:** `{wins}` | **Eliminations:** `{elims}` | **Matches:** `{matches}`\n**Golden Peely:** `{peely}%` | **Scratched 8-Ball:** `{eight_ball}%` | **STW:** `PL {stw_pl}`"
                ),
                if updated_any { COLOR_GREEN } else { COLOR_GOLD },
            )
        }
        "season" => {
            let raw_version = opt_str(options, "version").map(str::trim);
            let advance = opt_bool(options, "advance").unwrap_or(false)
                || raw_version
                    .map(|value| value.eq_ignore_ascii_case("advance"))
                    .unwrap_or(false);
            if advance {
                return match admin_http
                    .post(format!("{admin_base}/api/projectr/season/advance"))
                    .json(&json!({ "requested_by": invoker }))
                    .send()
                    .await
                {
                    Ok(r) if r.status().is_success() => {
                        let body: Value = r.json().await.unwrap_or_default();
                        let next_code = body["outcome"]["activeChapterCode"]
                            .as_str()
                            .or_else(|| body["status"]["activeChapterCode"].as_str())
                            .unwrap_or("next chapter");
                        let next_build = body["outcome"]["activeBuildVersion"]
                            .as_str()
                            .or_else(|| body["status"]["liveBuildVersion"].as_str())
                            .unwrap_or("?");
                        let dll = body["outcome"]["gameserverDll"]
                            .as_str()
                            .or_else(|| body["status"]["gameserverDll"].as_str())
                            .unwrap_or("ProjectR_GS.dll");
                        let message = body["outcome"]["message"]
                            .as_str()
                            .unwrap_or("Archived standings and advanced the chapter.");
                        (
                            format!("Season Advanced to {} (v{})", next_code, next_build),
                            format!(
                                "{message}\n\n**Live build:** `v{next_build}` | **GameServer:** `{dll}`"
                            ),
                            COLOR_GREEN,
                        )
                    }
                    Ok(r) => (
                        "Season advance failed".to_string(),
                        format!(
                            "Backend returned HTTP {}. Check the admin token and backend logs.",
                            r.status()
                        ),
                        COLOR_RED,
                    ),
                    Err(e) => (
                        "Season advance failed".to_string(),
                        format!("Could not reach backend: {e}"),
                        COLOR_RED,
                    ),
                };
            }
            let Some(raw_version) = raw_version.filter(|value| !value.is_empty()) else {
                return (
                    "Missing season version".to_string(),
                    "Provide `version:<build>` to switch builds, or `advance:true` to run `/season advance`.".to_string(),
                    COLOR_RED,
                );
            };
            let version = raw_version.trim_start_matches(['v', 'V']);
            if !is_supported_build_version(version) {
                return (
                    "Unsupported Season".to_string(),
                    format!("Version `{version}` is outside the supported range `OT1 – 44.10`."),
                    COLOR_RED,
                );
            }
            let mut v = load_or_init_portal_vault(cfg);
            v["buildVersion"] = json!(version);
            save_portal_vault(&mut v, &actor);

            match admin_http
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
                            body["seasonNum"].as_u64().unwrap_or(44)
                        ),
                        COLOR_GREEN,
                    )
                }
                _ => (
                    format!("Switched Vault Season to v{version}"),
                    "Saved directly to `portal_vault.json` without needing the game launched."
                        .to_string(),
                    COLOR_GREEN,
                ),
            }
        }
        "news" => {
            let text = opt_str(options, "message")
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .unwrap_or(DEFAULT_NEWS_TEXT)
                .to_string();
            let post = opt_bool(options, "post").unwrap_or(true);
            if !post {
                return (
                    "Project R Holiday News (preview)".to_string(),
                    format!("{text}\n\n_Posting is off. Run `/news post:true` to publish to the news channel._"),
                    COLOR_GOLD,
                );
            }
            let channel_override = opt_str(options, "channel_id");
            match post_news_to_discord(client, cfg, channel_override, &text).await {
                Ok(detail) => (
                    "🎄 Project R Holiday News posted".to_string(),
                    format!("{text}\n\n**Status:** {detail}"),
                    COLOR_GREEN,
                ),
                Err(e) => (
                    "News preview (not posted)".to_string(),
                    format!("{text}\n\n⚠️ **Channel post skipped:** {e}"),
                    COLOR_GOLD,
                ),
            }
        }
        "help" => {
            let v = load_or_init_portal_vault(cfg);
            let desc = format!(
                r#"**Start here**
• `/status` — bot, vault, season, and playlist at a glance
• `/play playlist:… bots:…` — set a preset and queue a game session in one step

**Locker & Loadout**
• `/stats [wins] [eliminations] [level]` — view or edit career stats
• `/vbucks amount:<n>` — set V-Bucks (0 – 1,000,000)
• `/locker mode:<unlock_all|progression>` — switch locker mode (no options = generate a locker image)
• `/search query:<name>` — find template IDs for cosmetics
• `/grant template_id:<id>` — add a cosmetic to your locker
• `/revoke template_id:<id>` — remove a granted cosmetic
• `/loadout [slot] [template_id]` — view or change your equipped items
• `/peely skin:<peely|8ball> percent:<0–100>` — set progressive skin level

**Launcher & Hardware**
• `/launcher action:<status|prepare|launch|stop>` — control the launcher queue
• `/platform device:<id> [host_ip]` — switch target hardware and get `DefaultEngine.ini`
• `/season version:<ver>` and `/seasons` — switch or list build versions

**Modes & Multiplayer**
• `/offline` — switch to Offline Unlock-All mode
• `/online` — switch to Online Progression mode (HMAC match rewards)
• `/multiplayer [action] [playlist]` — multiplayer edition status or queue a session

**Shop & Save the World**
• `/shop [rotate]` — view or rotate the Item Shop (changes daily at 8 PM)
• `/buy item:<title or offer ID>` — buy a shop offer with offline V-Bucks
• `/stw [action] [level]` — list missions, show campaign profile, or claim a venture level

**Diagnostics & News**
• `/shield` — loopback isolation status
• `/ping` — bot gateway, vault speed, and portal address
• `/news [post] [message] [channel_id]` — preview or post the holiday / 12.41 Multiplayer teaser to the news channel

`{}` commands • Active season `{}` • Errors are visible only to you."#,
                slash_command_count(),
                v["buildVersion"].as_str().unwrap_or("44.10")
            );
            (
                "Project R Bot — Command Guide".to_string(),
                desc,
                COLOR_GOLD,
            )
        }
        "play" => {
            let playlist_opt = opt_str(options, "playlist");
            let raw_bots = opt_i64(options, "bots");
            if let Some(b) = raw_bots {
                if !(0..=99).contains(&b) {
                    return (
                        "Invalid Bot Count".to_string(),
                        "Bot fill must be between `0` and `99`.".to_string(),
                        COLOR_RED,
                    );
                }
            }
            let bots_opt = raw_bots.map(|b| b.clamp(0, 99) as u32);
            let ver_opt = opt_str(options, "version")
                .map(|v| v.trim().trim_start_matches(['v', 'V']).to_string());
            if let Some(ref ver) = ver_opt {
                if !is_supported_build_version(ver) {
                    return (
                        "Unsupported Build Version".to_string(),
                        format!("Version `{ver}` is outside the supported range `OT1 – 44.10`."),
                        COLOR_RED,
                    );
                }
            }

            let mut v = load_or_init_portal_vault(cfg);
            v["launcherPendingAction"] = json!("launch");
            v["sessionActive"] = json!(true);
            if let Some(pl) = playlist_opt {
                v["playlistId"] = json!(pl);
            }
            if let Some(bots) = bots_opt {
                v["botCount"] = json!(bots);
            }
            if let Some(ref ver) = ver_opt {
                v["buildVersion"] = json!(ver);
            }
            save_portal_vault(&mut v, &actor);

            let payload = json!({
                "action": "launch",
                "playlist_id": playlist_opt,
                "bot_count": bots_opt,
                "build_version": ver_opt,
                "requested_by": invoker
            });
            let queued_live = matches!(
                admin_http
                    .post(format!("{admin_base}/api/projectr/launcher/remote"))
                    .json(&payload)
                    .send()
                    .await,
                Ok(r) if r.status().is_success()
            );
            let raw_ver = v["buildVersion"].as_str().unwrap_or("44.10");
            let ver_label = if raw_ver.to_ascii_lowercase().starts_with("ot") {
                raw_ver.to_uppercase()
            } else {
                format!("v{raw_ver}")
            };
            (
                "Session Queued to Launch".to_string(),
                format!(
                    "**Season:** `{ver_label}` | **Playlist:** `{}` | **Bot Fill:** `{}`\n**Target Device:** `{}` | **LAN Host:** `{}`\n**Launcher:** {}\nChange device with `/platform`, or stop with `/launcher action:stop`.",
                    v["playlistId"].as_str().unwrap_or("Playlist_DefaultSolo"),
                    v["botCount"].as_u64().unwrap_or(99),
                    v["targetDevice"].as_str().unwrap_or("windows_desktop"),
                    v["lanHostIp"].as_str().unwrap_or("127.0.0.1"),
                    if queued_live {
                        "Queue updated live."
                    } else {
                        "Saved to `portal_vault.json`; open ProjectR-Launcher to run it."
                    }
                ),
                COLOR_GREEN,
            )
        }
        "seasons" => {
            let v = load_or_init_portal_vault(cfg);
            let raw_current = v["buildVersion"]
                .as_str()
                .unwrap_or("44.10")
                .trim()
                .to_lowercase();
            let current = raw_current.trim_start_matches('v').to_string();
            let mut lines = Vec::new();
            for (ver, label) in season_milestones() {
                let active = ver.to_lowercase() == raw_current || ver.to_lowercase() == current;
                if active {
                    lines.push(format!("**▶ {label} — current**"));
                } else {
                    lines.push(format!("• {label}"));
                }
            }
            let current_label = if current.starts_with("ot") {
                current.to_uppercase()
            } else {
                format!("v{current}")
            };
            (
                "Supported Seasons — OT1 through v44.10".to_string(),
                format!(
                    "**Active Season:** `{current_label}`\n\n{}\n\nSwitch with `/season version:<version>`.",
                    lines.join("\n")
                ),
                COLOR_GOLD,
            )
        }
        "ping" => {
            let started = Instant::now();
            let health = client.get(format!("{http_base}/health")).send().await;
            let elapsed_ms = started.elapsed().as_millis();
            let v = load_or_init_portal_vault(cfg);
            let ver = v["buildVersion"].as_str().unwrap_or("44.10");
            match health {
                Ok(r) if r.status().is_success() => (
                    "Pong — Project R Bot Health".to_string(),
                    format!(
                        "**Backend:** `Online` (`127.0.0.1:{}`, `{elapsed_ms} ms`)\n**Bot Gateway:** `Online` | **Commands Registered:** `{}`\n**Vault Season:** `{ver}`\n**Web Portal:** `{}` (loopback only)",
                        cfg.network.http_eos_port,
                        slash_command_count(),
                        portal_url()
                    ),
                    COLOR_GREEN,
                ),
                _ => (
                    "Pong — Bot Standby".to_string(),
                    format!(
                        "**Backend:** `Offline / Standby` (`{elapsed_ms} ms`)\n**Vault Season:** `{ver}` — command edits still save to `portal_vault.json`.\n**Web Portal:** `{}`",
                        portal_url()
                    ),
                    COLOR_GOLD,
                ),
            }
        }
        "loadout" => {
            let raw_slot = opt_str(options, "slot").unwrap_or("").trim().to_lowercase();
            let tid_opt = opt_str(options, "template_id")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let slot_info = if raw_slot.is_empty() {
                None
            } else {
                LOADOUT_SLOTS
                    .iter()
                    .find(|(alias, _, _)| *alias == raw_slot)
                    .copied()
            };
            if !raw_slot.is_empty() && slot_info.is_none() {
                return (
                    "Unknown Loadout Slot".to_string(),
                    "Use one of: `outfit`, `back_bling`, `pickaxe`, `glider`, `emote`, `wrap`, `shoes`, `vehicle`."
                        .to_string(),
                    COLOR_RED,
                );
            }
            let mut v = load_or_init_portal_vault(cfg);
            if !v["equipped"].is_object() {
                v["equipped"] = json!({});
            }
            if let (Some((_, key, label)), Some(tid)) = (slot_info, tid_opt.as_ref()) {
                if tid.chars().count() > 160 {
                    return (
                        "Invalid Template ID".to_string(),
                        "Template IDs are 1 - 160 characters long. Find IDs with `/search`."
                            .to_string(),
                        COLOR_RED,
                    );
                }
                v["equipped"][key] = json!(tid);
                save_portal_vault(&mut v, &actor);
                let name = item_display_name(&v, tid);
                let mode = v["progressionMode"].as_str().unwrap_or("unlock_all");
                return (
                    format!("Equipped {label}: {name}"),
                    format!(
                        "**Slot:** {label}\n**Template ID:** `{tid}`\n**Locker Mode:** `{mode}`\nView the full loadout with `/loadout`, or find more items with `/search`."
                    ),
                    COLOR_GREEN,
                );
            }
            let mut lines = Vec::new();
            for (_, key, label) in LOADOUT_SLOTS {
                if let Some((_, wanted_key, _)) = slot_info {
                    if wanted_key != *key {
                        continue;
                    }
                }
                let tid = v["equipped"][key].as_str().unwrap_or("");
                if tid.is_empty() {
                    lines.push(format!("• **{label}:** `empty`"));
                } else {
                    lines.push(format!(
                        "• **{label}:** {} (`{tid}`)",
                        item_display_name(&v, tid)
                    ));
                }
            }
            let title = match slot_info {
                Some((_, _, label)) => format!("Equipped {label}"),
                None => format!(
                    "Equipped Loadout — {}",
                    v["displayName"].as_str().unwrap_or("ProjectRPlayer")
                ),
            };
            (
                title,
                format!(
                    "{}\n\nChange a slot with `/loadout slot:<outfit|back_bling|pickaxe|glider|emote|wrap|shoes|vehicle> template_id:<id>`.\nFind template IDs with `/search`.",
                    lines.join("\n")
                ),
                COLOR_GOLD,
            )
        }
        "search" => {
            let query = opt_str(options, "query").unwrap_or("").trim().to_string();
            if query.chars().count() < 2 {
                return (
                    "Search Query Too Short".to_string(),
                    "Type at least 2 characters to search cosmetics.".to_string(),
                    COLOR_RED,
                );
            }
            let raw_cat = opt_str(options, "category").unwrap_or("all").to_lowercase();
            let wanted_cat = match raw_cat.as_str() {
                "all" => None,
                "outfits" => Some("Outfits"),
                "back_blings" => Some("Back Blings"),
                "pickaxes" => Some("Pickaxes"),
                "gliders" => Some("Gliders"),
                "emotes" => Some("Emotes"),
                "wraps" => Some("Wraps"),
                "kicks" => Some("Kicks"),
                "vehicles" => Some("Vehicles"),
                "jam_tracks" => Some("Jam Tracks"),
                "extras" => Some("Extras"),
                "exclusives" => Some("Exclusives"),
                _ => {
                    return (
                        "Unknown Category".to_string(),
                        "Use a category from the `/search` choices, or leave it out for all items."
                            .to_string(),
                        COLOR_RED,
                    );
                }
            };
            let limit = opt_i64(options, "limit").unwrap_or(8).clamp(1, 15) as usize;
            let index = locker_image::load_or_fetch_metadata_index(client).await;
            if index.is_empty() {
                return (
                    "Cosmetic Index Not Ready".to_string(),
                    "The cosmetic index is empty. Run `/locker` once, then try `/search` again."
                        .to_string(),
                    COLOR_RED,
                );
            }
            let q = query.to_lowercase();
            let mut matches: Vec<&locker_image::CosmeticMeta> = index
                .values()
                .filter(|m| {
                    if let Some(cat) = wanted_cat {
                        if m.category != cat {
                            return false;
                        }
                    }
                    if raw_cat == "exclusives" && !m.exclusive {
                        return false;
                    }
                    m.name.to_lowercase().contains(&q)
                        || m.id.to_lowercase().contains(&q)
                        || m.template_id.to_lowercase().contains(&q)
                })
                .collect();
            matches.sort_by(|a, b| {
                let a_start = !a.name.to_lowercase().starts_with(&q);
                let b_start = !b.name.to_lowercase().starts_with(&q);
                a_start
                    .cmp(&b_start)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
            if matches.is_empty() {
                let cat_note = match wanted_cat {
                    Some(cat) => format!(" in **{cat}**"),
                    None => String::new(),
                };
                return (
                    "No Cosmetics Found".to_string(),
                    format!(
                        "No item matches `{query}`{cat_note}. Try a shorter name, or remove the category filter."
                    ),
                    COLOR_GOLD,
                );
            }
            let total = matches.len();
            let shown: Vec<&locker_image::CosmeticMeta> = matches.into_iter().take(limit).collect();
            let lines: Vec<String> = shown
                .iter()
                .map(|m| {
                    let season = if m.season_num > 0 {
                        format!(" • S{}", m.season_num)
                    } else {
                        String::new()
                    };
                    let exclusive = if m.exclusive { " • Exclusive" } else { "" };
                    format!(
                        "• **{}** — {} • {}{}{}\n  `{}`",
                        m.name, m.category, m.rarity, season, exclusive, m.template_id
                    )
                })
                .collect();
            (
                format!(
                    "Cosmetic Search: \"{query}\" ({total} match{})",
                    if total == 1 { "" } else { "es" }
                ),
                format!(
                    "{}\n\nShowing `{}` of `{total}`. Grant with `/grant template_id:<id>` or equip with `/loadout slot:<slot> template_id:<id>`.",
                    lines.join("\n"),
                    shown.len()
                ),
                COLOR_GOLD,
            )
        }
        "revoke" => {
            let tid = opt_str(options, "template_id").unwrap_or("").trim();
            if tid.is_empty() || tid.chars().count() > 160 {
                return (
                    "Invalid Template ID".to_string(),
                    "Provide a template ID to remove from your granted items. Find IDs with `/search`."
                        .to_string(),
                    COLOR_RED,
                );
            }
            let mut v = load_or_init_portal_vault(cfg);
            let before = v["grantedItems"].as_array().map(|a| a.len()).unwrap_or(0);
            let mut removed: Option<(String, String)> = None;
            if let Some(arr) = v["grantedItems"].as_array_mut() {
                if let Some(pos) = arr.iter().position(|x| {
                    x["templateId"]
                        .as_str()
                        .map(|s| s.eq_ignore_ascii_case(tid))
                        .unwrap_or(false)
                }) {
                    let item = arr.remove(pos);
                    let name = item["name"]
                        .as_str()
                        .map(ToString::to_string)
                        .unwrap_or_else(|| prettify_template_name(tid));
                    removed = Some((name, item["templateId"].as_str().unwrap_or(tid).to_string()));
                }
            }
            let Some((name, removed_tid)) = removed else {
                return (
                    "Item Not Found in Locker".to_string(),
                    format!(
                        "`{tid}` is not in your granted items. Use `/stats` or the portal to view your locker."
                    ),
                    COLOR_RED,
                );
            };
            save_portal_vault(&mut v, &actor);
            let after = v["grantedItems"].as_array().map(|a| a.len()).unwrap_or(0);
            (
                format!("Removed: {name}"),
                format!(
                    "Removed `{removed_tid}` from your locker (`{before}` → `{after}` tracked items). In `unlock_all` mode, all released items stay unlocked."
                ),
                COLOR_GREEN,
            )
        }
        "buy" => {
            let raw = opt_str(options, "item").unwrap_or("").trim();
            if raw.is_empty() {
                return (
                    "Missing Item".to_string(),
                    "Provide an item title or offer ID from `/shop`, for example `/buy item:Star Wand`."
                        .to_string(),
                    COLOR_RED,
                );
            }
            let mut v = load_or_init_portal_vault(cfg);
            let needle = raw.to_lowercase();
            let offers = v["shopOffers"].as_array().cloned().unwrap_or_default();
            let found = offers
                .iter()
                .find(|o| {
                    o["offerId"]
                        .as_str()
                        .map(|s| s.to_lowercase() == needle)
                        .unwrap_or(false)
                })
                .or_else(|| {
                    offers.iter().find(|o| {
                        o["title"]
                            .as_str()
                            .map(|s| s.to_lowercase() == needle)
                            .unwrap_or(false)
                    })
                })
                .or_else(|| {
                    offers.iter().find(|o| {
                        o["title"]
                            .as_str()
                            .map(|s| s.to_lowercase().contains(&needle))
                            .unwrap_or(false)
                            || o["offerId"]
                                .as_str()
                                .map(|s| s.to_lowercase().contains(&needle))
                                .unwrap_or(false)
                    })
                })
                .cloned();
            let Some(offer) = found else {
                let list = offers
                    .iter()
                    .take(8)
                    .map(|o| {
                        format!(
                            "• **{}** — `{} V-Bucks` (`{}`)",
                            o["title"].as_str().unwrap_or("Item"),
                            o["priceVbucks"].as_i64().unwrap_or(0),
                            o["offerId"].as_str().unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                return (
                    "Item Not in Current Shop".to_string(),
                    format!(
                        "No shop offer matches `{raw}`.\n\n**Current rotation:**\n{list}\n\nRotate with `/shop rotate:True`."
                    ),
                    COLOR_RED,
                );
            };
            let title = offer["title"].as_str().unwrap_or("Item").to_string();
            let offer_id = offer["offerId"].as_str().unwrap_or("").to_string();
            let price = offer["priceVbucks"].as_i64().unwrap_or(0);
            let template_id = offer["templateId"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_string();
            if template_id.is_empty() {
                return (
                    "Shop Offer Incomplete".to_string(),
                    "This offer has no template ID in the local vault. Open the web portal once to sync the shop rotation, then try `/buy` again."
                        .to_string(),
                    COLOR_RED,
                );
            }
            let balance = v["vbucks"].as_i64().unwrap_or(0);
            if balance < price {
                return (
                    "Purchase Failed".to_string(),
                    format!(
                        "Not enough V-Bucks (`{balance} < {price}`). Add V-Bucks with `/vbucks amount:<n>`, then try again."
                    ),
                    COLOR_RED,
                );
            }
            let already_owned = v["grantedItems"]
                .as_array()
                .map(|arr| {
                    arr.iter().any(|x| {
                        x["templateId"]
                            .as_str()
                            .map(|s| s.eq_ignore_ascii_case(&template_id))
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            v["vbucks"] = json!(balance - price);
            if !already_owned {
                let season_added = v["buildVersion"].as_str().unwrap_or("44.10").to_string();
                let item = json!({
                    "templateId": template_id,
                    "name": title,
                    "category": offer["category"].as_str().unwrap_or("Other"),
                    "rarity": offer["rarity"].as_str().unwrap_or("Epic"),
                    "seasonAdded": season_added,
                    "grantedAt": "offline-bot"
                });
                if let Some(arr) = v["grantedItems"].as_array_mut() {
                    arr.insert(0, item);
                } else {
                    v["grantedItems"] = json!([item]);
                }
            }
            save_portal_vault(&mut v, &actor);
            let new_balance = v["vbucks"].as_i64().unwrap_or(0);
            (
                format!("Purchased {title}"),
                format!(
                    "**Price:** `-{price} V-Bucks` | **New Balance:** `{new_balance} V-Bucks`\n**Offer ID:** `{offer_id}`\n{}\nRotate with `/shop rotate:True`, or view it in the web **Locker & Stats** tab.",
                    if already_owned {
                        "This item was already in your locker (one entry kept)."
                    } else {
                        "Added to your offline locker."
                    }
                ),
                COLOR_GREEN,
            )
        }
        "launcher" => {
            let action = opt_str(options, "action").unwrap_or("status");
            if action == "status" {
                match admin_http
                    .get(format!("{admin_base}/api/projectr/launcher/remote"))
                    .send()
                    .await
                {
                    Ok(r) if r.status().is_success() => {
                        let s: Value = r.json().await.unwrap_or_default();
                        return (
                            "ProjectR-Launcher Status".to_string(),
                            format!(
                                "**Session Active:** `{}`\n**Version:** `v{}`\n**Playlist:** `{}`\n**Bot Fill:** `{}`\n**Pending Action:** `{}`",
                                s["session_active"].as_bool().unwrap_or(false),
                                s["build_version"].as_str().unwrap_or("44.10"),
                                s["playlist_id"].as_str().unwrap_or("Playlist_DefaultSolo"),
                                s["bot_count"].as_u64().unwrap_or(99),
                                s["pending_action"].as_str().unwrap_or("none")
                            ),
                            COLOR_GOLD,
                        );
                    }
                    _ => {
                        let v = load_or_init_portal_vault(cfg);
                        return (
                            "ProjectR-Launcher Standby Vault".to_string(),
                            format!(
                                "**Session Active:** `{}`\n**Version:** `v{}`\n**Playlist:** `{}`\n**Bot Fill:** `{}`\n**Queued Action:** `{}`",
                                v["sessionActive"].as_bool().unwrap_or(false),
                                v["buildVersion"].as_str().unwrap_or("44.10"),
                                v["playlistId"].as_str().unwrap_or("Playlist_DefaultSolo"),
                                v["botCount"].as_u64().unwrap_or(99),
                                v["launcherPendingAction"].as_str().unwrap_or("none")
                            ),
                            COLOR_GOLD,
                        );
                    }
                }
            }

            let playlist_opt = opt_str(options, "playlist");
            let bots_opt = opt_i64(options, "bots").map(|b| b.clamp(0, 99) as u32);
            let ver_opt = opt_str(options, "version")
                .map(|v| v.trim().trim_start_matches(['v', 'V']).to_string());
            if let Some(ref ver) = ver_opt {
                if !is_supported_build_version(ver) {
                    return (
                        "Unsupported Build Version".to_string(),
                        format!("Version `{ver}` is outside the supported range `OT1 – 44.10`."),
                        COLOR_RED,
                    );
                }
            }

            let mut v = load_or_init_portal_vault(cfg);
            v["launcherPendingAction"] = json!(action);
            if let Some(pl) = playlist_opt {
                v["playlistId"] = json!(pl);
            }
            if let Some(bots) = bots_opt {
                v["botCount"] = json!(bots);
            }
            if let Some(ref ver) = ver_opt {
                v["buildVersion"] = json!(ver);
            }
            if action == "launch" {
                v["sessionActive"] = json!(true);
            } else if action == "stop" {
                v["sessionActive"] = json!(false);
            }
            save_portal_vault(&mut v, &actor);

            let payload = json!({
                "action": action,
                "playlist_id": playlist_opt,
                "bot_count": bots_opt,
                "build_version": ver_opt,
                "requested_by": invoker
            });
            match admin_http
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
                            "Sent `{action}` to `ProjectR-Launcher` (Version `v{}`, Playlist `{}`, Bots `{}`).",
                            s["build_version"].as_str().unwrap_or("44.10"),
                            s["playlist_id"].as_str().unwrap_or("Playlist_DefaultSolo"),
                            s["bot_count"].as_u64().unwrap_or(99)
                        ),
                        COLOR_GREEN,
                    )
                }
                _ => (
                    format!("Launcher Preset Queued (Game Closed): {action}"),
                    format!(
                        "Saved `{action}` to `portal_vault.json` (Version `v{}`, Playlist `{}`, Bots `{}`).",
                        v["buildVersion"].as_str().unwrap_or("44.10"),
                        v["playlistId"].as_str().unwrap_or("Playlist_DefaultSolo"),
                        v["botCount"].as_u64().unwrap_or(99)
                    ),
                    COLOR_GREEN,
                ),
            }
        }
        "locker" => {
            let multiplayer_only = cfg.project.is_multiplayer();
            let mode = if multiplayer_only || opt_str(options, "mode") == Some("progression") {
                "progression"
            } else {
                "unlock_all"
            };
            let mut v = load_or_init_portal_vault(cfg);
            v["progressionMode"] = json!(mode);
            save_portal_vault(&mut v, &actor);

            match admin_http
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
                _ => (
                    format!("Locker Mode Saved: {mode}"),
                    "Saved directly to `portal_vault.json` without needing the game launched."
                        .to_string(),
                    COLOR_GREEN,
                ),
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
            let mut v = load_or_init_portal_vault(cfg);
            let exists = v["grantedItems"]
                .as_array()
                .map(|arr| {
                    arr.iter().any(|x| {
                        x["templateId"]
                            .as_str()
                            .map(|s| s.eq_ignore_ascii_case(tid))
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            if !exists {
                let season_added = v["buildVersion"].as_str().unwrap_or("44.10").to_string();
                let item = json!({
                    "templateId": tid,
                    "name": prettify_template_name(tid),
                    "category": infer_item_category(tid),
                    "rarity": "Epic",
                    "seasonAdded": season_added,
                    "grantedAt": "offline-bot"
                });
                if let Some(arr) = v["grantedItems"].as_array_mut() {
                    arr.insert(0, item);
                } else {
                    v["grantedItems"] = json!([item]);
                }
                save_portal_vault(&mut v, &actor);
            }

            match admin_http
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
                _ => (
                    "Cosmetic Granted to Vault".to_string(),
                    format!(
                        "Added `{tid}` to `portal_vault.json` without needing the game launched."
                    ),
                    COLOR_GREEN,
                ),
            }
        }
        "vbucks" => {
            let amount = opt_i64(options, "amount")
                .unwrap_or(13500)
                .clamp(0, 1_000_000);
            let mut v = load_or_init_portal_vault(cfg);
            v["vbucks"] = json!(amount);
            save_portal_vault(&mut v, &actor);

            match admin_http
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
                _ => (
                    "V-Bucks Saved to Vault".to_string(),
                    format!(
                        "Balance set to **{amount} V-Bucks** without needing the game launched."
                    ),
                    COLOR_GREEN,
                ),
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

            let mut v = load_or_init_portal_vault(cfg);
            if skin == "8ball" {
                v["scratched8BallPercent"] = json!(pct);
            } else {
                v["solidGoldPeelyPercent"] = json!(pct);
            }
            save_portal_vault(&mut v, &actor);

            match admin_http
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
                _ => (
                    format!("{label} Saved to Vault"),
                    format!("Set **{label}** to **{pct}%** (Level `{level}`) without needing the game launched."),
                    COLOR_GREEN,
                ),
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
                    let summary = s["curator_summary"]
                        .as_str()
                        .unwrap_or("ProjectR-ShopAI Catalog");
                    (
                        if rotate {
                            "ProjectR-ShopAI Rotated".to_string()
                        } else {
                            "ProjectR-ShopAI Daily Item Shop (8 PM)".to_string()
                        },
                        format!("{summary}\n\n{}", lines.join("\n")),
                        COLOR_GOLD,
                    )
                }
                _ => {
                    let mut v = load_or_init_portal_vault(cfg);
                    if rotate {
                        if let Some(arr) = v["shopOffers"].as_array_mut() {
                            if !arr.is_empty() {
                                arr.rotate_left(1);
                            }
                        }
                        save_portal_vault(&mut v, &actor);
                    }
                    let mut lines = Vec::new();
                    if let Some(arr) = v["shopOffers"].as_array() {
                        for item in arr.iter().take(8) {
                            let title = item["title"].as_str().unwrap_or("Item");
                            let section = item["section"].as_str().unwrap_or("Featured");
                            let price = item["priceVbucks"].as_i64().unwrap_or(0);
                            lines.push(format!("• **{title}** ({section}) — `{price} V-Bucks`"));
                        }
                    }
                    (
                        if rotate {
                            "ProjectR-ShopAI Rotated (Vault)".to_string()
                        } else {
                            "ProjectR-ShopAI Daily Item Shop (Vault)".to_string()
                        },
                        lines.join("\n"),
                        COLOR_GOLD,
                    )
                }
            }
        }
        "offline" => {
            let mut v = load_or_init_portal_vault(cfg);
            v["progressionMode"] = json!("unlock_all");
            save_portal_vault(&mut v, &actor);
            match admin_http
                .post(format!("{admin_base}/api/projectr/admin/mode"))
                .json(&json!({ "progression_mode": "unlock_all", "account_id": "ProjectR_OfflineUser" }))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => {
                    let body: Value = r.json().await.unwrap_or_default();
                    (
                        "Offline Mode Active".to_string(),
                        format!(
                            "**Locker Mode:** `unlock_all`\n**Athena Items:** `{}`\n**V-Bucks:** use `/vbucks` to edit. Match rewards do not need HMAC signatures in offline mode. Switch back with `/online`.",
                            body["athenaItemCount"].as_u64().unwrap_or(0)
                        ),
                        COLOR_GREEN,
                    )
                }
                Ok(r) if r.status() == reqwest::StatusCode::BAD_REQUEST => {
                    let body: Value = r.json().await.unwrap_or_default();
                    (
                        "Offline Mode Rejected".to_string(),
                        body["error"]
                            .as_str()
                            .unwrap_or("This backend edition only allows progression mode.")
                            .to_string(),
                        COLOR_RED,
                    )
                }
                _ => (
                    "Offline Mode Saved (Standby)".to_string(),
                    "Backend is offline. Saved `unlock_all` to the local portal vault; start the backend and run `/offline` again.".to_string(),
                    COLOR_GOLD,
                ),
            }
        }
        "online" => {
            let mut v = load_or_init_portal_vault(cfg);
            v["progressionMode"] = json!("progression");
            save_portal_vault(&mut v, &actor);
            match admin_http
                .post(format!("{admin_base}/api/projectr/admin/mode"))
                .json(&json!({ "progression_mode": "progression", "account_id": "ProjectR_OfflineUser" }))
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => {
                    let body: Value = r.json().await.unwrap_or_default();
                    let vault = admin_http
                        .get(format!("{admin_base}/api/projectr/admin/vault"))
                        .send()
                        .await
                        .ok()
                        .filter(|resp| resp.status().is_success());
                    let vault_json: Value = match vault {
                        Some(resp) => resp.json().await.unwrap_or_default(),
                        None => Value::Null,
                    };
                    (
                        "Online Progression Mode Active".to_string(),
                        format!(
                            "**Locker Mode:** `progression`\n**V-Bucks:** `{}` | **Battle Pass Level:** `{}`\n**Athena Items:** `{}`\nOnline rewards commit only through HMAC-signed `POST /api/projectr/match/reward`. Switch to Unlock-All with `/offline`.",
                            vault_json["vbucks"].as_i64().unwrap_or(0),
                            vault_json["battle_pass_level"].as_u64().unwrap_or(1),
                            body["athenaItemCount"].as_u64().unwrap_or(0)
                        ),
                        COLOR_GREEN,
                    )
                }
                _ => (
                    "Online Mode Saved (Standby)".to_string(),
                    "Backend is offline. Saved `progression` to the local portal vault; start the backend and run `/online` again.".to_string(),
                    COLOR_GOLD,
                ),
            }
        }
        "multiplayer" => {
            let action = opt_str(options, "action").unwrap_or("status");
            let site = "https://project-r-multiplayer-42pxnu.freebuff.site";
            let edition = if cfg.project.is_multiplayer() {
                "multiplayer"
            } else {
                "offline"
            };
            if action == "queue" || action == "stop" {
                let launcher_action = if action == "stop" { "stop" } else { "launch" };
                let payload = json!({
                    "action": launcher_action,
                    "playlist_id": opt_str(options, "playlist"),
                    "requested_by": invoker
                });
                return match admin_http
                    .post(format!("{admin_base}/api/projectr/launcher/remote"))
                    .json(&payload)
                    .send()
                    .await
                {
                    Ok(r) if r.status().is_success() => {
                        let s: Value = r.json().await.unwrap_or_default();
                        (
                            format!("Multiplayer Session: {launcher_action}"),
                            format!(
                                "**Edition:** `{edition}`\n**Playlist:** `{}`\n**Launcher Action:** `{}`\n**Site:** {site}\nUse a separate account and data folder for multiplayer. Offline saves never sync.",
                                s["playlist_id"].as_str().unwrap_or("Playlist_DefaultSolo"),
                                s["pending_action"].as_str().unwrap_or(launcher_action)
                            ),
                            COLOR_GREEN,
                        )
                    }
                    _ => (
                        "Multiplayer Launcher Unavailable".to_string(),
                        format!(
                            "Could not queue `{launcher_action}` on the launcher API. Start `ProjectR-Backend` and `ProjectR-Launcher` first.\n**Multiplayer site:** {site}"
                        ),
                        COLOR_RED,
                    ),
                };
            }
            let warning = if cfg.project.is_multiplayer() {
                "This bot is already running against the multiplayer edition."
            } else {
                "This bot is using the offline edition config. Start the separate multiplayer edition with `PROJECTR_EDITION=multiplayer` (own data folder and ports)."
            };
            (
                "Project R Multiplayer Edition".to_string(),
                format!(
                    "**Current Edition:** `{edition}`\n**Site:** {site}\n**Ports:** portal `3100` • backend `3651` • XMPP `3652` • admin `3653` • UDP `7778`\n**Chat/Party:** XMPP `ws://127.0.0.1:3652`\n**Isolation:** progression only; offline saves never sync.\n{warning}\nQueue with `/multiplayer action:queue playlist:<id>`."
                ),
                COLOR_GOLD,
            )
        }
        "stw" => {
            let stw_action = opt_str(options, "action").unwrap_or("missions");
            if stw_action == "profile" {
                return match admin_http
                    .get(format!(
                        "{admin_base}/api/projectr/stw/campaign/ProjectR_OfflineUser"
                    ))
                    .send()
                    .await
                {
                    Ok(r) if r.status().is_success() => {
                        let s: Value = r.json().await.unwrap_or_default();
                        let profile = &s["profile"];
                        (
                            "Save the World — Campaign Profile".to_string(),
                            format!(
                                "**Power Level:** `{}` | **Research Level:** `{}`\n**Ventures Level:** `{}`\n**Heroes:** `{}` | **Schematics:** `{}` | **Missions Played:** `{}`\n**Commander Level:** `{}`",
                                s["fortStats"]["powerLevel"].as_u64().or_else(|| profile["power_level"].as_u64()).unwrap_or(1),
                                s["fortStats"]["researchLevel"].as_u64().or_else(|| profile["research_level"].as_u64()).unwrap_or(1),
                                s["venturesLevel"].as_u64().unwrap_or(0),
                                profile["heroes"].as_array().map(|a| a.len()).unwrap_or(0),
                                profile["schematics"].as_array().map(|a| a.len()).unwrap_or(0),
                                profile["mission_history"].as_array().map(|a| a.len()).unwrap_or(0),
                                profile["commander_level"].as_u64().unwrap_or(1)
                            ),
                            COLOR_GOLD,
                        )
                    }
                    _ => (
                        "STW Campaign Unavailable".to_string(),
                        "Start `ProjectR-Backend` and retry `/stw action:profile`.".to_string(),
                        COLOR_RED,
                    ),
                };
            }
            if stw_action == "claim_venture" {
                let level = opt_i64(options, "level").unwrap_or(1).clamp(1, 100) as u32;
                return match admin_http
                    .post(format!("{admin_base}/api/projectr/stw/campaign/ProjectR_OfflineUser/ventures/claim"))
                    .json(&json!({ "level": level }))
                    .send()
                    .await
                {
                    Ok(r) if r.status().is_success() => {
                        let s: Value = r.json().await.unwrap_or_default();
                        (
                            format!("Venture Level {level} Claimed"),
                            format!(
                                "**Reward:** `{}`\n**Venture XP:** `{}`",
                                s["reward"].as_str().or_else(|| s["reward"]["item"].as_str()).unwrap_or("Venture reward granted"),
                                s["ventures"]["xp"].as_u64().unwrap_or(0)
                            ),
                            COLOR_GREEN,
                        )
                    }
                    Ok(r) if r.status() == reqwest::StatusCode::BAD_REQUEST => {
                        let s: Value = r.json().await.unwrap_or_default();
                        (
                            "Venture Claim Rejected".to_string(),
                            s["error"].as_str().unwrap_or("Venture level is already claimed or locked.").to_string(),
                            COLOR_RED,
                        )
                    }
                    _ => (
                        "Venture Claim Failed".to_string(),
                        "Start `ProjectR-Backend` and retry.".to_string(),
                        COLOR_RED,
                    ),
                };
            }
            match client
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
                        format!(
                            "Twine Peaks & 144 Schematics Unlocked:\n\n{}",
                            lines.join("\n")
                        ),
                        COLOR_GOLD,
                    )
                }
                _ => {
                    let v = load_or_init_portal_vault(cfg);
                    let pl = v["stwPowerLevel"].as_u64().unwrap_or(145);
                    (
                    format!("Save the World — Power Level {pl}"),
                    "Twine Peaks & 144 Schematics Unlocked:\n\n• **Stonewood**: Fight the Storm (PL 5) (`+50 V-Bucks`)\n• **Plankerton**: Ride the Lightning (PL 34) (`+75 V-Bucks`)\n• **Canny Valley**: Deliver the Bomb (PL 70) (`+100 V-Bucks`)\n• **Twine Peaks**: Category 4 Storm (PL 145) (`+200 V-Bucks`)\n• **Twine Peaks**: Mythic Storm King (PL 140) (`+250 V-Bucks`)".to_string(),
                    COLOR_GOLD,
                )
                }
            }
        }
        "shield" => match admin_http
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
                        "**Loopback Isolation:** `{isolated}`\n**Status Events:** `{events}`\n**Latest:** {last}\n**Anti-Cheat:** None (removed from Project R)"
                    ),
                    COLOR_GREEN,
                )
            }
            _ => {
                let v = load_or_init_portal_vault(cfg);
                (
                    "ProjectR-Shield Isolation Status".to_string(),
                    format!(
                        "**Loopback Isolation:** `true` (`127.0.0.1:3553`)\n**Target Device:** `{}`\n**Anti-Cheat:** None (removed from Project R)\n**Vault Sync:** Active without launching Fortnite",
                        v["targetDevice"].as_str().unwrap_or("windows_desktop")
                    ),
                    COLOR_GREEN,
                )
            }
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
                    "Use a private LAN IPv4 address (192.168.x.x, 10.x.x.x, 172.16-31.x.x, 100.64-127.x.x for Tailscale, or 127.0.0.1).".to_string(),
                    COLOR_RED,
                );
            }
            let effective_ip = if host_ip.is_empty() {
                cfg.advertised_host()
            } else {
                host_ip
            };

            let mut v = load_or_init_portal_vault(cfg);
            v["targetDevice"] = json!(device.id());
            v["lanHostIp"] = json!(effective_ip);
            save_portal_vault(&mut v, &actor);

            let payload = json!({
                "target_device": device,
                "lan_host_ip": effective_ip,
                "requested_by": invoker
            });
            let _ = admin_http
                .post(format!("{admin_base}/api/projectr/launcher/remote"))
                .json(&payload)
                .send()
                .await;

            let ini_preview = generate_device_engine_ini(
                effective_ip,
                cfg.network.http_eos_port,
                cfg.network.xmpp_ws_port,
            );
            let extra = if device == TargetDevicePlatform::Ps5Jailbroken {
                "\n**PS5 PKG Fix:** Do NOT install native PS5 builds as `.pkg` (causes `CE-100028-1`). Copy decrypted folder to `/data/games/ProjectR/` or exFAT USB + enable `kstuff` -> launch directly via **Itemzflow**."
            } else if device == TargetDevicePlatform::IosChapter1S3 {
                "\n**iOS (Chapter 1 Season 3, v3.5):** Use a decrypted `.ipa`, append `-skippatchcheck -epicapp=Fortnite -epicenv=Prod -epicportal -nossl -NOSSLPINNING` to `Payload/FortniteClient.app/ue4commandline.txt`, set the iPhone Wi-Fi HTTP Proxy to this host, trust `projectr-root-ca.crt`, then install via the portal OTA manifest or sideload with Sideloadly / AltStore."
            } else if device == TargetDevicePlatform::Ps4Jailbroken {
                "\n**PS4 (PS4 / Slim / Pro):** Build a PS4 Fake PKG with `orbis-pub-gen` (put `DefaultEngine.ini` in `Image0/FortniteGame/Config/` first), install it with GoldHEN, and connect over the LAN Bridge."
            } else if device == TargetDevicePlatform::SwitchJailbroken {
                "\n**Nintendo Switch:** Switch 1 / Lite / OLED with Atmosphere homebrew only. Switch 2 has no public homebrew yet."
            } else if device == TargetDevicePlatform::Android {
                "\n**Android (APK):** Patch a Fortnite Android APK with `patch_android_apk.py` (adds `assets/UE4CommandLine.txt`), re-sign it with `zipalign` + `apksigner`, install it, and keep the phone on the same Wi-Fi or a private Tailscale network."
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

    // Always register commands ONCE globally and clear any per-guild overrides
    // so Discord never displays duplicate commands in a server.
    let global_url = format!("{DISCORD_API_BASE}/applications/{app_id}/commands");
    let resp = client
        .put(&global_url)
        .header("Authorization", &auth_header)
        .header("User-Agent", "DiscordBot (ProjectR, 1.0.0)")
        .json(&commands)
        .send()
        .await
        .map_err(|e| format!("Failed registering slash commands: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("Discord command sync HTTP {status}: {text}"));
    }

    let mut guild_ids_to_clear: Vec<String> = Vec::new();
    let configured_guild = cfg.discord.guild_id.trim();
    if !configured_guild.is_empty() && configured_guild.chars().all(|c| c.is_ascii_digit()) {
        guild_ids_to_clear.push(configured_guild.to_string());
    }
    if let Ok(guilds_resp) = client
        .get(format!("{DISCORD_API_BASE}/users/@me/guilds"))
        .header("Authorization", &auth_header)
        .header("User-Agent", "DiscordBot (ProjectR, 1.0.0)")
        .send()
        .await
    {
        if guilds_resp.status().is_success() {
            if let Ok(arr) = guilds_resp.json::<Vec<Value>>().await {
                for g in arr {
                    if let Some(gid) = g["id"].as_str() {
                        if !guild_ids_to_clear.iter().any(|existing| existing == gid) {
                            guild_ids_to_clear.push(gid.to_string());
                        }
                    }
                }
            }
        }
    }
    for gid in guild_ids_to_clear {
        let _ = client
            .put(format!(
                "{DISCORD_API_BASE}/applications/{app_id}/guilds/{gid}/commands"
            ))
            .header("Authorization", &auth_header)
            .header("User-Agent", "DiscordBot (ProjectR, 1.0.0)")
            .json(&json!([]))
            .send()
            .await;
    }

    Ok(count)
}

async fn run_discord_gateway_loop(
    token: String,
    cfg: ProjectRConfig,
    shared: Arc<Mutex<BotRuntimeState>>,
) {
    let client = Client::builder()
        .timeout(Duration::from_secs(45))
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
            eprintln!("[ProjectR-Bot] Slash command registration failed (commands will not appear in Discord): {e}");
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
            let raw = match inbound {
                Ok(Message::Text(text)) => text,
                Ok(Message::Close(frame)) => {
                    if let Some(cf) = frame {
                        let close_code: u16 = cf.code.into();
                        eprintln!(
                            "[ProjectR-Bot] Discord gateway closed: code {} ({})",
                            close_code, cf.reason
                        );
                        if close_code == 4004 {
                            eprintln!("[ProjectR-Bot] Invalid Discord bot token. Set DISCORD_BOT_TOKEN to a valid token and restart.");
                        } else if close_code == 4014 {
                            eprintln!("[ProjectR-Bot] Discord refused gateway intents (4014). Check the bot intents in the Developer Portal.");
                        }
                    } else {
                        eprintln!("[ProjectR-Bot] Discord gateway closed.");
                    }
                    break;
                }
                Ok(_) => continue,
                Err(e) => {
                    eprintln!("[ProjectR-Bot] Discord gateway read error: {e}");
                    break;
                }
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
                                let app_id = data["application_id"].as_str().unwrap_or("");
                                let cmd_name = data["data"]["name"].as_str().unwrap_or("");
                                let options = data["data"]["options"]
                                    .as_array()
                                    .cloned()
                                    .unwrap_or_default();
                                let invoker = data["member"]["user"]["username"]
                                    .as_str()
                                    .or_else(|| data["user"]["username"].as_str())
                                    .unwrap_or("DiscordUser");
                                let invoker_id = data["member"]["user"]["id"]
                                    .as_str()
                                    .or_else(|| data["user"]["id"].as_str())
                                    .unwrap_or("");

                                let cb_url = format!(
                                    "{DISCORD_API_BASE}/interactions/{id}/{token_str}/callback"
                                );
                                let patch_url = format!(
                                    "{DISCORD_API_BASE}/webhooks/{app_id}/{token_str}/messages/@original"
                                );

                                // Discord requires an initial response within 3 seconds.
                                // Defer every command first, then edit the original
                                // response after the backend or renderer finishes.
                                let deferred = rest_client
                                    .post(&cb_url)
                                    .json(&json!({ "type": 5, "data": { "flags": 64 } }))
                                    .send()
                                    .await
                                    .map(|r| r.status().is_success())
                                    .unwrap_or(false);
                                if !deferred {
                                    eprintln!(
                                        "[ProjectR-Bot] Deferred callback failed for /{cmd_name}; the follow-up edit may fail."
                                    );
                                }

                                if cmd_name == "locker" && opt_str(&options, "mode").is_none() {
                                    let index =
                                        locker_image::load_or_fetch_metadata_index(&rest_client)
                                            .await;
                                    let source = opt_str(&options, "source").unwrap_or("account");
                                    let target = opt_str(&options, "target").unwrap_or("");
                                    let theme = if opt_str(&options, "theme") == Some("fortnite_gg")
                                    {
                                        locker_image::LockerTheme::FortniteGg
                                    } else {
                                        locker_image::LockerTheme::Ak47
                                    };
                                    let sort = match opt_str(&options, "sort") {
                                        Some("price") => locker_image::LockerSort::Price,
                                        Some("season") => locker_image::LockerSort::Season,
                                        Some("alphabetical") => {
                                            locker_image::LockerSort::Alphabetical
                                        }
                                        _ => locker_image::LockerSort::Rarity,
                                    };
                                    let exclusives_only = options
                                        .iter()
                                        .find(|o| o["name"] == "exclusives_only")
                                        .and_then(|o| o["value"].as_bool())
                                        .unwrap_or(false);
                                    let category = options
                                        .iter()
                                        .find(|o| o["name"] == "category")
                                        .and_then(|o| o["value"].as_str())
                                        .unwrap_or("all");

                                    let loaded: Result<
                                        (String, u32, Vec<locker_image::LockerRenderEntry>),
                                        String,
                                    > = match source {
                                        "fortnite_gg" => locker_image::parse_fortnite_gg_locker(
                                            &rest_client,
                                            target,
                                            &index,
                                        )
                                        .await
                                        .map(|(n, e)| (n, 1, e)),
                                        "athena_json" | "athena" if !target.trim().is_empty() => {
                                            let trimmed = target.trim();
                                            if trimmed.starts_with('{') {
                                                locker_image::parse_athena_profile_json(
                                                    trimmed, &index,
                                                )
                                            } else {
                                                std::fs::read_to_string(trimmed)
                                                    .map_err(|e| {
                                                        format!("Could not read {trimmed}: {e}")
                                                    })
                                                    .and_then(|txt| {
                                                        locker_image::parse_athena_profile_json(
                                                            &txt, &index,
                                                        )
                                                    })
                                            }
                                        }
                                        "athena_json" | "athena" => {
                                            let default_athena = "ProjectR_Data/athena.json";
                                            if let Ok(txt) = std::fs::read_to_string(default_athena)
                                            {
                                                locker_image::parse_athena_profile_json(
                                                    &txt, &index,
                                                )
                                            } else {
                                                let v = load_or_init_portal_vault(&cfg_clone);
                                                let is_unlock_all = v["progressionMode"].as_str()
                                                    == Some("unlock_all");
                                                let mut items = Vec::new();
                                                if is_unlock_all && !index.is_empty() {
                                                    for meta in index.values() {
                                                        items.push(
                                                            locker_image::LockerRenderEntry {
                                                                unlocked_styles: meta.style_count,
                                                                meta: meta.clone(),
                                                            },
                                                        );
                                                    }
                                                } else if let Some(arr) =
                                                    v["grantedItems"].as_array()
                                                {
                                                    for it in arr {
                                                        if let Some(tid) = it["templateId"].as_str()
                                                        {
                                                            let raw_id = tid
                                                                .split(':')
                                                                .nth(1)
                                                                .unwrap_or(tid);
                                                            if let Some(meta) =
                                                                index.get(&raw_id.to_lowercase())
                                                            {
                                                                items.push(locker_image::LockerRenderEntry {
                                                                        unlocked_styles: meta.style_count,
                                                                        meta: meta.clone(),
                                                                    });
                                                            }
                                                        }
                                                    }
                                                }
                                                Ok((
                                                    v["displayName"]
                                                        .as_str()
                                                        .unwrap_or("ProjectRPlayer")
                                                        .to_string(),
                                                    if is_unlock_all {
                                                        v["battlePassLevel"]
                                                            .as_u64()
                                                            .unwrap_or(1000)
                                                            .max(1000)
                                                            as u32
                                                    } else {
                                                        v["battlePassLevel"].as_u64().unwrap_or(1)
                                                            as u32
                                                    },
                                                    items,
                                                ))
                                            }
                                        }
                                        _ => {
                                            let v = load_or_init_portal_vault(&cfg_clone);
                                            let is_unlock_all =
                                                v["progressionMode"].as_str() == Some("unlock_all");
                                            let mut items = Vec::new();
                                            if is_unlock_all && !index.is_empty() {
                                                for meta in index.values() {
                                                    items.push(locker_image::LockerRenderEntry {
                                                        unlocked_styles: meta.style_count,
                                                        meta: meta.clone(),
                                                    });
                                                }
                                            } else if let Some(arr) = v["grantedItems"].as_array() {
                                                for it in arr {
                                                    if let Some(tid) = it["templateId"].as_str() {
                                                        let raw_id =
                                                            tid.split(':').nth(1).unwrap_or(tid);
                                                        if let Some(meta) =
                                                            index.get(&raw_id.to_lowercase())
                                                        {
                                                            items.push(
                                                                locker_image::LockerRenderEntry {
                                                                    unlocked_styles: meta
                                                                        .style_count,
                                                                    meta: meta.clone(),
                                                                },
                                                            );
                                                        }
                                                    }
                                                }
                                            }
                                            Ok((
                                                v["displayName"]
                                                    .as_str()
                                                    .unwrap_or("ProjectRPlayer")
                                                    .to_string(),
                                                if is_unlock_all {
                                                    v["battlePassLevel"]
                                                        .as_u64()
                                                        .unwrap_or(1000)
                                                        .max(1000)
                                                        as u32
                                                } else {
                                                    v["battlePassLevel"].as_u64().unwrap_or(1)
                                                        as u32
                                                },
                                                items,
                                            ))
                                        }
                                    };

                                    let patch_url = format!(
                                        "{DISCORD_API_BASE}/webhooks/{app_id}/{token_str}/messages/@original"
                                    );
                                    match loaded {
                                        Ok((dname, lvl, mut entries)) => {
                                            if exclusives_only {
                                                entries.retain(|e| e.meta.exclusive);
                                            } else {
                                                match category {
                                                    "outfits" => entries
                                                        .retain(|e| e.meta.category == "Outfits"),
                                                    "back_blings" => entries.retain(|e| {
                                                        e.meta.category == "Back Blings"
                                                    }),
                                                    "pickaxes" => entries
                                                        .retain(|e| e.meta.category == "Pickaxes"),
                                                    "gliders" => entries
                                                        .retain(|e| e.meta.category == "Gliders"),
                                                    "emotes" => entries
                                                        .retain(|e| e.meta.category == "Emotes"),
                                                    "wraps" => entries
                                                        .retain(|e| e.meta.category == "Wraps"),
                                                    "kicks" => entries
                                                        .retain(|e| e.meta.category == "Kicks"),
                                                    "vehicles" => entries
                                                        .retain(|e| e.meta.category == "Vehicles"),
                                                    "jam_tracks" => entries.retain(|e| {
                                                        e.meta.category == "Jam Tracks"
                                                    }),
                                                    "extras" => entries
                                                        .retain(|e| e.meta.category == "Extras"),
                                                    "exclusives" => {
                                                        entries.retain(|e| e.meta.exclusive)
                                                    }
                                                    _ => {}
                                                }
                                            }
                                            match locker_image::render_ak47_collage(
                                                &rest_client,
                                                &dname,
                                                lvl,
                                                entries,
                                                theme,
                                                sort,
                                            )
                                            .await
                                            {
                                                Ok(out) => {
                                                    let payload = json!({
                                                        "embeds": [{
                                                            "title": format!("{} — Locker Check", out.display_name),
                                                            "description": format!(
                                                                "**Locker Value:** `{} V-Bucks` | **Items:** `{}` | **Exclusives:** `{}`",
                                                                out.total_value_vbucks, out.total_items, out.exclusives_count
                                                            ),
                                                            "color": 0xF5C542,
                                                            "image": { "url": format!("attachment://{}", out.filename) },
                                                            "footer": { "text": "Generated by Project R • AK47 × Fortnite.gg" }
                                                        }],
                                                        "attachments": [{ "id": 0, "filename": out.filename }],
                                                        "components": portal_components()
                                                    });
                                                    let part =
                                                        reqwest::multipart::Part::bytes(out.bytes)
                                                            .file_name(out.filename.clone());
                                                    let form = reqwest::multipart::Form::new()
                                                        .text("payload_json", payload.to_string())
                                                        .part("files[0]", part);
                                                    let _ = rest_client
                                                        .patch(&patch_url)
                                                        .multipart(form)
                                                        .send()
                                                        .await;
                                                }
                                                Err(e) => {
                                                    let _ = rest_client
                                                        .patch(&patch_url)
                                                        .json(&json!({ "embeds": [{ "title": "Locker Render Error", "description": e, "color": COLOR_RED }] }))
                                                        .send()
                                                        .await;
                                                }
                                            }
                                        }
                                        Err(e) => {
                                            let _ = rest_client
                                                .patch(&patch_url)
                                                .json(&json!({ "embeds": [{ "title": "Locker Import Error", "description": e, "color": COLOR_RED }] }))
                                                .send()
                                                .await;
                                        }
                                    }
                                    return;
                                }

                                let (title, desc, color) = execute_slash_command(
                                    &rest_client,
                                    &cfg_clone,
                                    cmd_name,
                                    &options,
                                    invoker,
                                    invoker_id,
                                )
                                .await;

                                // The deferred callback already set flags=64 (ephemeral),
                                // so the follow-up edit is private to the invoker.
                                let data = json!({
                                    "embeds": [build_embed(title, desc, color)],
                                    "components": portal_components()
                                });
                                let _ = rest_client.patch(&patch_url).json(&data).send().await;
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
        let token_env = if token_env.is_empty() {
            "DISCORD_BOT_TOKEN"
        } else {
            token_env
        };
        match std::env::var(token_env) {
            Ok(bot_token) if !bot_token.trim().is_empty() => {
                let gw_cfg = cfg.clone();
                let gw_shared = shared.clone();
                tokio::spawn(async move {
                    run_discord_gateway_loop(bot_token.trim().to_string(), gw_cfg, gw_shared).await;
                });
            }
            _ => {
                println!(
                    "[ProjectR-Bot] {token_env} is not set. The slash-command gateway stays offline; Rich Presence and the status server still run."
                );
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

        #[allow(unused_mut)]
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
                if health.is_some() {
                    "online"
                } else {
                    "offline"
                },
                if discord_ipc_ok {
                    "connected"
                } else {
                    "not_running"
                }
            );
            return;
        }

        tokio::time::sleep(Duration::from_secs(cfg.discord.presence_update_secs.max(5))).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_command_name(name: &str) -> bool {
        !name.is_empty()
            && name.len() <= 32
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    }

    #[test]
    fn slash_command_definitions_match_discord_limits() {
        let cmds = slash_command_definitions();
        let arr = cmds.as_array().expect("command array");
        assert_eq!(arr.len(), 28, "expected 28 slash commands");
        let mut names = std::collections::HashSet::new();
        for c in arr {
            let name = c["name"].as_str().expect("command name");
            assert!(valid_command_name(name), "bad command name: {name}");
            assert!(names.insert(name.to_string()), "duplicate command: {name}");
            let desc = c["description"].as_str().expect("description");
            assert!(
                !desc.is_empty() && desc.chars().count() <= 100,
                "description too long for /{name}: {} chars",
                desc.chars().count()
            );
            let opts = c["options"].as_array().cloned().unwrap_or_default();
            assert!(opts.len() <= 25, "too many options on /{name}");
            let mut saw_optional = false;
            let mut opt_names = std::collections::HashSet::new();
            for o in &opts {
                let oname = o["name"].as_str().expect("option name");
                assert!(
                    valid_command_name(oname),
                    "bad option name on /{name}: {oname}"
                );
                assert!(
                    opt_names.insert(oname.to_string()),
                    "duplicate option on /{name}: {oname}"
                );
                let odesc = o["description"].as_str().expect("option description");
                assert!(
                    !odesc.is_empty() && odesc.chars().count() <= 100,
                    "option description too long on /{name} {oname}: {} chars",
                    odesc.chars().count()
                );
                let required = o["required"].as_bool().unwrap_or(false);
                if !required {
                    saw_optional = true;
                } else {
                    assert!(
                        !saw_optional,
                        "required option after optional on /{name}: {oname}"
                    );
                }
                if let Some(choices) = o["choices"].as_array() {
                    assert!(choices.len() <= 25, "too many choices on /{name} {oname}");
                    for ch in choices {
                        let cname = ch["name"].as_str().expect("choice name");
                        assert!(
                            cname.chars().count() <= 100,
                            "choice name too long on /{name} {oname}: {cname}"
                        );
                        let cval = ch["value"].as_str().unwrap_or_default();
                        assert!(
                            cval.chars().count() <= 100,
                            "choice value too long on /{name} {oname}"
                        );
                    }
                }
                if o["type"].as_i64() == Some(4) {
                    if let (Some(min), Some(max)) =
                        (o["min_value"].as_f64(), o["max_value"].as_f64())
                    {
                        assert!(min <= max, "min_value > max_value on /{name} {oname}");
                    }
                }
            }
        }
    }
}
