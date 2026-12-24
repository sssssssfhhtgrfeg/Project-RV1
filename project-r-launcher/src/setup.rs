use project_r_shared::{
    detect_ue_generation, generate_device_engine_ini, generate_device_game_user_settings_ini,
    generate_ps5_itemzflow_param_json, is_private_lan_ipv4, is_supported_build_version,
    saved_dir_suffix_for_version, supported_season_presets, ProjectRConfig, TargetDevicePlatform,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

pub fn detect_version_from_folder(build_folder: &Path) -> Option<String> {
    let text = build_folder.to_string_lossy();
    for preset in supported_season_presets() {
        if text.contains(&preset.version) {
            return Some(preset.version);
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaylistOption {
    BattleRoyale,
    ZeroBuild,
    ReloadSolo,
    ReloadSquads,
    PartyRoyale,
    Creative,
    SaveTheWorld,
}

impl PlaylistOption {
    pub fn all() -> &'static [Self] {
        &[
            Self::BattleRoyale,
            Self::ZeroBuild,
            Self::ReloadSolo,
            Self::ReloadSquads,
            Self::PartyRoyale,
            Self::Creative,
            Self::SaveTheWorld,
        ]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BattleRoyale => "Battle Royale (Solo)",
            Self::ZeroBuild => "Zero Build",
            Self::ReloadSolo => "Reload Solo (Playlist_BlastBerry_Solo)",
            Self::ReloadSquads => "Reload Squads (Playlist_BlastBerry_Squads)",
            Self::PartyRoyale => "Party Royale (Playlist_Papaya)",
            Self::Creative => "Creative (Playlist_PlaygroundV2)",
            Self::SaveTheWorld => "Save the World (Twine Peaks PL 145)",
        }
    }

    pub fn playlist_id(self) -> &'static str {
        match self {
            Self::BattleRoyale => "Playlist_DefaultSolo",
            Self::ZeroBuild => "Playlist_NoBuildBR_Solo",
            Self::ReloadSolo => "Playlist_BlastBerry_Solo",
            Self::ReloadSquads => "Playlist_BlastBerry_Squads",
            Self::PartyRoyale => "Playlist_Papaya",
            Self::Creative => "Playlist_PlaygroundV2",
            Self::SaveTheWorld => "Playlist_Campaign_TwinePeaks",
        }
    }
}

pub fn saved_projectr_dir(build_version: &str) -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("FortniteGame")
        .join(saved_dir_suffix_for_version(build_version))
}

pub fn prepare_v31_build_folder(build_folder: &Path, build_version: &str) -> Result<String, String> {
    prepare_build_folder_for_device(
        build_folder,
        build_version,
        TargetDevicePlatform::WindowsDesktop,
    )
}

