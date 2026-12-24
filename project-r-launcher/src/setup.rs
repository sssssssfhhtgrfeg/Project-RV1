use project_r_shared::{
    detect_ue_generation, generate_android_ue4commandline, generate_device_engine_ini,
    generate_device_game_user_settings_ini, generate_ios_ota_manifest_plist,
    generate_ios_ue4commandline, generate_ps5_itemzflow_param_json, is_private_lan_ipv4,
    is_supported_build_version, saved_dir_suffix_for_version, supported_season_presets,
    ProjectRConfig, TargetDevicePlatform, IOS_IPA_FILE_NAME, IOS_ROOT_CA_FILE_NAME,
};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, SystemTime};

/// Exact message shown when a staged DLL disappears before injection.
pub const DLL_MISSING_BEFORE_INJECT: &str = "DLL missing right before injection (likely quarantined by Windows Defender). Add your Project-RV1 folder to Windows Security exclusions and rebuild/re-extract.";

/// A DLL fingerprint recorded during launcher pre-flight staging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedDll {
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
    pub bytes: u64,
}

pub fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let mut file =
        fs::File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Record SHA-256 hashes and expected paths of the DLLs before launch.
/// Missing files are recorded with an empty hash so the pre-injection check
/// reports a quarantine/missing-DLL diagnostic instead of skipping them.
pub fn record_staged_dlls(hook_dll: &Path, gs_dll: Option<&Path>) -> Vec<StagedDll> {
    let mut out = Vec::new();
    for (name, path) in [
        ("ProjectR_Hook.dll", Some(hook_dll)),
        ("ProjectR_GS.dll", gs_dll),
    ] {
        let Some(path) = path else { continue };
        let (sha256, bytes) = match fs::metadata(path) {
            Ok(meta) if meta.is_file() && meta.len() > 0 => {
                (sha256_file_hex(path).unwrap_or_default(), meta.len())
            }
            Ok(meta) => (String::new(), meta.len()),
            Err(_) => (String::new(), 0),
        };
        out.push(StagedDll {
            name: name.to_string(),
            path: path.to_path_buf(),
            sha256,
            bytes,
        });
    }
    out
}

/// Non-blocking hint: true when Windows Defender has recent ProtectionHistory
/// files. This never blocks a launch and never changes security settings.
pub fn recent_defender_protection_history() -> bool {
    let base = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .map(|p| p.join("Microsoft/Windows Defender/ProtectionHistory"));
    let Some(dir) = base else { return false };
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(30 * 60))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    entries.flatten().any(|entry| {
        entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .map(|modified| modified >= cutoff)
            .unwrap_or(false)
    })
}

/// Re-verify existence, non-zero size and SHA-256 right before injection.
pub fn verify_staged_dlls(dlls: &[StagedDll]) -> Result<(), String> {
    for dll in dlls {
        let meta = match fs::metadata(&dll.path) {
            Ok(meta) if meta.is_file() && meta.len() > 0 => meta,
            _ => {
                return Err(format!(
                    "{} is missing or empty ({}). {}",
                    dll.name,
                    dll.path.display(),
                    DLL_MISSING_BEFORE_INJECT
                ))
            }
        };
        if dll.sha256.is_empty() || meta.len() != dll.bytes {
            return Err(format!(
                "{} changed after staging ({}). {}",
                dll.name,
                dll.path.display(),
                DLL_MISSING_BEFORE_INJECT
            ));
        }
        let actual = sha256_file_hex(&dll.path)?;
        if actual != dll.sha256 {
            return Err(format!(
                "{} hash mismatch right before injection ({}: expected {}, got {}). {}",
                dll.name,
                dll.path.display(),
                dll.sha256,
                actual,
                DLL_MISSING_BEFORE_INJECT
            ));
        }
    }
    Ok(())
}

fn defender_note_for_missing_dll() -> String {
    if recent_defender_protection_history() {
        " Windows Defender ProtectionHistory has recent entries; check Windows Security > Virus & threat protection > Protection history.".to_string()
    } else {
        String::new()
    }
}

/// Native macOS Fortnite client binary, relative to a Mac build folder.
pub const MACOS_GAME_BINARY: &str =
    "FortniteGame/Binaries/Mac/FortniteClient-Mac-Shipping.app/Contents/MacOS/FortniteClient-Mac-Shipping";

/// Returns the native macOS Fortnite executable if the build folder contains one.
pub fn native_macos_binary(build_folder: &Path) -> Option<PathBuf> {
    let candidate = build_folder.join(MACOS_GAME_BINARY);
    candidate.is_file().then_some(candidate)
}

