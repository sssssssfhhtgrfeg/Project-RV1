use project_r_shared::ProjectRConfig;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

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

pub fn saved_projectr_v31_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("FortniteGame").join("Saved_ProjectR_v31")
}

pub fn prepare_v31_build_folder(build_folder: &Path) -> Result<String, String> {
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

    let cfg_dir = saved_projectr_v31_dir()
        .join("Config")
        .join("WindowsClient");
    fs::create_dir_all(&cfg_dir)
        .map_err(|e| format!("Failed creating {}: {e}", cfg_dir.display()))?;

    let game_user_settings = cfg_dir.join("GameUserSettings.ini");
    let ini_content = "\
[/Script/FortniteGame.FortGameUserSettings]
PreferredRHI=DX12
bUseNanite=True
DynamicGlobalIlluminationMethod=1
ReflectionMethod=1
bUseDynamicResolution=False
FrameRateLimit=144.000000

[D3DRHIPreference]
bPreferD3D12InGame=True
";
    fs::write(&game_user_settings, ini_content)
        .map_err(|e| format!("Failed writing {}: {e}", game_user_settings.display()))?;
    report.push(format!(
        "Wrote DX12 + Nanite + Lumen settings to {}",
        game_user_settings.display()
    ));

    Ok(report.join("\n"))
}

pub fn launch_offline_session(
    build_folder: &Path,
    playlist: PlaylistOption,
    bot_count: u32,
    cfg: &ProjectRConfig,
) -> Result<(Option<Child>, String), String> {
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

    let client_exe = build_folder
        .join("FortniteGame")
        .join("Binaries")
        .join("Win64")
        .join("ProjectRClient-Win64-Shipping.exe");

    if !client_exe.exists() {
        return Ok((
            backend_child,
            format!(
                "Backend active at http://{}. Setup build folder first to launch {}.",
                cfg.http_addr(),
                client_exe.display()
            ),
        ));
    }

    let launch_args = [
        format!("-AUTH_LOGIN=ProjectRUser@projectr.local"),
        format!("-AUTH_PASSWORD=projectr_offline"),
        format!("-AUTH_TYPE=epic"),
        format!("-epicapp=Fortnite"),
        format!("-epicenv=Prod"),
        format!("-epicportal"),
        format!("-skippatchcheck"),
        format!("-nossl"),
        format!("-projectr-playlist={}", playlist.playlist_id()),
        format!("-projectr-bots={bot_count}"),
        format!("-projectr-tickrate={}", cfg.network.net_tick_rate),
    ];

    let hook_dll = exe_dir.join(&cfg.launcher.hook_dll);
    let _child = spawn_client_with_hook(&client_exe, &launch_args, &hook_dll)?;

    Ok((
        backend_child,
        format!(
            "Launched ProjectRClient-Win64-Shipping.exe ({}, bots={}, tick={})",
            playlist.playlist_id(),
            bot_count,
            cfg.network.net_tick_rate
        ),
    ))
}

#[cfg(windows)]
fn spawn_client_with_hook(
    client_exe: &Path,
    args: &[String],
    hook_dll: &Path,
) -> Result<Child, String> {
    let mut cmd = Command::new(client_exe);
    cmd.args(args);
    if hook_dll.exists() {
        cmd.env("PROJECTR_HOOK_DLL", hook_dll);
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed spawning client {}: {e}", client_exe.display()))?;

    if hook_dll.exists() {
        let _ = inject_dll_into_pid(child.id(), hook_dll);
    }
    Ok(child)
}

#[cfg(not(windows))]
fn spawn_client_with_hook(
    client_exe: &Path,
    args: &[String],
    _hook_dll: &Path,
) -> Result<Child, String> {
    Command::new(client_exe)
        .args(args)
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