pub fn prepare_build_folder_for_device(
    build_folder: &Path,
    build_version: &str,
    device: TargetDevicePlatform,
) -> Result<String, String> {
    if !is_supported_build_version(build_version) {
        return Err(format!(
            "Unsupported build version '{build_version}': Project R supports OT1 (Alpha) through v44.10 (Current Season)."
        ));
    }

    if device.requires_lan_bridge() {
        return Err(format!(
            "{} runs in Host LAN Bridge mode — use 'Export Device Config' instead of cloning a local Win64 exe.",
            device.label()
        ));
    }

    let shipping_src = build_folder
        .join("FortniteGame")
        .join("Binaries")
        .join("Win64")
        .join("FortniteClient-Win64-Shipping.exe");
    let cloned_dst = build_folder
        .join("FortniteGame")
        .join("Binaries")
        .join("Win64")
        .join("ProjectRClient-Win64-Shipping.exe");

    let mut report = Vec::new();
    if shipping_src.exists() {
        if !cloned_dst.exists() {
            fs::copy(&shipping_src, &cloned_dst)
                .map_err(|e| format!("Failed cloning executable: {e}"))?;
            report.push(format!(
                "Cloned FortniteClient-Win64-Shipping.exe -> {}",
                cloned_dst.display()
            ));
        } else {
            report.push(format!("Existing clone ready: {}", cloned_dst.display()));
        }
    } else if matches!(
        device,
        TargetDevicePlatform::MacAppleSilicon
            | TargetDevicePlatform::LinuxDesktop
            | TargetDevicePlatform::HandheldLinux
            | TargetDevicePlatform::Chromebook
    ) {
        report.push(format!(
            "No local Win64 Shipping exe at {} (ok if launching via Apple M1–M6+ Metal/CrossOver/Whisky, Linux Proton/Wine, or Chromebook Crostini/Android).",
            shipping_src.display()
        ));
    } else {
        return Err(format!("Could not find {}", shipping_src.display()));
    }

    let cfg_dir = saved_projectr_dir(build_version)
        .join("Config")
        .join("WindowsClient");
    fs::create_dir_all(&cfg_dir)
        .map_err(|e| format!("Failed creating {}: {e}", cfg_dir.display()))?;

    let ue_gen = detect_ue_generation(build_version);
    let game_user_settings = cfg_dir.join("GameUserSettings.ini");
    let ini_content = generate_device_game_user_settings_ini(device, ue_gen);

    fs::write(&game_user_settings, ini_content)
        .map_err(|e| format!("Failed writing {}: {e}", game_user_settings.display()))?;
    report.push(format!(
        "Wrote {} optimized profile for v{} to {}",
        device.label(),
        build_version,
        game_user_settings.display()
    ));

    Ok(report.join("\n"))
}