pub fn detect_version_from_folder(build_folder: &Path) -> Option<String> {
    let text = build_folder.to_string_lossy();
    let bytes = text.as_bytes();
    let mut best: Option<(usize, String)> = None;
    for preset in supported_season_presets() {
        let needle = preset.version.as_bytes();
        if needle.is_empty() || needle.len() > bytes.len() {
            continue;
        }
        let mut matched = false;
        for start in 0..=bytes.len() - needle.len() {
            if &bytes[start..start + needle.len()] != needle {
                continue;
            }
            let before_ok = start == 0
                || (!bytes[start - 1].is_ascii_alphanumeric() && bytes[start - 1] != b'.');
            let end = start + needle.len();
            let after_ok =
                end == bytes.len() || (!bytes[end].is_ascii_alphanumeric() && bytes[end] != b'.');
            if before_ok && after_ok {
                matched = true;
                break;
            }
        }
        if matched
            && best
                .as_ref()
                .map(|(len, _)| needle.len() > *len)
                .unwrap_or(true)
        {
            best = Some((needle.len(), preset.version));
        }
    }
    best.map(|(_, version)| version)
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

#[allow(dead_code)] // Reserved helper kept for old v3.1 install layouts.
pub fn prepare_v31_build_folder(
    build_folder: &Path,
    build_version: &str,
) -> Result<String, String> {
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
    } else if let Some(native_mac) = native_macos_binary(build_folder)
        .filter(|_| device == TargetDevicePlatform::MacAppleSilicon)
    {
        report.push(format!(
            "Detected native macOS build: {} (Play Offline Session launches it directly).",
            native_mac.display()
        ));
    } else if matches!(
        device,
        TargetDevicePlatform::MacAppleSilicon
            | TargetDevicePlatform::LinuxDesktop
            | TargetDevicePlatform::HandheldLinux
    ) {
        report.push(format!(
            "No local Win64 Shipping exe at {} (ok if launching via Apple M1–M6+ Metal/CrossOver/Whisky or Linux Proton/Wine).",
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

    let engine_ini =
        generate_device_engine_ini(host_ip, cfg.network.http_eos_port, cfg.network.xmpp_ws_port);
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

    if device == TargetDevicePlatform::IosChapter1S3 {
        let out_dir = PathBuf::from(&cfg.storage.database_dir)
            .join("Devices")
            .join(device.id());
        let ipa_url = format!("https://YOUR-DOMAIN/ios/{IOS_IPA_FILE_NAME}");
        let cmdline = generate_ios_ue4commandline(build_version);
        fs::write(out_dir.join("ue4commandline.txt"), &cmdline)
            .map_err(|e| format!("Failed writing ue4commandline.txt: {e}"))?;
        let plist = generate_ios_ota_manifest_plist(&ipa_url, build_version);
        fs::write(out_dir.join("manifest.plist"), &plist)
            .map_err(|e| format!("Failed writing manifest.plist: {e}"))?;
        let patch_script = Path::new("installers").join("patch_ios_ipa.py");
        if patch_script.exists() {
            fs::copy(&patch_script, out_dir.join("patch_ios_ipa.py"))
                .map_err(|e| format!("Failed copying patch_ios_ipa.py: {e}"))?;
        }
    }

    if device == TargetDevicePlatform::Android {
        let out_dir = PathBuf::from(&cfg.storage.database_dir)
            .join("Devices")
            .join(device.id());
        let cmdline = generate_android_ue4commandline(build_version);
        fs::write(out_dir.join("UE4CommandLine.txt"), &cmdline)
            .map_err(|e| format!("Failed writing UE4CommandLine.txt: {e}"))?;
        let patch_script = Path::new("installers").join("patch_android_apk.py");
        if patch_script.exists() {
            fs::copy(&patch_script, out_dir.join("patch_android_apk.py"))
                .map_err(|e| format!("Failed copying patch_android_apk.py: {e}"))?;
        }
    }

    let http_public = format!("http://{host_ip}:{}", cfg.network.http_eos_port);
    let guide = match device {
        TargetDevicePlatform::XboxDevMode => format!(
            "Xbox Dev Mode Setup (Xbox Series X|S, Xbox One X|S, Xbox One)\n\
             1. Activate Developer Mode with the Xbox Dev Mode Activation app. All Xbox One and Xbox Series models support it. Note the Remote Access URL (https://<XBOX_IP>:11443).\n\
             2. Set [platform] lan_bridge_enabled = true and lan_host_ip = \"{host_ip}\" in ProjectR.toml, then start ProjectR-Backend + ProjectR-Bot on your PC/Mac host.\n\
             3. Open Xbox Device Portal at https://<XBOX_IP>:11443 and upload your UWP/GDK Fortnite build + DefaultEngine.ini.\n\
             4. Endpoint: http://{host_ip}:{} | XMPP: ws://{host_ip}:{} | GS UDP: {host_ip}:{}",
            cfg.network.http_eos_port, cfg.network.xmpp_ws_port, cfg.network.gameserver_udp_port
        ),
        TargetDevicePlatform::Ps4Jailbroken => format!(
            "Jailbroken PS4 Setup (PS4 / PS4 Slim / PS4 Pro — GoldHEN)\n\
             1. Jailbreak your PS4 with GoldHEN and enable the FTP server (or use a USB drive).\n\
             2. Set [platform] lan_bridge_enabled = true and lan_host_ip = \"{host_ip}\" in ProjectR.toml, then start ProjectR-Backend + ProjectR-Bot on your PC/Mac host.\n\
             3. Build a PS4 Fake PKG (fPKG) with orbis-pub-gen: place DefaultEngine.ini inside Image0/FortniteGame/Config/ before packaging. Install the fPKG with GoldHEN, or use an unpacked build.\n\
             4. Endpoint: http://{host_ip}:{} | XMPP: ws://{host_ip}:{} | GS UDP: {host_ip}:{}",
            cfg.network.http_eos_port, cfg.network.xmpp_ws_port, cfg.network.gameserver_udp_port
        ),
        TargetDevicePlatform::Ps5Jailbroken => format!(
            "Jailbroken PS5 Setup (PS5 / PS5 Slim / PS5 Pro — etaHEN / kstuff + Itemzflow, no .pkg required)\n\
             1. Set [platform] lan_bridge_enabled = true and lan_host_ip = \"{host_ip}\" in ProjectR.toml.\n\
             2. Start ProjectR-Backend + ProjectR-Bot on your PC/Mac host.\n\
             3. Copy your unpacked build + DefaultEngine.ini to /data/games/ProjectR/ (FTP) or /mnt/usb0/ProjectR/ (exFAT USB) and launch via Itemzflow (see PS5_PKG_BYPASS_GUIDE.txt).\n\
             4. Endpoint: http://{host_ip}:{} | XMPP: ws://{host_ip}:{} | GS UDP: {host_ip}:{}",
            cfg.network.http_eos_port, cfg.network.xmpp_ws_port, cfg.network.gameserver_udp_port
        ),
        TargetDevicePlatform::SwitchJailbroken => format!(
            "Nintendo Switch Homebrew Setup (Switch 1 / Switch Lite / Switch OLED / Switch 2)\n\
             1. Switch 1 (unpatched console, or a modchipped Lite/OLED) running Atmosphere homebrew: copy your Switch Fortnite build to the SD card (for example /switch/ProjectR/). Switch 2 has no public homebrew yet; this target is ready for when one exists.\n\
             2. Set [platform] lan_bridge_enabled = true and lan_host_ip = \"{host_ip}\" in ProjectR.toml, then start ProjectR-Backend + ProjectR-Bot on your PC/Mac host.\n\
             3. Put DefaultEngine.ini in your build's FortniteGame/Config/ and open the game over the LAN Bridge. Endpoint: http://{host_ip}:{} | XMPP: ws://{host_ip}:{} | GS UDP: {host_ip}:{}",
            cfg.network.http_eos_port, cfg.network.xmpp_ws_port, cfg.network.gameserver_udp_port
        ),
        TargetDevicePlatform::MacAppleSilicon => format!(
            "Mac (Apple M1–M6+ Silicon & Intel macOS) Setup\n\
             1. Use the macOS Universal binaries (ProjectR-Launcher, ProjectR-Backend, ProjectR-Bot).\n\
             2. Native Mac builds (up to v13.40): keep FortniteGame/Binaries/Mac/FortniteClient-Mac-Shipping.app in the build folder and click Play Offline Session. Copy DefaultEngine.ini and GameUserSettings.ini into FortniteGame/Saved/Config/MacClient/.\n\
             3. Win64 builds: open FortniteClient-Win64-Shipping.exe via CrossOver / Whisky / Game Porting Toolkit (D3DMetal + MSync) with DefaultEngine.ini pointing to http://127.0.0.1:{}.",
            cfg.network.http_eos_port
        ),
        TargetDevicePlatform::IosChapter1S3 => format!(
            "iOS (iPhone / iPad — all supported builds OT1-44.10) Setup\n\
             1. Use a DECRYPTED .ipa for your build version (OT1 through v44.10; v3.5 is the common example). Encrypted App Store .ipa files crash at launch.\n\
             2. Patch the .ipa before signing: append the flags in ue4commandline.txt to Payload/FortniteClient.app/ue4commandline.txt inside the archive (or run: python3 patch_ios_ipa.py Fortnite-{build_version}-decrypted.ipa ProjectR-iOS-{build_version}.ipa {build_version}).\n\
             3. Redirect traffic: set the iPhone Wi-Fi HTTP Proxy to your host ({host_ip}) with a proxy that maps Epic domains to http://{host_ip}:{} and ws://{host_ip}:{}. Install and trust {IOS_ROOT_CA_FILE_NAME} (Settings > General > VPN & Device Management, then Settings > General > About > Certificate Trust Settings).\n\
             4. Host your patched ProjectR-iOS-{build_version}.ipa and {IOS_ROOT_CA_FILE_NAME} in the web portal ios-dist/ folder ({http_public}/ios/). The portal serves /api/ios/manifest.plist for OTA installs (itms-services://?action=download-manifest&url=...).\n\
             5. No-certificate devices: sideload with Sideloadly, AltStore, SideStore, or: ideviceinstaller -i ProjectR-iOS-{build_version}.ipa\n\
             6. Start Play Offline Session on this host. Endpoint: http://{host_ip}:{} | XMPP: ws://{host_ip}:{} | GS UDP: {host_ip}:{}",
            cfg.network.http_eos_port,
            cfg.network.xmpp_ws_port,
            cfg.network.http_eos_port,
            cfg.network.xmpp_ws_port,
            cfg.network.gameserver_udp_port,
            host_ip = host_ip
        ),
        TargetDevicePlatform::Android => format!(
            "Android (APK — LAN Bridge) Setup\n\
             1. Use a Fortnite Android APK for any supported build (OT1 through v44.10; v5.41, v7.40, v8.51, v10.40, v12.61, v14.60, and v17.50 are common examples).\n\
             2. Patch the APK: python3 patch_android_apk.py Fortnite-android.apk ProjectR-Fortnite.apk {build_version}. The script writes assets/UE4CommandLine.txt with the Project R offline flags.\n\
             3. Re-sign the patched APK with your own key (zipalign + apksigner), uninstall any old Fortnite app, then install it on the device.\n\
             4. Start Play Offline Session on this host. Endpoint: http://{host_ip}:{} | XMPP: ws://{host_ip}:{} | GS UDP: {host_ip}:{}\n\
             5. Keep the phone on the same Wi-Fi as this host, or put both on a private Tailscale network.",
            cfg.network.http_eos_port, cfg.network.xmpp_ws_port, cfg.network.gameserver_udp_port
        ),
        TargetDevicePlatform::LinuxDesktop => format!(
            "Linux Desktop (Ubuntu / Fedora / Arch / Mint / Bazzite) Setup\n\
             1. Run ./ProjectR-Backend and ./ProjectR-Launcher natively on Linux (127.0.0.1:{}).\n\
             2. Add FortniteClient-Win64-Shipping.exe as a Non-Steam Game (or in Lutris/Heroic) with Proton Experimental / GE-Proton and WINEDLLOVERRIDES=\"winhttp=n,b\" + DefaultEngine.ini pointing to http://127.0.0.1:{}.",
            cfg.network.http_eos_port, cfg.network.http_eos_port
        ),
        TargetDevicePlatform::Chromebook => format!(
            "Chromebook (ChromeOS Linux / Crostini / Android) Setup\n\
             1. Start ProjectR-Backend natively inside ChromeOS Linux (Crostini) on 127.0.0.1:{}.\n\
             2. Launch your local Fortnite build through Wine/Proton/Box64, or start a side-by-side Android build that points to 127.0.0.1:{} via local loopback redirection.\n\
             3. Copy DefaultEngine.ini into FortniteGame/Config/DefaultEngine.ini before launching.",
            cfg.network.http_eos_port, cfg.network.http_eos_port
        ),
        TargetDevicePlatform::HandheldWindows | TargetDevicePlatform::HandheldLinux => "Handheld (ROG Ally / Legion Go / Steam Deck) Setup\n\
             1. Pre-tuned GameUserSettings.ini uses 720p/DX11 Performance mode + VRR uncapped sync for smooth battery frame pacing.\n\
             2. SteamOS/Linux users: run native Linux ProjectR-Backend + ProjectR-Bot alongside Fortnite under Proton."
            .to_string(),
        TargetDevicePlatform::WorkstationDesktop | TargetDevicePlatform::WorkstationLaptop => {
            format!(
                "Workstation (Desktop / Laptop) Setup\n\
                 1. Use the native Windows x64 or Linux x64 Project R binaries (ProjectR-Launcher, ProjectR-Backend, ProjectR-Bot).\n\
                 2. Browse to your Fortnite build folder, click Prepare & Clone Client to apply the high-end DX12 workstation profile, then click Play Offline Session on 127.0.0.1:{}.\n\
                 3. On Linux/Proton copy DefaultEngine.ini and GameUserSettings.ini into FortniteGame/Config/ before launching.",
                cfg.network.http_eos_port
            )
        }
        TargetDevicePlatform::VirtualMachine => format!(
            "Virtual Machine (VMware / VirtualBox / Hyper-V / KVM / QEMU / Proxmox / Parallels) Setup\n\
             1. Give the VM 3D acceleration and at least 4 GB RAM. Keep DX11, 720p, dynamic resolution and the VM performance profile.\n\
             2. Browse to your Fortnite build folder, click Prepare & Clone Client to apply the VM-safe profile, then click Play Offline Session on 127.0.0.1:{}. The launcher sets PROJECTR_PLATFORM=virtual_machine and PROJECTR_PERF_PROFILE=vm.\n\
             3. Anti-cheat never blocks virtual machines or hardware. It only flags cheat signals. For host-to-VM play, use a bridged or host-only network adapter.\n\
             4. Optional: run ProjectR-Backend and the client inside the VM, or run the backend on the host and point the VM client to it on a private LAN IP.",
            cfg.network.http_eos_port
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

/// Install a patched `.ipa` onto a USB-connected iPhone/iPad with `ideviceinstaller`.
pub fn sideload_ios_ipa(ipa_path: &Path) -> Result<String, String> {
    if !ipa_path.exists() {
        return Err(format!("iOS .ipa not found: {}", ipa_path.display()));
    }
    let tool = if cfg!(windows) {
        "ideviceinstaller.exe"
    } else {
        "ideviceinstaller"
    };
    let output = Command::new(tool)
        .arg("-i")
        .arg(ipa_path)
        .output()
        .map_err(|e| {
            format!(
                "Could not run {tool} ({e}). Install libimobiledevice + ideviceinstaller, or use Sideloadly / AltStore / SideStore."
            )
        })?;
    if output.status.success() {
        Ok(format!(
            "Sideloaded {} over USB with {tool}. Launch Project R on the device.",
            ipa_path.display()
        ))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Err(format!(
            "{tool} failed ({}): {}{}",
            output.status,
            stdout,
            if stderr.is_empty() {
                String::new()
            } else {
                format!(" / {stderr}")
            }
        ))
    }
}

pub struct SessionChildren {
    pub backend: Option<Child>,
    pub bot: Option<Child>,
    pub client: Option<Child>,
}

/// Build the client command line for an offline session. The required Epic
/// offline flags are kept in one place so every launch path uses the same set.
pub fn build_launch_args(
    build_version: &str,
    playlist: PlaylistOption,
    bot_count: u32,
    tick_rate: u32,
) -> Vec<String> {
    vec![
        "-AUTH_LOGIN=ProjectRUser@projectr.local".to_string(),
        "-AUTH_PASSWORD=projectr_offline".to_string(),
        "-AUTH_TYPE=epic".to_string(),
        "-epicapp=Fortnite".to_string(),
        "-epicenv=Prod".to_string(),
        "-epiclocale=en-us".to_string(),
        "-epicportal".to_string(),
        "-noeac".to_string(),
        "-nobe".to_string(),
        "-fltoken=none".to_string(),
        "-skippatchcheck".to_string(),
        "-nosplash".to_string(),
        // Isolated save profile shared across Project R sessions.
        "-saveddirsuffix=ProjectR".to_string(),
        format!("-projectr-playlist={}", playlist.playlist_id()),
        format!("-projectr-bots={bot_count}"),
        format!("-projectr-tickrate={tick_rate}"),
        format!("-projectr-version={build_version}"),
    ]
}

/// Use the logged-in launcher account for the client's OAuth login. The
/// account ID is safe when it passes the same 3-48 character rule as the
/// backend; missing or invalid values keep the default offline login.
pub fn apply_logged_in_account(args: &mut [String], account_id: Option<&str>) {
    let Some(account) = account_id.map(str::trim).filter(|value| {
        (3..=48).contains(&value.len())
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    }) else {
        return;
    };
    if let Some(login) = args.iter_mut().find(|arg| arg.starts_with("-AUTH_LOGIN=")) {
        *login = format!("-AUTH_LOGIN={account}");
    }
}

/// Active chapter finale DLL filename for a client build (for example
/// `10.40` -> `ProjectR_GS_v10_40.dll`, `44.10` -> `ProjectR_GS_v43_11.dll`).
pub fn gameserver_dll_name_for_build(build_version: &str) -> Option<String> {
    project_r_shared::season_timeline::dll_name_for_build(build_version)
}

fn active_gameserver_dll_path(
    exe_dir: &Path,
    build_folder: &Path,
    build_version: &str,
    cfg: &ProjectRConfig,
) -> PathBuf {
    if let Some(name) = gameserver_dll_name_for_build(build_version) {
        let exe_candidate = exe_dir.join(&name);
        if exe_candidate.exists() {
            return exe_candidate;
        }
        let bin_candidate = build_folder
            .join("FortniteGame")
            .join("Binaries")
            .join("Win64")
            .join(&name);
        if bin_candidate.exists() {
            return bin_candidate;
        }
        return exe_dir.join(name);
    }
    exe_dir.join(&cfg.launcher.gameserver_dll)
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

    let target_device = cfg.platform.target_device;
    if target_device == TargetDevicePlatform::VirtualMachine {
        // VM is a deliberate device choice: override inherited auto values.
        std::env::set_var("PROJECTR_PERF_PROFILE", "vm");
        std::env::set_var("PROJECTR_PLATFORM", "virtual_machine");
    }

    let backend_exe = exe_dir.join(if cfg!(windows) {
        "ProjectR-Backend.exe"
    } else {
        "ProjectR-Backend"
    });
    // Reuse a backend that is already healthy instead of spawning a second one
    // that fails to bind and leaves the launcher tracking a dead process.
    let backend_already_running = cfg
        .admin_addr()
        .parse()
        .ok()
        .map(|addr| {
            std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(250))
                .is_ok()
        })
        .unwrap_or(false);
    let backend_child = if backend_exe.exists() && !backend_already_running {
        Some(
            Command::new(&backend_exe)
                .spawn()
                .map_err(|e| format!("Failed starting backend: {e}"))?,
        )
    } else {
        None
    };

    // Index new build files and AES keys before any client starts so the
    // backend and game server immediately serve the newest seasonal assets.
    let sync_report =
        crate::auto_sync::prelaunch_sync(Some(build_folder), build_version, cfg, &exe_dir);
    let sync_summary = sync_report.summary();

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

    if target_device.requires_lan_bridge() {
        return Ok((
            SessionChildren {
                backend: backend_child,
                bot: bot_child,
                client: None,
            },
            format!(
                "Host LAN Bridge active for {} at {}:{} (XMPP :{}, GS UDP :{}). Launch your device client now. {}",
                target_device.label(),
                cfg.advertised_host(),
                cfg.network.http_eos_port,
                cfg.network.xmpp_ws_port,
                cfg.network.gameserver_udp_port,
                sync_summary
            ),
        ));
    }

    let cloned_win64 = build_folder
        .join("FortniteGame")
        .join("Binaries")
        .join("Win64")
        .join("ProjectRClient-Win64-Shipping.exe");
    let native_mac = if target_device == TargetDevicePlatform::MacAppleSilicon {
        native_macos_binary(build_folder)
    } else {
        None
    };
    let client_exe = if cloned_win64.exists() {
        Some(cloned_win64.clone())
    } else {
        native_mac
    };
    let Some(client_exe) = client_exe else {
        return Ok((
            SessionChildren {
                backend: backend_child,
                bot: bot_child,
                client: None,
            },
            format!(
                "Backend ({}) & Discord Bot active. Prepare build folder first to launch {}. {}",
                cfg.http_bind_addr(),
                cloned_win64.display(),
                sync_summary
            ),
        ));
    };

    let mut launch_args = build_launch_args(
        build_version,
        playlist,
        bot_count,
        cfg.network.net_tick_rate,
    );
    let logged_in = std::env::var("PROJECTR_ACCOUNT_ID").ok();
    apply_logged_in_account(&mut launch_args, logged_in.as_deref());

    let hook_dll = exe_dir.join(&cfg.launcher.hook_dll);
    // Prefer the active chapter finale DLL (ProjectR_GS_v10_40.dll,
    // ProjectR_GS_v18_40.dll, ...). Fall back to the configured generic name.
    let gs_dll = active_gameserver_dll_path(&exe_dir, build_folder, build_version, cfg);
    let gs_opt = if inject_gameserver {
        Some(gs_dll.as_path())
    } else {
        None
    };
    // Pre-flight staging: fingerprint every DLL before the client starts.
    let staged_dlls = record_staged_dlls(&hook_dll, gs_opt);
    let saved_suffix = saved_dir_suffix_for_version(build_version);
    let (client_child, inject_report) = spawn_client_with_hook(
        &client_exe,
        &launch_args,
        playlist.playlist_id(),
        &hook_dll,
        gs_opt,
        &staged_dlls,
        build_version,
        &saved_suffix,
        cfg.network.http_eos_port,
        cfg.network.xmpp_ws_port,
    )?;

    Ok((
        SessionChildren {
            backend: backend_child,
            bot: bot_child,
            client: Some(client_child),
        },
        format!(
            "Launched ProjectRClient (v{}, {}, bots={}, tick={}, DiscordBot={}, saveddirsuffix=ProjectR). {} {}",
            build_version,
            playlist.playlist_id(),
            bot_count,
            cfg.network.net_tick_rate,
            if bot_exe.exists() { "on" } else { "missing" },
            inject_report,
            sync_summary
        ),
    ))
}

/// Inject the hook / game-server DLLs into the spawned client process and
/// return a short report: "ProjectR_Hook.dll: injected" etc.
#[cfg(windows)]
#[allow(clippy::too_many_arguments)] // Mirrors launcher session inputs; splitting would churn callers.
fn spawn_client_with_hook(
    client_exe: &Path,
    args: &[String],
    playlist_id: &str,
    hook_dll: &Path,
    gs_dll: Option<&Path>,
    staged_dlls: &[StagedDll],
    build_version: &str,
    saved_suffix: &str,
    backend_http_port: u16,
    backend_xmpp_port: u16,
) -> Result<(Child, String), String> {
    verify_staged_dlls(staged_dlls)
        .map_err(|err| format!("{err}{}", defender_note_for_missing_dll()))?;
    let mut cmd = Command::new(client_exe);
    cmd.args(args);
    cmd.env("PROJECTR_BUILD_VERSION", build_version);
    cmd.env("PROJECTR_SAVED_DIR", saved_suffix);
    cmd.env("PROJECTR_PLAYLIST", playlist_id);
    cmd.env("PROJECTR_BACKEND_HOST", "127.0.0.1");
    cmd.env("PROJECTR_BACKEND_HTTP_PORT", backend_http_port.to_string());
    cmd.env("PROJECTR_BACKEND_XMPP_PORT", backend_xmpp_port.to_string());
    if hook_dll.exists() {
        cmd.env("PROJECTR_HOOK_DLL", hook_dll);
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed spawning client {}: {e}", client_exe.display()))?;

    let mut report: Vec<String> = Vec::new();
    let hook_name = hook_dll
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "ProjectR_Hook.dll".to_string());
    // Re-check the staged fingerprint immediately before each injection.
    // A file removed by Windows Defender between staging and here is caught
    // with an actionable quarantine message instead of a generic inject error.
    if let Err(err) = verify_staged_dlls(staged_dlls) {
        return Ok((child, format!("{err}{}", defender_note_for_missing_dll())));
    }
    if hook_dll.exists() {
        match inject_dll_into_pid(child.id(), hook_dll) {
            Ok(()) => report.push(format!("{hook_name}: injected")),
            Err(err) => report.push(format!("{hook_name}: injection failed ({err})")),
        }
    } else {
        report.push(DLL_MISSING_BEFORE_INJECT.to_string());
    }
    match gs_dll {
        Some(gs) => {
            let gs_name = gs
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "ProjectR_GS.dll".to_string());
            if gs.exists() {
                match inject_dll_into_pid(child.id(), gs) {
                    Ok(()) => report.push(format!("{gs_name}: injected")),
                    Err(err) => report.push(format!("{gs_name}: injection failed ({err})")),
                }
            } else {
                report.push(format!("{gs_name}: {DLL_MISSING_BEFORE_INJECT}"));
            }
        }
        None => report.push("ProjectR_GS.dll: injection not requested".to_string()),
    }
    Ok((child, report.join("; ")))
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)] // Mirrors launcher session inputs; splitting would churn callers.
fn spawn_client_with_hook(
    client_exe: &Path,
    args: &[String],
    playlist_id: &str,
    _hook_dll: &Path,
    _gs_dll: Option<&Path>,
    staged_dlls: &[StagedDll],
    build_version: &str,
    saved_suffix: &str,
    backend_http_port: u16,
    backend_xmpp_port: u16,
) -> Result<(Child, String), String> {
    verify_staged_dlls(staged_dlls)
        .map_err(|err| format!("{err}{}", defender_note_for_missing_dll()))?;
    let child = Command::new(client_exe)
        .args(args)
        .env("PROJECTR_BUILD_VERSION", build_version)
        .env("PROJECTR_SAVED_DIR", saved_suffix)
        .env("PROJECTR_PLAYLIST", playlist_id)
        .env("PROJECTR_BACKEND_HOST", "127.0.0.1")
        .env("PROJECTR_BACKEND_HTTP_PORT", backend_http_port.to_string())
        .env("PROJECTR_BACKEND_XMPP_PORT", backend_xmpp_port.to_string())
        .spawn()
        .map_err(|e| format!("Failed spawning client: {e}"))?;
    Ok((
        child,
        "ProjectR_Hook.dll / ProjectR_GS.dll: injection is Windows-only (skipped on this host)"
            .to_string(),
    ))
}

#[cfg(test)]
mod launch_arg_tests {
    use super::*;

    #[test]
    fn launch_args_include_required_offline_flags_once() {
        let args = build_launch_args("44.10", PlaylistOption::BattleRoyale, 99, 60);
        for required in [
            "-epicapp=Fortnite",
            "-epicenv=Prod",
            "-epiclocale=en-us",
            "-epicportal",
            "-noeac",
            "-nobe",
            "-fltoken=none",
            "-skippatchcheck",
            "-nosplash",
            "-saveddirsuffix=ProjectR",
        ] {
            assert_eq!(
                args.iter().filter(|a| a.as_str() == required).count(),
                1,
                "missing or duplicate {required}"
            );
        }
        assert!(args.iter().any(|a| a == "-projectr-version=44.10"));
        assert!(args
            .iter()
            .any(|a| a == "-projectr-playlist=Playlist_DefaultSolo"));
        assert!(args.iter().any(|a| a == "-projectr-bots=99"));
        assert!(args.iter().any(|a| a == "-projectr-tickrate=60"));
        assert!(!args.iter().any(|a| a == "-nossl" || a == "-NOSSLPINNING"));
    }

    #[test]
    fn logged_in_account_overrides_the_default_login() {
        let mut args = build_launch_args("44.10", PlaylistOption::BattleRoyale, 99, 60);
        apply_logged_in_account(&mut args, Some("  Player_Two  "));
        assert!(args.iter().any(|a| a == "-AUTH_LOGIN=Player_Two"));
        assert_eq!(
            args.iter()
                .filter(|a| a.starts_with("-AUTH_LOGIN="))
                .count(),
            1
        );
    }

    #[test]
    fn invalid_logged_in_account_keeps_the_default_login() {
        for bad in [None, Some(""), Some("ab"), Some("bad id"), Some("a@b")] {
            let mut args = build_launch_args("44.10", PlaylistOption::BattleRoyale, 99, 60);
            apply_logged_in_account(&mut args, bad);
            assert!(args
                .iter()
                .any(|a| a == "-AUTH_LOGIN=ProjectRUser@projectr.local"));
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "projectr_dll_check_{}_{}_{}",
            name,
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn staged_dll_hashes_verify_and_detect_quarantine_removal() {
        let dir = temp_dir("missing");
        let hook = dir.join("ProjectR_Hook.dll");
        let gs = dir.join("ProjectR_GS.dll");
        fs::write(&hook, b"hook-bytes").expect("write hook");
        fs::write(&gs, b"gs-bytes").expect("write gs");
        let staged = record_staged_dlls(&hook, Some(&gs));
        assert_eq!(staged.len(), 2);
        assert_eq!(staged[0].sha256.len(), 64);
        verify_staged_dlls(&staged).expect("valid before injection");

        // Defender-style quarantine removes the DLL between staging and injection.
        fs::remove_file(&hook).expect("remove hook");
        let err = verify_staged_dlls(&staged).expect_err("missing DLL must fail");
        assert!(
            err.contains(DLL_MISSING_BEFORE_INJECT),
            "unexpected error: {err}"
        );
        assert!(err.contains("Windows Defender"), "actionable Defender text");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn staged_dll_hash_change_is_rejected() {
        let dir = temp_dir("changed");
        let hook = dir.join("ProjectR_Hook.dll");
        fs::write(&hook, b"hook-bytes-v1").expect("write hook");
        let staged = record_staged_dlls(&hook, None);
        fs::write(&hook, b"hook-bytes-v2").expect("overwrite hook");
        let err = verify_staged_dlls(&staged).expect_err("changed DLL must fail");
        assert!(err.contains("hash mismatch"), "unexpected error: {err}");
        let _ = fs::remove_dir_all(&dir);
    }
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
