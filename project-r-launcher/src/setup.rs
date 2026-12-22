use project_r_shared::{
    detect_ue_generation, is_supported_build_version, saved_dir_suffix_for_version,
    supported_season_presets, ProjectRConfig, UeGeneration,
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
    if !is_supported_build_version(build_version) {
        return Err(format!(
            "Unsupported build version '{build_version}': Project R supports seasons <= 31.40."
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
    } else {
        return Err(format!(
            "Could not find {}",
            shipping_src.display()
        ));
    }

    let cfg_dir = saved_projectr_dir(build_version)
        .join("Config")
        .join("WindowsClient");
    fs::create_dir_all(&cfg_dir)
        .map_err(|e| format!("Failed creating {}: {e}", cfg_dir.display()))?;

    let ue_gen = detect_ue_generation(build_version);
    let game_user_settings = cfg_dir.join("GameUserSettings.ini");
    let ini_content = match ue_gen {
        UeGeneration::Ue5Early | UeGeneration::Ue5Four => "\
[/Script/FortniteGame.FortGameUserSettings]
PreferredRHI=DX12
bUseNanite=True
DynamicGlobalIlluminationMethod=1
ReflectionMethod=1
bUseDynamicResolution=False
FrameRateLimit=144.000000

[D3DRHIPreference]
bPreferD3D12InGame=True
",
        UeGeneration::Ue4Late => "\
[/Script/FortniteGame.FortGameUserSettings]
bPreferD3D12InGame=True
bUseDynamicResolution=False
FrameRateLimit=144.000000
",
        UeGeneration::Ue4Legacy => "\
[/Script/FortniteGame.FortGameUserSettings]
bUseDynamicResolution=False
FrameRateLimit=144.000000
",
    };

    fs::write(&game_user_settings, ini_content)
        .map_err(|e| format!("Failed writing {}: {e}", game_user_settings.display()))?;
    report.push(format!(
        "Wrote {} settings for v{} to {}",
        match ue_gen {
            UeGeneration::Ue4Legacy | UeGeneration::Ue4Late => "UE4",
            UeGeneration::Ue5Early | UeGeneration::Ue5Four => "UE5 DX12+Nanite+Lumen",
        },
        build_version,
        game_user_settings.display()
    ));

    Ok(report.join("\n"))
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
            "Build version '{build_version}' is above maximum supported 31.40."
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
                "Backend (127.0.0.1:3551) & Discord Bot active. Prepare build folder first to launch {}.",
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
    hook_dll: &Path,
    gs_dll: Option<&Path>,
    build_version: &str,
    saved_suffix: &str,
) -> Result<Child, String> {
    let mut cmd = Command::new(client_exe);
    cmd.args(args);
    cmd.env("PROJECTR_BUILD_VERSION", build_version);
    cmd.env("PROJECTR_SAVED_DIR", saved_suffix);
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
    _hook_dll: &Path,
    _gs_dll: Option<&Path>,
    build_version: &str,
    saved_suffix: &str,
) -> Result<Child, String> {
    Command::new(client_exe)
        .args(args)
        .env("PROJECTR_BUILD_VERSION", build_version)
        .env("PROJECTR_SAVED_DIR", saved_suffix)
        .spawn()
        .map_err(|e| format!("Failed spawning client: {e}"))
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