pub fn export_device_bridge_bundle(
    device: TargetDevicePlatform,
    lan_host_ip: &str,
    build_version: &str,
    cfg: &ProjectRConfig,
) -> Result<String, String> {
    let host_ip = if device.requires_lan_bridge() && is_private_lan_ipv4(lan_host_ip) {
        lan_host_ip.trim()
    } else {
        "127.0.0.1"
    };
    let out_dir = PathBuf::from(&cfg.storage.database_dir)
        .join("Devices")
        .join(device.id());
    fs::create_dir_all(&out_dir)
        .map_err(|e| format!("Failed creating {}: {e}", out_dir.display()))?;

    let engine_ini = generate_device_engine_ini(
        host_ip,
        cfg.network.http_eos_port,
        cfg.network.xmpp_ws_port,
    );
    let ue_gen = detect_ue_generation(build_version);
    let gus_ini = generate_device_game_user_settings_ini(device, ue_gen);

    fs::write(out_dir.join("DefaultEngine.ini"), &engine_ini)
        .map_err(|e| format!("Failed writing DefaultEngine.ini: {e}"))?;
    fs::write(out_dir.join("GameUserSettings.ini"), gus_ini)
        .map_err(|e| format!("Failed writing GameUserSettings.ini: {e}"))?;

    if device == TargetDevicePlatform::Ps5Jailbroken {
        let param_json = generate_ps5_itemzflow_param_json(build_version);
        fs::write(out_dir.join("sce_sys_param_example.json"), &param_json)
            .map_err(|e| format!("Failed writing sce_sys_param_example.json: {e}"))?;
        let pkg_guide = format!(
            "PS5 .pkg Error Bypass (Itemzflow + etaHEN / kstuff Loose Folder Guide)\n\
             ===================================================================\n\
             WHY .pkg FAILS ON PS5:\n\
             Native PS5 dumps cannot be packed/installed as working retail .pkg files on PS5 jailbreaks.\n\
             Installing a repacked PS5 .pkg causes CE-100028-1, keystone, or license errors.\n\n\
             WORKING METHOD (NO .pkg NEEDED):\n\
             1. Enable etaHEN + kstuff on your PS5 (in etaHEN Toolbox) so decrypted eboot.bin runs cleanly.\n\
             2. Copy the UNPACKED build folder (eboot.bin, sce_sys/, sce_module/, FortniteGame/, Engine/)\n\
                via FTP (port 1337 or 2121) to: /data/games/ProjectR/\n\
                OR via exFAT USB SSD to: /mnt/usb0/ProjectR/\n\
             3. Copy DefaultEngine.ini into FortniteGame/Saved/Config/PS5/DefaultEngine.ini\n\
                and FortniteGame/Config/DefaultEngine.ini.\n\
             4. If sce_sys/param.json is missing, rename sce_sys_param_example.json -> sce_sys/param.json.\n\
             5. Open Itemzflow -> Scan / Add Game Path -> /data/games/ProjectR -> Change App Type (PS5 App) -> Launch!\n\
             6. Start Play Offline Session on your host PC/Mac ({host_ip}:{} / :{}).\n\n\
             PS4-ERA BACKWARDS-COMPAT BUILDS ONLY:\n\
             If using a PS4 build on PS5, build a PS4 Fake PKG (fPKG) via orbis-pub-gen after placing\n\
             DefaultEngine.ini inside Image0/FortniteGame/Config/.\n",
            cfg.network.http_eos_port, cfg.network.xmpp_ws_port
        );
        fs::write(out_dir.join("PS5_PKG_BYPASS_GUIDE.txt"), &pkg_guide)
            .map_err(|e| format!("Failed writing PS5_PKG_BYPASS_GUIDE.txt: {e}"))?;
    }

    let guide = match device {
        TargetDevicePlatform::XboxDevMode => format!(
            "Xbox Dev Mode Setup (Series X|S / One)\n\
             1. Set [platform] lan_bridge_enabled = true and lan_host_ip = \"{host_ip}\" in ProjectR.toml.\n\
             2. Start ProjectR-Backend + ProjectR-Bot on your PC/Mac host.\n\
             3. Open Xbox Device Portal at https://<XBOX_IP>:11443 and upload your UWP/GDK Fortnite build + DefaultEngine.ini.\n\
             4. Endpoint: http://{host_ip}:{} | XMPP: ws://{host_ip}:{} | GS UDP: {host_ip}:{}",
            cfg.network.http_eos_port, cfg.network.xmpp_ws_port, cfg.network.gameserver_udp_port
        ),
        TargetDevicePlatform::Ps5Jailbroken => format!(
            "Jailbroken PS5 Setup (etaHEN / kstuff + Itemzflow — No .pkg Required)\n\
             1. Set [platform] lan_bridge_enabled = true and lan_host_ip = \"{host_ip}\" in ProjectR.toml.\n\
             2. Start ProjectR-Backend + ProjectR-Bot on your PC/Mac host.\n\
             3. Copy your unpacked build + DefaultEngine.ini to /data/games/ProjectR/ (FTP) or /mnt/usb0/ProjectR/ (exFAT USB) and launch via Itemzflow (see PS5_PKG_BYPASS_GUIDE.txt).\n\
             4. Endpoint: http://{host_ip}:{} | XMPP: ws://{host_ip}:{} | GS UDP: {host_ip}:{}",
            cfg.network.http_eos_port, cfg.network.xmpp_ws_port, cfg.network.gameserver_udp_port
        ),
        TargetDevicePlatform::MacAppleSilicon => format!(
            "Mac (Apple M1–M6+ Silicon & Intel macOS) Setup\n\
             1. Use the macOS Universal binaries (ProjectR-Launcher, ProjectR-Backend, ProjectR-Bot).\n\
             2. Launch Fortnite macOS builds natively or Win64 builds via Metal / CrossOver / Whisky / Game Porting Toolkit pointing to http://127.0.0.1:{}.",
            cfg.network.http_eos_port
        ),
        TargetDevicePlatform::LinuxDesktop => format!(
            "Linux Desktop (Ubuntu / Fedora / Arch / Mint / Bazzite) Setup\n\
             1. Run ./ProjectR-Backend and ./ProjectR-Launcher natively on Linux (127.0.0.1:{}).\n\
             2. Add FortniteClient-Win64-Shipping.exe as a Non-Steam Game (or in Lutris/Heroic) with Proton Experimental / GE-Proton and WINEDLLOVERRIDES=\"winhttp=n,b\" + DefaultEngine.ini pointing to http://127.0.0.1:{}.",
            cfg.network.http_eos_port, cfg.network.http_eos_port
        ),
        TargetDevicePlatform::HandheldWindows | TargetDevicePlatform::HandheldLinux => format!(
            "Handheld (ROG Ally / Legion Go / Steam Deck) Setup\n\
             1. Pre-tuned GameUserSettings.ini uses 720p/DX11 Performance mode + VRR uncapped sync for smooth battery frame pacing.\n\
             2. SteamOS/Linux users: run native Linux ProjectR-Backend + ProjectR-Bot alongside Fortnite under Proton."
        ),
        TargetDevicePlatform::Chromebook => format!(
            "Chromebook (ChromeOS Linux / Crostini / Android) Setup\n\
             1. Enable Linux development environment (Crostini) in ChromeOS Settings and run ./install-projectr.sh.\n\
             2. Run ./ProjectR-Backend and ./ProjectR-Launcher natively inside Crostini Linux (127.0.0.1:{}).\n\
             3. For Android/ARM Chromebooks, use the Android build or connect over LAN bridge to a host PC/Mac ({host_ip}:{}).\n\
             4. For x86_64 Chromebooks with a Win64 build, install Wine or Proton and launch with WINEDLLOVERRIDES=\"winhttp=n,b\" + DefaultEngine.ini pointing to http://{host_ip}:{}.",
            cfg.network.http_eos_port, cfg.network.http_eos_port, cfg.network.http_eos_port
        ),
        TargetDevicePlatform::GamingLaptop | TargetDevicePlatform::WindowsDesktop => format!(
            "Windows Desktop / Gaming Laptop Setup\n\
             1. High-refresh DX12 profile exported to {}.\n\
             2. Launch directly via ProjectR-Launcher.exe.",
            out_dir.display()
        ),
    };

    fs::write(out_dir.join("README_SETUP.txt"), &guide)
        .map_err(|e| format!("Failed writing README_SETUP.txt: {e}"))?;

    Ok(format!(
        "Exported {} bridge files to {}",
        device.label(),
        out_dir.display()
    ))
}

pub struct SessionChildren {
    pub backend: Option<Child>,
    pub bot: Option<Child>,
    pub client: Option<Child>,
}

pub fn launch_offline_session(
    build_folder: &Path,
    build_version: &str,
    playlist: PlaylistOption,
    bot_count: u32,
    inject_gameserver: bool,
    cfg: &ProjectRConfig,
) -> Result<(SessionChildren, String), String> {
    if !is_supported_build_version(build_version) {
        return Err(format!(
            "Build version '{build_version}' is outside supported range (OT1 - v44.10)."
        ));
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));

    let backend_exe = exe_dir.join(if cfg!(windows) {
        "ProjectR-Backend.exe"
    } else {
        "ProjectR-Backend"
    });
    let backend_child = if backend_exe.exists() {
        Some(
            Command::new(&backend_exe)
                .spawn()
                .map_err(|e| format!("Failed starting backend: {e}"))?,
        )
    } else {
        None
    };

    let bot_exe = exe_dir.join(if cfg!(windows) {
        "ProjectR-Bot.exe"
    } else {
        "ProjectR-Bot"
    });
    let bot_child = if cfg.discord.enabled && bot_exe.exists() {
        Command::new(&bot_exe).spawn().ok()
    } else {
        None
    };

    let target_device = cfg.platform.target_device;
    if target_device.requires_lan_bridge() {
        return Ok((
            SessionChildren {
                backend: backend_child,
                bot: bot_child,
                client: None,
            },
            format!(
                "Host LAN Bridge active for {} at {}:{} (XMPP :{}, GS UDP :{}). Launch your console client now.",
                target_device.label(),
                cfg.advertised_host(),
                cfg.network.http_eos_port,
                cfg.network.xmpp_ws_port,
                cfg.network.gameserver_udp_port
            ),
        ));
    }

    let client_exe = build_folder
        .join("FortniteGame")
        .join("Binaries")
        .join("Win64")
        .join("ProjectRClient-Win64-Shipping.exe");

    if !client_exe.exists() {
        return Ok((
            SessionChildren {
                backend: backend_child,
                bot: bot_child,
                client: None,
            },
            format!(
                "Backend ({}) & Discord Bot active. Prepare build folder first to launch {}.",
                cfg.http_bind_addr(),
                client_exe.display()
            ),
        ));
    }

    let launch_args = [
        "-AUTH_LOGIN=ProjectRUser@projectr.local".to_string(),
        "-AUTH_PASSWORD=projectr_offline".to_string(),
        "-AUTH_TYPE=epic".to_string(),
        "-epicapp=Fortnite".to_string(),
        "-epicenv=Prod".to_string(),
        "-epicportal".to_string(),
        "-skippatchcheck".to_string(),
        "-nossl".to_string(),
        "-NOSSLPINNING".to_string(),
        format!("-projectr-playlist={}", playlist.playlist_id()),
        format!("-projectr-bots={bot_count}"),
        format!("-projectr-tickrate={}", cfg.network.net_tick_rate),
        format!("-projectr-version={build_version}"),
    ];

    let hook_dll = exe_dir.join(&cfg.launcher.hook_dll);
    let gs_dll = exe_dir.join(&cfg.launcher.gameserver_dll);
    let saved_suffix = saved_dir_suffix_for_version(build_version);
    let client_child = spawn_client_with_hook(
        &client_exe,
        &launch_args,
        playlist.playlist_id(),
        &hook_dll,
        if inject_gameserver { Some(&gs_dll) } else { None },
        build_version,
        &saved_suffix,
    )?;

    Ok((
        SessionChildren {
            backend: backend_child,
            bot: bot_child,
            client: Some(client_child),
        },
        format!(
            "Launched ProjectRClient (v{}, {}, bots={}, tick={}, DiscordBot={})",
            build_version,
            playlist.playlist_id(),
            bot_count,
            cfg.network.net_tick_rate,
            if bot_exe.exists() { "on" } else { "missing" }
        ),
    ))
}

#[cfg(windows)]
fn spawn_client_with_hook(
    client_exe: &Path,
    args: &[String],
    playlist_id: &str,
    hook_dll: &Path,
    gs_dll: Option<&Path>,
    build_version: &str,
    saved_suffix: &str,
) -> Result<Child, String> {
    let mut cmd = Command::new(client_exe);
    cmd.args(args);
    cmd.env("PROJECTR_BUILD_VERSION", build_version);
    cmd.env("PROJECTR_SAVED_DIR", saved_suffix);
    cmd.env("PROJECTR_PLAYLIST", playlist_id);
    if hook_dll.exists() {
        cmd.env("PROJECTR_HOOK_DLL", hook_dll);
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed spawning client {}: {e}", client_exe.display()))?;

    if hook_dll.exists() {
        let _ = inject_dll_into_pid(child.id(), hook_dll);
    }
    if let Some(gs) = gs_dll {
        if gs.exists() {
            let _ = inject_dll_into_pid(child.id(), gs);
        }
    }
    Ok(child)
}

#[cfg(not(windows))]
fn spawn_client_with_hook(
    client_exe: &Path,
    args: &[String],
    playlist_id: &str,
    _hook_dll: &Path,
    _gs_dll: Option<&Path>,
    build_version: &str,
    saved_suffix: &str,
) -> Result<Child, String> {
    let is_windows_exe = client_exe
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false);

    if is_windows_exe {
        let runner = ["proton", "wine", "wine64"]
            .iter()
            .copied()
            .find(|bin| command_exists(bin));

        let Some(wrapper) = runner else {
            return Err(format!(
                "Cannot run Windows executable {} natively on this OS. Install Wine or Proton (for Linux/Chromebook Crostini) or CrossOver/Whisky (for macOS), or use a LAN bridge.",
                client_exe.display()
            ));
        };

        let mut cmd = Command::new(wrapper);
        if wrapper == "proton" {
            cmd.arg("run");
        }
        cmd.arg(client_exe)
            .args(args)
            .env("WINEDLLOVERRIDES", "winhttp=n,b")
            .env("PROJECTR_BUILD_VERSION", build_version)
            .env("PROJECTR_SAVED_DIR", saved_suffix)
            .env("PROJECTR_PLAYLIST", playlist_id);
        return cmd
            .spawn()
            .map_err(|e| format!("Failed spawning client via {wrapper}: {e}"));
    }

    Command::new(client_exe)
        .args(args)
        .env("PROJECTR_BUILD_VERSION", build_version)
        .env("PROJECTR_SAVED_DIR", saved_suffix)
        .env("PROJECTR_PLAYLIST", playlist_id)
        .spawn()
        .map_err(|e| format!("Failed spawning client: {e}"))
}

#[cfg(not(windows))]
fn command_exists(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(bin).is_file()))
        .unwrap_or(false)
}

#[cfg(windows)]
fn inject_dll_into_pid(pid: u32, dll_path: &Path) -> Result<(), String> {
    use std::ffi::c_void;
    use windows::core::PCSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::Debug::WriteProcessMemory;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows::Win32::System::Memory::{
        VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
    };
    use windows::Win32::System::Threading::{
        CreateRemoteThread, OpenProcess, WaitForSingleObject, INFINITE, PROCESS_ALL_ACCESS,
    };

    let dll_str = dll_path.to_string_lossy();
    let mut wide: Vec<u16> = dll_str.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * 2;

    unsafe {
        let process = OpenProcess(PROCESS_ALL_ACCESS, false, pid)
            .map_err(|e| format!("OpenProcess failed: {e}"))?;
        let remote_mem = VirtualAllocEx(
            process,
            None,
            byte_len,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        );
        if remote_mem.is_null() {
            let _ = CloseHandle(process);
            return Err("VirtualAllocEx failed".to_string());
        }

        let mut written = 0usize;
        if WriteProcessMemory(
            process,
            remote_mem,
            wide.as_mut_ptr() as *const c_void,
            byte_len,
            Some(&mut written),
        )
        .is_err()
        {
            let _ = VirtualFreeEx(process, remote_mem, 0, MEM_RELEASE);
            let _ = CloseHandle(process);
            return Err("WriteProcessMemory failed".to_string());
        }

        let kernel32 = GetModuleHandleA(PCSTR(b"kernel32.dll\0".as_ptr()))
            .map_err(|e| format!("GetModuleHandleA failed: {e}"))?;
        let load_lib_w = GetProcAddress(kernel32, PCSTR(b"LoadLibraryW\0".as_ptr()))
            .ok_or_else(|| "LoadLibraryW not found".to_string())?;
        let start_routine: unsafe extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(load_lib_w);

        let thread = CreateRemoteThread(
            process,
            None,
            0,
            Some(start_routine),
            Some(remote_mem),
            0,
            None,
        )
        .map_err(|e| format!("CreateRemoteThread failed: {e}"))?;

        let _ = WaitForSingleObject(thread, INFINITE);
        let _ = CloseHandle(thread);
        let _ = VirtualFreeEx(process, remote_mem, 0, MEM_RELEASE);
        let _ = CloseHandle(process);
    }

    Ok(())
}
