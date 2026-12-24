mod auto_sync;
mod builds;
mod fortforge;
mod http_client;
mod setup;
mod updater;
mod verify;

use builds::{scan_build_folders, DetectedBuild};
use eframe::egui;
use http_client::{
    backend_addr_from_url, http_request, http_request_with_headers, http_request_with_timeout,
};
use project_r_shared::{
    is_supported_build_version, supported_season_presets, ProgressionMode, ProjectRConfig,
    TargetDevicePlatform,
};
use setup::{
    detect_version_from_folder, export_device_bridge_bundle, launch_offline_session,
    prepare_build_folder_for_device, sideload_ios_ipa, PlaylistOption,
};
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc;
use updater::UpdateInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LauncherTab {
    StartHere,
    PlaySetup,
    ConsoleBridge,
    AdminLocker,
    ShopAiStudio,
    BackportStudio,
    FortForge,
    SecurityShield,
    Account,
}

struct ProjectRLauncherApp {
    config: ProjectRConfig,
    active_tab: LauncherTab,
    build_folder: String,
    target_version: String,
    selected_playlist: PlaylistOption,
    bot_count: u32,
    progression_mode: ProgressionMode,
    peely_percent: u32,
    scratched_8ball_percent: u32,
    vbucks_input: String,
    grant_template_input: String,
    pak_source_input: String,
    admin_secret_input: String,
    inject_gameserver: bool,
    status_log: String,
    shop_catalog_preview: String,
    shield_status_preview: String,
    backend_child: Option<Child>,
    bot_child: Option<Child>,
    client_child: Option<Child>,
    remote_rx: mpsc::Receiver<serde_json::Value>,
    target_device: TargetDevicePlatform,
    lan_host_ip: String,
    ios_ipa_path: String,
    detected_builds: Vec<DetectedBuild>,
    selected_build: Option<usize>,
    account_backend_url: String,
    account_id_input: String,
    account_display_name_input: String,
    account_password_input: String,
    logged_in_account: Option<String>,
    logged_in_token: Option<String>,
    account_status: String,
    update_manifest_url: String,
    update_local_manifest_url: String,
    update_status: String,
    update_rx: mpsc::Receiver<Result<UpdateInfo, String>>,
    pending_update: Option<UpdateInfo>,
    staged_update: Option<PathBuf>,
    console_command_input: String,
    console_history_preview: String,
    console_last_result: String,
    console_history_loaded: bool,
    fortforge_search: String,
    fortforge_platform: String,
    fortforge_status: String,
    fortforge_builds: Vec<project_r_shared::fortforge::FortForgeBuild>,
    fortforge_selected: Option<usize>,
    fortforge_preview: String,
    server_status: Option<serde_json::Value>,
    server_status_rx: mpsc::Receiver<serde_json::Value>,
    follow_live_chapter: bool,
}

impl ProjectRLauncherApp {
    fn new(ctx: egui::Context) -> Self {
        let config = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
        let update_port = config.network.http_eos_port;
        let update_manifest_url = updater::manifest_url_for_port(update_port);
        let update_local_manifest_url = updater::local_manifest_url_for_port(update_port);
        let update_ctx = ctx.clone();
        let (update_tx, update_rx) = mpsc::channel();
        let update_sources =
            updater::manifest_sources(&update_manifest_url, &update_local_manifest_url);
        let disable_update_check = env::var("PROJECTR_DISABLE_UPDATE_CHECK")
            .ok()
            .map(|v| v.trim() == "1")
            .unwrap_or(false);
        if !disable_update_check {
            std::thread::spawn(move || {
                let result =
                    updater::check_for_update_sources(&update_sources, env!("CARGO_PKG_VERSION"));
                let _ = update_tx.send(result);
                update_ctx.request_repaint();
            });
        }
        // Poll the authoritative single-active-chapter status so the launcher
        // automatically selects the live chapter build and DLL.
        let (status_tx, server_status_rx) = mpsc::channel();
        let status_addr = config.admin_addr();
        let status_ctx = ctx.clone();
        std::thread::spawn(move || loop {
            if let Ok(reply) = http_request_with_timeout(
                &status_addr,
                "GET",
                "/api/projectr/status",
                None,
                std::time::Duration::from_millis(800),
            ) {
                if reply.status == 200 {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&reply.body) {
                        if status_tx.send(val).is_err() {
                            break;
                        }
                        status_ctx.request_repaint();
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(3));
        });
        let (remote_tx, remote_rx) = mpsc::channel();
        let poll_addr = config.admin_addr();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if let Ok(reply) = http_request_with_timeout(
                &poll_addr,
                "GET",
                "/api/projectr/launcher/remote",
                None,
                std::time::Duration::from_millis(150),
            ) {
                if reply.status == 200 {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&reply.body) {
                        if val["pending_action"].as_str().is_some() {
                            if remote_tx.send(val).is_err() {
                                break;
                            }
                            ctx.request_repaint();
                        }
                    }
                }
            }
        });
        Self {
            progression_mode: config.project.progression_mode,
            target_device: config.platform.target_device,
            lan_host_ip: config.platform.lan_host_ip.clone(),
            ios_ipa_path: "ProjectR-iOS.ipa".to_string(),
            detected_builds: Vec::new(),
            selected_build: None,
            account_backend_url: format!("http://{}", config.http_addr()),
            account_id_input: "ProjectRUser".to_string(),
            account_display_name_input: "ProjectRUser".to_string(),
            account_password_input: String::new(),
            logged_in_account: env::var("PROJECTR_ACCOUNT_ID").ok().filter(|s| !s.trim().is_empty()),
            logged_in_token: None,
            account_status: "Register with a custom display name or log in. Sessions launched after login inherit PROJECTR_ACCOUNT_ID.".to_string(),
            update_manifest_url,
            update_local_manifest_url,
            update_status: format!("Current launcher version: {}. Auto-update checks the published GitHub release first, then the local backend. Set PROJECTR_UPDATE_MANIFEST_URL to override the manifest URL.", env!("CARGO_PKG_VERSION")),
            update_rx,
            pending_update: None,
            staged_update: None,
            console_command_input: "listassets weapons".to_string(),
            console_history_preview: "Click 'Refresh History' to load the console bridge queue.".to_string(),
            console_last_result: "No command sent yet.".to_string(),
            console_history_loaded: false,
            fortforge_search: String::new(),
            fortforge_platform: "all".to_string(),
            fortforge_status: "Click 'Load builds' to read the public FortForge catalog. Set FORTFORGE_API_KEY for partner AES keys and rich builds.".to_string(),
            fortforge_builds: Vec::new(),
            fortforge_selected: None,
            fortforge_preview: String::new(),
            config,
            active_tab: LauncherTab::StartHere,
            build_folder: r"C:\Games\Fortnite_44.10".to_string(),
            target_version: "44.10".to_string(),
            selected_playlist: PlaylistOption::BattleRoyale,
            bot_count: 99,
            peely_percent: 100,
            scratched_8ball_percent: 100,
            vbucks_input: "13500".to_string(),
            grant_template_input: "AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider"
                .to_string(),
            pak_source_input: r"C:\Program Files\Epic Games\Fortnite\FortniteGame\Content\Paks"
                .to_string(),
            admin_secret_input: String::new(),
            inject_gameserver: true,
            status_log: "Ready. Select Desktop, Gaming Laptop, Virtual Machine, Handheld, Linux Desktop, Mac (M1–M6+), Xbox Dev Mode, PS5, or iOS."
                .to_string(),
            shop_catalog_preview: "Click 'Refresh ShopAI Rotation' to inspect today's shop catalog (changes daily at 8 PM)."
                .to_string(),
            shield_status_preview: "Click 'Query Shield Status' to inspect loopback isolation and local ports."
                .to_string(),
            backend_child: None,
            bot_child: None,
            client_child: None,
            remote_rx,
            server_status: None,
            server_status_rx,
            follow_live_chapter: true,
        }
    }

    fn fetch_server_status(&self) -> Option<serde_json::Value> {
        let addr = self.config.admin_addr();
        let reply = http_request_with_timeout(
            &addr,
            "GET",
            "/api/projectr/status",
            None,
            std::time::Duration::from_millis(900),
        )
        .ok()?;
        if reply.status != 200 {
            return None;
        }
        serde_json::from_str::<serde_json::Value>(&reply.body).ok()
    }

    fn apply_server_status(&mut self, val: &serde_json::Value) {
        if val["ok"].as_bool() != Some(true) {
            return;
        }
        if let Some(live) = val["liveBuildVersion"]
            .as_str()
            .or_else(|| val["activeBuildVersion"].as_str())
        {
            if self.follow_live_chapter && is_supported_build_version(live) {
                self.target_version = live.to_string();
            }
        }
        self.server_status = Some(val.clone());
    }

    /// Refresh `/api/projectr/status` before launch and return the authoritative
    /// live build version (none when the backend is offline/not reachable).
    fn refresh_live_server_build(&mut self) -> Option<String> {
        if let Some(val) = self.fetch_server_status() {
            self.apply_server_status(&val);
        }
        self.server_status.as_ref().and_then(|val| {
            val["liveBuildVersion"]
                .as_str()
                .or_else(|| val["activeBuildVersion"].as_str())
                .map(str::to_string)
        })
    }

    fn stop_session(&mut self) {
        for child_opt in [
            &mut self.client_child,
            &mut self.bot_child,
            &mut self.backend_child,
        ] {
            if let Some(ref mut child) = child_opt {
                let _ = child.kill();
                let _ = child.wait();
            }
            *child_opt = None;
        }
        let addr = self.config.admin_addr();
        let _ = http_request(
            &addr,
            "POST",
            "/api/projectr/launcher/remote",
            Some("{\"action\":\"clear\",\"session_active\":false}"),
        );
        self.status_log = "Stopped Backend, Discord Bot, and Client session.".to_string();
    }

    fn start_session_with_current(&mut self) {
        // Stop the previous session first so a second Play click cannot leak
        // processes or overwrite the handles needed to stop them later.
        if self.client_child.is_some() || self.bot_child.is_some() || self.backend_child.is_some() {
            self.stop_session();
        }
        if let Some(account) = &self.logged_in_account {
            env::set_var("PROJECTR_ACCOUNT_ID", account);
        }
        self.config.platform.target_device = self.target_device;
        self.config.platform.lan_host_ip = self.lan_host_ip.clone();
        self.config.platform.lan_bridge_enabled = self.target_device.requires_lan_bridge();
        // Single-active-chapter gate: follow the live build from
        // `/api/projectr/status`; never silently override the server chapter
        // with a stale launcher dropdown value.
        if let Some(live_build) = self.refresh_live_server_build() {
            let chapter_code = self
                .server_status
                .as_ref()
                .and_then(|v| v["activeChapterCode"].as_str())
                .unwrap_or("live chapter");
            let dll = self
                .server_status
                .as_ref()
                .and_then(|v| v["gameserverDll"].as_str())
                .unwrap_or("ProjectR_GS.dll");
            if !is_supported_build_version(&live_build) {
                self.status_log = format!(
                    "Live chapter {} requires build v{}, which is outside this launcher's supported range (OT1 - v44.10). Update the launcher.",
                    chapter_code, live_build
                );
                return;
            }
            if self.follow_live_chapter {
                self.target_version = live_build.clone();
            }
            if self.target_version != live_build {
                self.status_log = format!(
                    "Build mismatch blocked: {} is live on v{} with {}. Select v{} or enable 'Follow live chapter build' before launching.",
                    chapter_code, live_build, dll, live_build
                );
                return;
            }
            if let Some(folder_version) = detect_version_from_folder(Path::new(&self.build_folder))
            {
                if folder_version != live_build {
                    self.status_log = format!(
                        "Build mismatch blocked: {} is live on v{} ({}), but the selected build folder is v{}. Point Build Folder to a v{} build.",
                        chapter_code, live_build, dll, folder_version, live_build
                    );
                    return;
                }
            }
            self.status_log = format!(
                "Launching live chapter {} on v{} with {}",
                chapter_code, live_build, dll
            );
        } else {
            // Legacy/offline backend fallback: keep the previous dev behavior.
            let body = format!("{{\"build_version\":\"{}\"}}", self.target_version);
            self.post_admin("/api/projectr/admin/season", &body);
        }
        match launch_offline_session(
            Path::new(&self.build_folder),
            &self.target_version,
            self.selected_playlist,
            self.bot_count,
            self.inject_gameserver,
            &self.config,
        ) {
            Ok((children, msg)) => {
                if children.backend.is_some() {
                    self.backend_child = children.backend;
                }
                if children.bot.is_some() {
                    self.bot_child = children.bot;
                }
                if children.client.is_some() {
                    self.client_child = children.client;
                }
                let remote_sync = serde_json::json!({
                    "action": "clear",
                    "build_version": self.target_version,
                    "active_chapter_code": self.server_status.as_ref().and_then(|v| v["activeChapterCode"].as_str()),
                    "live_build_version": self.server_status.as_ref().and_then(|v| v["liveBuildVersion"].as_str()),
                    "playlist_id": self.selected_playlist.playlist_id(),
                    "bot_count": self.bot_count,
                    "inject_gameserver": self.inject_gameserver,
                    "target_device": self.target_device,
                    "lan_host_ip": self.lan_host_ip,
                    "session_active": true
                })
                .to_string();
                let addr = self.config.admin_addr();
                let _ = http_request(
                    &addr,
                    "POST",
                    "/api/projectr/launcher/remote",
                    Some(&remote_sync),
                );
                self.status_log = msg;
            }
            Err(err) => self.status_log = err,
        }
    }

    fn poll_remote_discord_command(&mut self) {
        let addr = self.config.admin_addr();
        while let Ok(val) = self.remote_rx.try_recv() {
            let Some(action) = val["pending_action"].as_str() else {
                continue;
            };
            if let Some(ver) = val["build_version"].as_str() {
                if is_supported_build_version(ver) {
                    self.target_version = ver.to_string();
                }
            }
            if let Some(bots) = val["bot_count"].as_u64() {
                self.bot_count = (bots as u32).min(99);
            }
            if let Some(pl) = val["playlist_id"].as_str() {
                if let Some(found) = PlaylistOption::all()
                    .iter()
                    .copied()
                    .find(|p| p.playlist_id() == pl)
                {
                    self.selected_playlist = found;
                }
            }
            if let Some(dev_str) = val["target_device"].as_str() {
                if let Some(dev) = TargetDevicePlatform::parse(dev_str) {
                    self.target_device = dev;
                }
            }
            if let Some(ip) = val["lan_host_ip"].as_str() {
                if !ip.trim().is_empty() {
                    self.lan_host_ip = ip.trim().to_string();
                }
            }
            match action {
                "prepare" => {
                    let res = prepare_build_folder_for_device(
                        Path::new(&self.build_folder),
                        &self.target_version,
                        self.target_device,
                    );
                    self.status_log = match res {
                        Ok(m) => format!("[Discord /launcher prepare] {m}"),
                        Err(e) => format!("[Discord /launcher prepare error] {e}"),
                    };
                    let _ = http_request(
                        &addr,
                        "POST",
                        "/api/projectr/launcher/remote",
                        Some("{\"action\":\"clear\"}"),
                    );
                }
                "launch" => {
                    self.start_session_with_current();
                }
                "stop" => {
                    self.stop_session();
                }
                _ => {}
            }
        }
    }

    fn refresh_console_history(&mut self) {
        match http_request(
            &self.config.admin_addr(),
            "GET",
            "/api/projectr/console/history?limit=25",
            None,
        ) {
            Ok(reply) if reply.status == 200 => {
                self.console_history_preview = format_console_history(&reply.body);
            }
            Ok(reply) => {
                self.console_history_preview = format!(
                    "Console bridge error (HTTP {}): {}",
                    reply.status,
                    backend_error_text(&reply.body)
                );
            }
            Err(err) => {
                self.console_history_preview =
                    format!("Console bridge offline: {err}. Start the local backend first.");
            }
        }
    }

    fn send_console_command(&mut self, command: &str) {
        let command = command.trim();
        if command.is_empty() {
            self.status_log = "Enter a console command first.".to_string();
            return;
        }
        let body = console_command_body(command, "launcher");
        match http_request(
            &self.config.admin_addr(),
            "POST",
            "/api/projectr/console/command",
            Some(&body),
        ) {
            Ok(reply) if reply.status == 200 => {
                let hook_connected = serde_json::from_str::<serde_json::Value>(&reply.body)
                    .ok()
                    .and_then(|v| v.get("hookConnected").and_then(|b| b.as_bool()))
                    .unwrap_or(false);
                self.console_last_result = if hook_connected {
                    format!("Queued '{command}'. The game hook is polling and will run it.")
                } else {
                    format!(
                        "Queued '{command}'. The hook is not polling. Start a Play session with the hook and game server enabled."
                    )
                };
                self.console_history_loaded = true;
                self.refresh_console_history();
            }
            Ok(reply) => {
                self.console_last_result = format!(
                    "Console bridge error (HTTP {}): {}",
                    reply.status,
                    backend_error_text(&reply.body)
                );
            }
            Err(err) => {
                self.console_last_result =
                    format!("Console bridge offline: {err}. Start the local backend first.");
            }
        }
        self.status_log = self.console_last_result.clone();
    }

    fn admin_token(&self) -> Option<String> {
        let typed = self.admin_secret_input.trim();
        if !typed.is_empty() {
            return Some(typed.to_string());
        }
        env::var("PROJECTR_ADMIN_API_KEY")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                env::var("PROJECTR_ADMIN_TOKEN")
                    .ok()
                    .filter(|v| !v.trim().is_empty())
            })
            .map(|v| v.trim().to_string())
    }

    fn post_admin(&mut self, path: &str, body: &str) {
        let addr = self.config.admin_addr();
        let reply = match self.admin_token() {
            Some(token) => http_request_with_headers(
                &addr,
                "POST",
                path,
                Some(body),
                &[("Authorization", &format!("Bearer {token}"))],
                std::time::Duration::from_secs(2),
                std::time::Duration::from_secs(8),
            ),
            None => http_request(&addr, "POST", path, Some(body)),
        };
        match reply {
            Ok(reply) => {
                self.status_log = format!("[Admin {}] HTTP {}: {}", path, reply.status, reply.body);
            }
            Err(e) => {
                self.status_log = format!("[Admin Error] {e}");
            }
        }
    }
}

impl eframe::App for ProjectRLauncherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_remote_discord_command();
        while let Ok(status) = self.server_status_rx.try_recv() {
            self.apply_server_status(&status);
        }
        if let Ok(result) = self.update_rx.try_recv() {
            match result {
                Ok(info) => {
                    self.update_status = if info.available {
                        format!(
                            "Update available: {} for {} (current {}). {}",
                            info.latest_version, info.platform, info.current_version, info.notes
                        )
                    } else {
                        format!("Launcher is up to date (latest {}).", info.latest_version)
                    };
                    self.pending_update = Some(info);
                }
                Err(e) => {
                    self.update_status = format!("Automatic update check skipped: {e}");
                }
            }
            self.status_log = self.update_status.clone();
        }
        egui::TopBottomPanel::top("projectr_header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Project R");
                ui.separator();
                ui.selectable_value(&mut self.active_tab, LauncherTab::StartHere, "Start Here");
                ui.selectable_value(&mut self.active_tab, LauncherTab::PlaySetup, "Play");
                ui.selectable_value(&mut self.active_tab, LauncherTab::ConsoleBridge, "Console");
                ui.selectable_value(&mut self.active_tab, LauncherTab::AdminLocker, "Locker");
                ui.selectable_value(&mut self.active_tab, LauncherTab::ShopAiStudio, "ShopAI");
                ui.selectable_value(
                    &mut self.active_tab,
                    LauncherTab::BackportStudio,
                    "Backport",
                );
                ui.selectable_value(&mut self.active_tab, LauncherTab::FortForge, "FortForge");
                ui.selectable_value(&mut self.active_tab, LauncherTab::SecurityShield, "Shield");
                ui.selectable_value(&mut self.active_tab, LauncherTab::Account, "Account");
            });
        });

        egui::TopBottomPanel::bottom("projectr_status").show(ctx, |ui| {
            ui.label(format!("Status: {}", self.status_log));
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            LauncherTab::StartHere => {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.heading("Start Here: New Launcher, Things to Do, and More");
                    ui.label(
                        "The launcher starts the backend, Discord bot, and client in one place. It scans new build files before every launch, writes the auto-update manifest and SQLite index, injects ProjectR_Hook.dll (and ProjectR_GS.dll), and sends Epic traffic to 127.0.0.1.",
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to("Local portal (127.0.0.1:3000)", "http://127.0.0.1:3000");
                        ui.separator();
                        ui.hyperlink_to("Project website", "https://project-r-b6qqdc.freebuff.site");
                        ui.separator();
                        ui.hyperlink_to("README", "https://github.com/sssssssfhhtgrfeg/Project-RV1/blob/main/README.md");
                    });

                    ui.add_space(10.0);
                    ui.heading("Things to do");
                    ui.label("Follow these steps in order. Each button does the step or opens the right tab.");
                    ui.add_space(4.0);
                    egui::Grid::new("things_to_do_grid")
                        .num_columns(3)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            ui.strong("Done");
                            ui.strong("Step");
                            ui.strong("Action");
                            ui.end_row();

                            ui.label(if !self.build_folder.trim().is_empty() { "[x]" } else { "[ ]" });
                            ui.label(format!(
                                "1. Pick your build folder and season (v{}).",
                                self.target_version
                            ));
                            ui.horizontal(|ui| {
                                if ui.button("Open Play").clicked() {
                                    self.active_tab = LauncherTab::PlaySetup;
                                }
                            });
                            ui.end_row();

                            ui.label("[ ]");
                            ui.label("2. Prepare and clone the client for the target device.");
                            ui.horizontal(|ui| {
                                if ui.button("Prepare now").clicked() {
                                    match prepare_build_folder_for_device(
                                        Path::new(&self.build_folder),
                                        &self.target_version,
                                        self.target_device,
                                    ) {
                                        Ok(msg) => self.status_log = msg,
                                        Err(err) => self.status_log = err,
                                    }
                                }
                            });
                            ui.end_row();

                            ui.label("[ ]");
                            ui.label("3. Scan new build files (manifest + SQLite index). This also runs before each launch.");
                            ui.horizontal(|ui| {
                                if ui.button("Scan now").clicked() {
                                    let exe_dir = env::current_exe()
                                        .ok()
                                        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                                        .unwrap_or_else(|| PathBuf::from("."));
                                    let report = auto_sync::prelaunch_sync(
                                        Some(Path::new(&self.build_folder)),
                                        &self.target_version,
                                        &self.config,
                                        &exe_dir,
                                    );
                                    self.status_log = report.summary();
                                }
                            });
                            ui.end_row();

                            ui.label("[ ]");
                            ui.label("4. Start the offline session (backend, Discord bot, hook, game server, client).");
                            ui.horizontal(|ui| {
                                if ui.button("Play offline").clicked() {
                                    self.start_session_with_current();
                                }
                            });
                            ui.end_row();

                            ui.label("[ ]");
                            ui.label("5. Open the local portal to edit the locker, shop, updates, and console.");
                            ui.horizontal(|ui| {
                                ui.hyperlink_to("Open portal", "http://127.0.0.1:3000");
                            });
                            ui.end_row();

                            ui.label("[ ]");
                            ui.label("6. Send a console or sandbox command to the running game.");
                            ui.horizontal(|ui| {
                                if ui.button("Open Console").clicked() {
                                    self.active_tab = LauncherTab::ConsoleBridge;
                                }
                            });
                            ui.end_row();
                        });

                    ui.add_space(10.0);
                    ui.heading("When you load into Fortnite");
                    ui.label("1. Wait for the lobby. The launcher has started the backend and injected ProjectR_Hook.dll and ProjectR_GS.dll.");
                    ui.label("2. Open the Console tab here or in the portal. 'Hook polling' means the hook is connected. 'Hook waiting' means start a Play session with both DLLs first.");
                    ui.label("3. Send 'listassets weapons' to test the bridge. A done row shows 'Applied in ProjectR_GS: listassets weapons'.");
                    ui.label("4. Start or join a match, then send god, infammo, spawnbot 10, spawnboss Boss_Titan, or cheatscript god; infammo; timescale 1.5.");
                    ui.label("5. Check Recent commands for done or error. If a command fails, check the arguments and make sure both DLLs are loaded.");
                    ui.label("6. Edit the locker and shop before launch. Restart the session if you change your profile while in game.");
                    ui.horizontal(|ui| {
                        if ui.button("Open Console").clicked() {
                            self.active_tab = LauncherTab::ConsoleBridge;
                        }
                        ui.hyperlink_to("Portal Console", "http://127.0.0.1:3000");
                    });

                    ui.add_space(10.0);
                    ui.heading("More tools");
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Locker and progression").clicked() {
                            self.active_tab = LauncherTab::AdminLocker;
                        }
                        if ui.button("ShopAI studio").clicked() {
                            self.active_tab = LauncherTab::ShopAiStudio;
                        }
                        if ui.button("Backport studio").clicked() {
                            self.active_tab = LauncherTab::BackportStudio;
                        }
                        if ui.button("Shield and ports").clicked() {
                            self.active_tab = LauncherTab::SecurityShield;
                        }
                        if ui.button("Account login").clicked() {
                            self.active_tab = LauncherTab::Account;
                        }
                    });

                    ui.add_space(10.0);
                    ui.heading("What is new");
                    ui.label("— Item shop: PNG tiles, a new automatic shop every day at 8 PM local time, manual rotates, and custom shops in the portal Shop tab.");
                    ui.label("— Auto-update index: a JSON manifest and SQLite index cover cosmetics, passes, storefront, weapons, bots, bosses, vehicles, sidekicks, and abilities.");
                    ui.label("— Console command bridge: queue a command in this launcher or the portal. ProjectR_Hook.dll reads it and calls ProjectR_GS_ApplyHostCommand in the game.");
                    ui.label("— Offline endpoints: status, waiting room, version checks, content pages, storefront, profiles, and matchmaking stay local.");
                    ui.label("— New website: a static guide covers the launcher, things to do, an in-game tutorial, sandbox commands, console bridge examples, setup, and limits.");
                    ui.label("— In-game tutorial: open Start Here or the portal Overview after the lobby loads. It lists the first commands to test the console bridge.");
                    ui.label("— Portal: Overview, Locker, Shop, Console, Discord bot, Auto-update, and Downloads tabs at http://127.0.0.1:3000.");
                });
            }

            LauncherTab::PlaySetup => {
                ui.heading("1-Click Setup & Play (OT1 – v44.10)");
                ui.horizontal(|ui| {
                    if let Some(status) = &self.server_status {
                        let chapter = status["activeChapterCode"].as_str().unwrap_or("?");
                        let live = status["liveBuildVersion"].as_str().unwrap_or("?");
                        let dll = status["gameserverDll"].as_str().unwrap_or("ProjectR_GS.dll");
                        ui.colored_label(
                            egui::Color32::from_rgb(120, 220, 140),
                            format!("LIVE: {} — v{} — {}", chapter, live, dll),
                        );
                    } else {
                        ui.label("Live chapter: waiting for backend /api/projectr/status ...");
                    }
                    ui.checkbox(&mut self.follow_live_chapter, "Follow live chapter build");
                });
                if let Some(status) = &self.server_status {
                    if let Some(message) = status["message"].as_str() {
                        ui.label(message);
                    }
                    if let Some(countdown) = status["countdownLabel"]
                        .as_str()
                        .or_else(|| status["countdown_label"].as_str())
                    {
                        ui.colored_label(egui::Color32::from_rgb(255, 196, 87), countdown);
                    } else if let (Some(days), Some(next)) = (
                        status["days_remaining"].as_i64(),
                        status["next_chapter_build"].as_str(),
                    ) {
                        ui.colored_label(
                            egui::Color32::from_rgb(255, 196, 87),
                            format!(
                                "Active Era: {} (v{}) — Next Chapter Rotation in {} Days (next v{})",
                                status["activeChapterCode"].as_str().unwrap_or("?"),
                                status["liveBuildVersion"].as_str().unwrap_or("?"),
                                days,
                                next
                            ),
                        );
                    }
                }
                ui.label("New: build files are scanned before every launch, and the hook bridges console commands. See Start Here for the task list and descriptions.");
                ui.horizontal(|ui| {
                    ui.label("Target Season (OT1 – 44.10):");
                    let presets = supported_season_presets();
                    let active_label = presets
                        .iter()
                        .find(|p| p.version == self.target_version)
                        .map(|p| p.label.as_str())
                        .unwrap_or(self.target_version.as_str());
                    egui::ComboBox::from_id_salt("season_preset_combo")
                        .selected_text(active_label)
                        .show_ui(ui, |ui| {
                            for preset in &presets {
                                if ui
                                    .selectable_label(
                                        self.target_version == preset.version,
                                        &preset.label,
                                    )
                                    .clicked()
                                {
                                    self.target_version = preset.version.clone();
                                    let body = format!(
                                        "{{\"build_version\":\"{}\"}}",
                                        self.target_version
                                    );
                                    self.post_admin("/api/projectr/admin/season", &body);
                                }
                            }
                        });
                    ui.label("Custom:");
                    ui.add(egui::TextEdit::singleline(&mut self.target_version).desired_width(64.0));
                    if ui.button("Apply").clicked() {
                        if is_supported_build_version(&self.target_version) {
                            let body = format!("{{\"build_version\":\"{}\"}}", self.target_version);
                            self.post_admin("/api/projectr/admin/season", &body);
                        } else {
                            self.status_log = format!(
                                "Version '{}' is outside supported range OT1 – 44.10.",
                                self.target_version
                            );
                        }
                    }
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Build Folder:");
                    ui.text_edit_singleline(&mut self.build_folder);
                    if ui.button("Auto-Detect Version").clicked() {
                        if let Some(ver) = detect_version_from_folder(Path::new(&self.build_folder)) {
                            self.target_version = ver.clone();
                            self.status_log = format!("Detected v{ver} from folder path.");
                        } else {
                            self.status_log = "Could not detect version from folder name; choose from preset dropdown or type Custom.".to_string();
                        }
                    }
                    if ui.button("Prepare & Clone Client").clicked() {
                        match prepare_build_folder_for_device(
                            Path::new(&self.build_folder),
                            &self.target_version,
                            self.target_device,
                        ) {
                            Ok(msg) => self.status_log = msg,
                            Err(err) => self.status_log = err,
                        }
                    }
                });

                ui.horizontal(|ui| {
                    if ui.button("Scan New Build Files (Auto-Update Index)").clicked() {
                        let exe_dir = env::current_exe()
                            .ok()
                            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                            .unwrap_or_else(|| PathBuf::from("."));
                        let report = auto_sync::prelaunch_sync(
                            Some(Path::new(&self.build_folder)),
                            &self.target_version,
                            &self.config,
                            &exe_dir,
                        );
                        self.status_log = report.summary();
                    }
                    ui.label("Runs automatically before every launch.");
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Scan for Builds (OT1 – v44.10)").clicked() {
                        let roots = vec![PathBuf::from(&self.build_folder)];
                        self.detected_builds = scan_build_folders(&roots);
                        self.selected_build = None;
                        self.status_log = if self.detected_builds.is_empty() {
                            "No Fortnite build folders found. Put builds under ./builds, ~/Games, C:\\Games or type the folder path.".to_string()
                        } else {
                            format!("Found {} build folder(s). Pick one from the list.", self.detected_builds.len())
                        };
                    }
                    if !self.detected_builds.is_empty() {
                        let builds_snapshot = self.detected_builds.clone();
                        let selected_label = self
                            .selected_build
                            .and_then(|i| builds_snapshot.get(i))
                            .map(|b| format!("{}  ({})", b.label, b.path.display()))
                            .unwrap_or_else(|| "Select detected build…".to_string());
                        egui::ComboBox::from_id_salt("detected_builds_combo")
                            .width(420.0)
                            .selected_text(selected_label)
                            .show_ui(ui, |ui| {
                                for (i, build) in builds_snapshot.iter().enumerate() {
                                    let text = format!("{}  ({})", build.label, build.path.display());
                                    if ui.selectable_label(self.selected_build == Some(i), text).clicked() {
                                        self.selected_build = Some(i);
                                        self.build_folder = build.path.to_string_lossy().to_string();
                                        self.target_version = build.version.clone();
                                        self.status_log = format!("Selected build v{} at {}", build.version, build.path.display());
                                    }
                                }
                            });
                    }
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Target Device:");
                    egui::ComboBox::from_id_salt("target_device_combo")
                        .selected_text(self.target_device.label())
                        .show_ui(ui, |ui| {
                            for dev in TargetDevicePlatform::all() {
                                if ui
                                    .selectable_value(&mut self.target_device, *dev, dev.label())
                                    .clicked()
                                {
                                    let body = serde_json::json!({
                                        "target_device": self.target_device,
                                        "lan_host_ip": self.lan_host_ip
                                    })
                                    .to_string();
                                    self.post_admin("/api/projectr/launcher/remote", &body);
                                }
                            }
                        });
                    ui.label("LAN Host IP:");
                    ui.add(egui::TextEdit::singleline(&mut self.lan_host_ip).desired_width(110.0));
                    if ui.button("Export Device Config").clicked() {
                        match export_device_bridge_bundle(
                            self.target_device,
                            &self.lan_host_ip,
                            &self.target_version,
                            &self.config,
                        ) {
                            Ok(msg) => self.status_log = msg,
                            Err(err) => self.status_log = err,
                        }
                    }
                });

                if self.target_device == TargetDevicePlatform::IosChapter1S3 {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Patched iOS .ipa:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.ios_ipa_path).desired_width(220.0),
                        );
                        if ui.button("Sideload .ipa over USB").clicked() {
                            match sideload_ios_ipa(Path::new(&self.ios_ipa_path)) {
                                Ok(msg) => self.status_log = msg,
                                Err(err) => self.status_log = err,
                            }
                        }
                    });
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Mode / Playlist:");
                    egui::ComboBox::from_id_salt("playlist_combo")
                        .selected_text(self.selected_playlist.label())
                        .show_ui(ui, |ui| {
                            for opt in PlaylistOption::all() {
                                ui.selectable_value(&mut self.selected_playlist, *opt, opt.label());
                            }
                        });
                    ui.checkbox(&mut self.inject_gameserver, "Inject Local GameServer DLL (ProjectR_GS.dll)");
                });

                ui.add_space(8.0);
                ui.add(egui::Slider::new(&mut self.bot_count, 0..=99).text("AI Bot Fill (0-99)"));

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Play Offline Session (Backend + Discord Bot + Client)").clicked() {
                        self.start_session_with_current();
                    }
                    if ui.button("Check Discord Bot").clicked() {
                        let bot_addr = format!("127.0.0.1:{}", self.config.discord.ipc_port);
                        match http_request(&bot_addr, "GET", "/", None) {
                            Ok(r) => self.status_log = format!("[Discord Bot] {}", r.body),
                            Err(e) => self.status_log = format!("[Discord Bot offline] {e}"),
                        }
                    }
                    if ui.button("Stop Session").clicked() {
                        self.stop_session();
                    }
                });

                ui.add_space(10.0);
                ui.separator();
                ui.heading("Updates");
                ui.horizontal(|ui| {
                    ui.label(format!("Current launcher version: {}", env!("CARGO_PKG_VERSION")));
                });
                ui.horizontal(|ui| {
                    ui.label("Manifest URL:");
                    ui.add(egui::TextEdit::singleline(&mut self.update_manifest_url).desired_width(420.0));
                });
                ui.label(format!(
                    "Published manifest is tried first; local fallback: {}",
                    self.update_local_manifest_url
                ));
                ui.horizontal(|ui| {
                    if ui.button("Check for Update").clicked() {
                        let sources = updater::manifest_sources(
                            &self.update_manifest_url,
                            &self.update_local_manifest_url,
                        );
                        match updater::check_for_update_sources(&sources, env!("CARGO_PKG_VERSION")) {
                            Ok(info) => {
                                self.update_status = if info.available {
                                    format!(
                                        "Update available: {} for {} (current {}). {}",
                                        info.latest_version, info.platform, info.current_version, info.notes
                                    )
                                } else {
                                    format!("Launcher is up to date (latest {}).", info.latest_version)
                                };
                                self.pending_update = Some(info);
                            }
                            Err(e) => {
                                self.update_status = format!("Update check failed: {e}");
                                self.pending_update = None;
                            }
                        }
                        self.status_log = self.update_status.clone();
                    }
                    let can_download = self.pending_update.as_ref().map(|i| i.available).unwrap_or(false);
                    if ui
                        .add_enabled(can_download, egui::Button::new("Download & Install"))
                        .clicked()
                    {
                        if let Some(info) = self.pending_update.clone() {
                            let dest = env::current_exe()
                                .ok()
                                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                                .unwrap_or_else(|| PathBuf::from("."));
                            match updater::download_update(&info, &dest) {
                                Ok(path) => match updater::apply_update(&path) {
                                    Ok(msg) => {
                                        self.update_status = msg;
                                        self.staged_update = Some(path);
                                    }
                                    Err(e) => {
                                        self.update_status = format!(
                                            "Update staged at {} but apply failed: {e}",
                                            path.display()
                                        );
                                    }
                                },
                                Err(e) => self.update_status = format!("Update download failed: {e}"),
                            }
                        }
                        self.status_log = self.update_status.clone();
                    }
                    if let Some(path) = self.staged_update.clone() {
                        if ui.button("Apply Staged Update").clicked() {
                            match updater::apply_update(&path) {
                                Ok(msg) => self.update_status = msg,
                                Err(e) => self.update_status = format!("Apply staged update failed: {e}"),
                            }
                            self.status_log = self.update_status.clone();
                        }
                    }
                });
                ui.label(&self.update_status);
            }

            LauncherTab::ConsoleBridge => {
                if !self.console_history_loaded {
                    self.console_history_loaded = true;
                    self.refresh_console_history();
                }
                ui.heading("Console Command Bridge");
                ui.label("Queue a sandbox or host command. ProjectR_Hook.dll collects it and calls ProjectR_GS_ApplyHostCommand inside the running game. Wait for the lobby, then start with 'listassets weapons' to test the bridge.");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Command:");
                    ui.add(egui::TextEdit::singleline(&mut self.console_command_input).desired_width(460.0));
                    if ui.button("Send Command").clicked() {
                        let command = self.console_command_input.clone();
                        self.send_console_command(&command);
                    }
                    if ui.button("Refresh History").clicked() {
                        self.refresh_console_history();
                    }
                });
                ui.label(&self.console_last_result);
                ui.add_space(6.0);
                ui.label("Quick commands:");
                ui.horizontal_wrapped(|ui| {
                    for example in [
                        "listassets weapons",
                        "spawnbot 10",
                        "spawnboss Boss_Titan",
                        "giveweapon WID_Assault_Auto_Athena_SR 1",
                        "god",
                        "infammo",
                        "cheatscript god; infammo; timescale 1.5",
                    ] {
                        if ui.button(example).clicked() {
                            self.console_command_input = example.to_string();
                            self.send_console_command(example);
                        }
                    }
                });
                ui.add_space(8.0);
                ui.separator();
                ui.label("Recent commands (newest first):");
                egui::ScrollArea::vertical().max_height(250.0).show(ui, |ui| {
                    ui.monospace(&self.console_history_preview);
                });
            }

            LauncherTab::AdminLocker => {
                ui.heading("Admin Locker & Progression");
                ui.horizontal(|ui| {
                    if ui.button("Unlock All Mode").clicked() {
                        self.progression_mode = ProgressionMode::UnlockAll;
                        self.post_admin(
                            "/api/projectr/admin/mode",
                            "{\"progression_mode\":\"unlock_all\"}",
                        );
                    }
                    if ui.button("Progression Mode").clicked() {
                        self.progression_mode = ProgressionMode::Progression;
                        self.post_admin(
                            "/api/projectr/admin/mode",
                            "{\"progression_mode\":\"progression\"}",
                        );
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Slider::new(&mut self.peely_percent, 0..=100)
                            .text("Golden Peely % (maps to Level 350)"),
                    );
                    if ui.button("Apply Peely").clicked() {
                        let lvl = (self.peely_percent * 350) / 100;
                        let body = format!(
                            "{{\"template_id\":\"AthenaCharacter:CID_694_Athena_Commando_M_BananaAgent_Gold\",\"level\":{lvl}}}"
                        );
                        self.post_admin("/api/projectr/admin/locker/progressive_level", &body);
                    }
                });

                ui.horizontal(|ui| {
                    ui.add(
                        egui::Slider::new(&mut self.scratched_8ball_percent, 0..=100)
                            .text("Scratched 8-Ball %"),
                    );
                    if ui.button("Apply 8-Ball").clicked() {
                        let body = format!(
                            "{{\"template_id\":\"AthenaCharacter:CID_563_Athena_Commando_M_8Ball\",\"level\":{}}}",
                            self.scratched_8ball_percent
                        );
                        self.post_admin("/api/projectr/admin/locker/progressive_level", &body);
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("V-Bucks:");
                    ui.text_edit_singleline(&mut self.vbucks_input);
                    if ui.button("Set V-Bucks").clicked() {
                        let amt: i64 = self.vbucks_input.trim().parse().unwrap_or(13500);
                        self.post_admin(
                            "/api/projectr/admin/locker/set_vbucks",
                            &format!("{{\"amount\":{amt}}}"),
                        );
                    }
                    if ui.button("Reset Refund Tickets").clicked() {
                        self.post_admin(
                            "/api/projectr/admin/locker/reset_refund_tickets",
                            "{\"tickets\":3}",
                        );
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Template ID:");
                    ui.text_edit_singleline(&mut self.grant_template_input);
                    if ui.button("Grant").clicked() {
                        let body = format!("{{\"template_id\":\"{}\"}}", self.grant_template_input);
                        self.post_admin("/api/projectr/admin/locker/grant", &body);
                    }
                });
            }

            LauncherTab::ShopAiStudio => {
                ui.heading("ProjectR-ShopAI Studio");
                ui.horizontal(|ui| {
                    if ui.button("Load Current Shop").clicked() {
                        let addr = self.config.http_addr();
                        match http_request(&addr, "GET", "/fortnite/api/storefront/v2/catalog", None) {
                            Ok(r) => self.shop_catalog_preview = r.body,
                            Err(e) => self.shop_catalog_preview = e,
                        }
                    }
                    if ui.button("Force shop rotation").clicked() {
                        let addr = self.config.http_addr();
                        match http_request(&addr, "POST", "/api/projectr/shop/rotate", Some("{}")) {
                            Ok(r) => self.shop_catalog_preview = r.body,
                            Err(e) => self.shop_catalog_preview = e,
                        }
                    }
                });
                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    ui.monospace(&self.shop_catalog_preview);
                });
            }

            LauncherTab::BackportStudio => {
                ui.heading("Backport Studio (.NET 10)");
                ui.horizontal(|ui| {
                    ui.label("Retail Paks Path:");
                    ui.text_edit_singleline(&mut self.pak_source_input);
                });
                if ui.button("Run project-r-backporter").clicked() {
                    let exe_dir = env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                        .unwrap_or_else(|| PathBuf::from("."));
                    let candidate_exe = exe_dir.join("project-r-backporter.exe");
                    let output = if candidate_exe.exists() {
                        Command::new(candidate_exe)
                            .args(["--paks", &self.pak_source_input, "--out", "ProjectR_Data\\~mods"])
                            .output()
                    } else {
                        Command::new("dotnet")
                            .args([
                                "run",
                                "--project",
                                "project-r-backporter/project-r-backporter.csproj",
                                "--",
                                "--paks",
                                &self.pak_source_input,
                                "--out",
                                "ProjectR_Data\\~mods",
                            ])
                            .output()
                    };
                    match output {
                        Ok(out) => {
                            self.status_log = format!(
                                "Backporter exit={}: {}",
                                out.status,
                                String::from_utf8_lossy(&out.stdout)
                            );
                        }
                        Err(e) => self.status_log = format!("Backporter invocation failed: {e}"),
                    }
                }
            }

            LauncherTab::Account => {
                ui.heading("Account Login & Registration");
                ui.label("Local accounts are stored by the Rust backend (SQLite WAL). Logged-in sessions pass this account as -AUTH_LOGIN.");
                ui.label("Use a custom display name (3-32 ASCII letters, digits, spaces, _ - .). Brackets such as [EPIC] are not allowed. The same name works in offline and online multiplayer.");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Backend URL:");
                    ui.add(egui::TextEdit::singleline(&mut self.account_backend_url).desired_width(260.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Account ID:");
                    ui.add(egui::TextEdit::singleline(&mut self.account_id_input).desired_width(220.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Display Name:");
                    ui.add(egui::TextEdit::singleline(&mut self.account_display_name_input).desired_width(220.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Password:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.account_password_input)
                            .password(true)
                            .desired_width(220.0),
                    );
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Register").clicked() {
                        match backend_addr_from_url(&self.account_backend_url) {
                            Ok(addr) => {
                                let account_id = self.account_id_input.trim().to_string();
                                let display_name = if self.account_display_name_input.trim().is_empty() {
                                    account_id.clone()
                                } else {
                                    self.account_display_name_input.trim().to_string()
                                };
                                let body = serde_json::json!({
                                    "accountId": account_id,
                                    "displayName": display_name,
                                    "password": self.account_password_input,
                                })
                                .to_string();
                                match http_request(&addr, "POST", "/api/projectr/accounts/register", Some(&body)) {
                                    Ok(r) if r.status == 200 => match serde_json::from_str::<serde_json::Value>(&r.body) {
                                        Ok(v) => {
                                            let acc = v["accountId"].as_str().unwrap_or(&account_id).to_string();
                                            let name = v["displayName"].as_str().unwrap_or(&display_name).to_string();
                                            self.logged_in_token = v["sessionToken"].as_str().map(str::to_string);
                                            self.account_display_name_input = name.clone();
                                            self.account_status = format!("Registered account {acc} ({name}).");
                                        }
                                        Err(e) => self.account_status = format!("Register returned invalid JSON: {e}"),
                                    },
                                    Ok(r) => self.account_status = format!("Register failed (HTTP {}): {}", r.status, r.body),
                                    Err(e) => self.account_status = format!("Register failed: {e}"),
                                }
                            }
                            Err(e) => self.account_status = e,
                        }
                        self.status_log = self.account_status.clone();
                    }
                    if ui.button("Log In").clicked() {
                        match backend_addr_from_url(&self.account_backend_url) {
                            Ok(addr) => {
                                let account_id = self.account_id_input.trim().to_string();
                                let body = serde_json::json!({
                                    "accountId": account_id,
                                    "password": self.account_password_input,
                                })
                                .to_string();
                                match http_request(&addr, "POST", "/api/projectr/accounts/login", Some(&body)) {
                                    Ok(r) if r.status == 200 => match serde_json::from_str::<serde_json::Value>(&r.body) {
                                        Ok(v) => {
                                            let acc = v["accountId"].as_str().unwrap_or(&account_id).to_string();
                                            let name = v["displayName"].as_str().unwrap_or("").to_string();
                                            let vbucks = v["vbucks"].as_i64().map(|n| n.to_string()).unwrap_or_else(|| "?".to_string());
                                            let has_token = v["sessionToken"].as_str().map(|t| !t.is_empty()).unwrap_or(false);
                                            self.logged_in_account = Some(acc.clone());
                                            self.logged_in_token = v["sessionToken"].as_str().map(str::to_string);
                                            self.account_display_name_input = name.clone();
                                            env::set_var("PROJECTR_ACCOUNT_ID", &acc);
                                            self.account_status = format!(
                                                "Logged in as {acc} ({name}) · V-Bucks: {vbucks} · session token: {}",
                                                if has_token { "received" } else { "missing" }
                                            );
                                        }
                                        Err(e) => self.account_status = format!("Login returned invalid JSON: {e}"),
                                    },
                                    Ok(r) => self.account_status = format!("Login failed (HTTP {}): {}", r.status, r.body),
                                    Err(e) => self.account_status = format!("Login failed: {e}"),
                                }
                            }
                            Err(e) => self.account_status = e,
                        }
                        self.status_log = self.account_status.clone();
                    }
                    if ui.button("Log Out").clicked() {
                        self.logged_in_account = None;
                        self.logged_in_token = None;
                        env::remove_var("PROJECTR_ACCOUNT_ID");
                        self.account_status = "Logged out. Offline sessions use ProjectR_OfflineUser.".to_string();
                        self.status_log = self.account_status.clone();
                    }
                    if ui.button("Update Display Name").clicked() {
                        match backend_addr_from_url(&self.account_backend_url) {
                            Ok(addr) => {
                                let display_name = self.account_display_name_input.trim().to_string();
                                let account_id = self.account_id_input.trim().to_string();
                                let reply = if !self.account_password_input.is_empty() {
                                    let body = serde_json::json!({
                                        "accountId": &account_id,
                                        "password": &self.account_password_input,
                                        "displayName": &display_name,
                                    })
                                    .to_string();
                                    Some(http_request(
                                        &addr,
                                        "POST",
                                        "/api/projectr/accounts/display-name",
                                        Some(&body),
                                    ))
                                } else if let Some(token) = self.logged_in_token.clone() {
                                    let body = serde_json::json!({ "displayName": &display_name }).to_string();
                                    let header = format!("Bearer {token}");
                                    Some(http_request_with_headers(
                                        &addr,
                                        "POST",
                                        "/api/projectr/accounts/display-name",
                                        Some(&body),
                                        &[("Authorization", header.as_str())],
                                        std::time::Duration::from_secs(2),
                                        std::time::Duration::from_secs(8),
                                    ))
                                } else {
                                    None
                                };
                                match reply {
                                    Some(Ok(r)) if r.status == 200 => {
                                        match serde_json::from_str::<serde_json::Value>(&r.body) {
                                            Ok(v) => {
                                                let name = v["displayName"]
                                                    .as_str()
                                                    .unwrap_or(&display_name)
                                                    .to_string();
                                                self.account_display_name_input = name.clone();
                                                self.account_status = format!(
                                                    "Display name updated to {name}. Restart a running game session to see it there."
                                                );
                                            }
                                            Err(e) => self.account_status = format!("Display name update returned invalid JSON: {e}"),
                                        }
                                    }
                                    Some(Ok(r)) => self.account_status = format!("Display name update failed (HTTP {}): {}", r.status, r.body),
                                    Some(Err(e)) => self.account_status = format!("Display name update failed: {e}"),
                                    None => self.account_status = "Log in or type your password to update the display name.".to_string(),
                                }
                            }
                            Err(e) => self.account_status = e,
                        }
                        self.status_log = self.account_status.clone();
                    }
                });
                ui.add_space(8.0);
                ui.label(match &self.logged_in_account {
                    Some(acc) => format!("Active account: {acc} (launched sessions use -AUTH_LOGIN={acc})"),
                    None => "No account logged in. Offline sessions use ProjectR_OfflineUser.".to_string(),
                });
                ui.label(&self.account_status);
            }

            LauncherTab::FortForge => {
                ui.heading("FortForge Build Catalog (read-only API)");
                ui.label("Public catalog: https://fortforge.co.uk/api/v1/builds. Set FORTFORGE_API_KEY in the environment for partner rich builds, AES keys, and mappings. Keys are never stored in the launcher.");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("Search:");
                    ui.add(egui::TextEdit::singleline(&mut self.fortforge_search).desired_width(170.0));
                    ui.label("Platform:");
                    egui::ComboBox::from_id_salt("fortforge_platform")
                        .selected_text(match self.fortforge_platform.as_str() {
                            "all" => "All platforms",
                            "pc" => "Windows PC / UEFN",
                            "xbox" => "Xbox One / Series",
                            "ps4" => "PS4",
                            "ps5" => "PS5",
                            "switch" => "Nintendo Switch",
                            "ios" => "iOS",
                            "android" => "Android",
                            "macos" => "macOS",
                            other => other,
                        })
                        .show_ui(ui, |ui| {
                            for (id, label) in [
                                ("all", "All platforms"),
                                ("pc", "Windows PC / UEFN"),
                                ("xbox", "Xbox One / Series"),
                                ("ps4", "PS4"),
                                ("ps5", "PS5"),
                                ("switch", "Nintendo Switch"),
                                ("ios", "iOS"),
                                ("android", "Android"),
                                ("macos", "macOS"),
                            ] {
                                ui.selectable_value(&mut self.fortforge_platform, id.to_string(), label);
                            }
                        });
                    if ui.button("Load builds").clicked() {
                        match fortforge::fetch_builds(&self.fortforge_search, &self.fortforge_platform, 1, 50) {
                            Ok(page) => {
                                let total = page.pagination.total_items;
                                let count = page.data.len();
                                self.fortforge_builds = page.data;
                                self.fortforge_selected = None;
                                self.fortforge_preview.clear();
                                self.fortforge_status = format!("Loaded {count} build(s) of {total} from FortForge.");
                            }
                            Err(e) => {
                                self.fortforge_status = format!("FortForge catalog error: {e}");
                            }
                        }
                        self.status_log = self.fortforge_status.clone();
                    }
                });
                ui.label(&self.fortforge_status);
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    let builds = self.fortforge_builds.clone();
                    if builds.is_empty() {
                        ui.label("No builds loaded yet. Search by version (for example 12.41, 44.10, OT) or leave empty for newest builds.");
                    }
                    for (index, build) in builds.iter().enumerate() {
                        if ui
                            .selectable_label(self.fortforge_selected == Some(index), build.label())
                            .clicked()
                        {
                            self.fortforge_selected = Some(index);
                            self.fortforge_preview = serde_json::to_string_pretty(build).unwrap_or_default();
                        }
                    }
                });
                let selected = self.fortforge_selected.and_then(|i| self.fortforge_builds.get(i)).cloned();
                if let Some(build) = selected {
                    ui.separator();
                    ui.label(format!("Selected: {} ({})", build.title, build.id));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Use this version").clicked() {
                            let version = build.best_version();
                            if is_supported_build_version(&version) {
                                self.target_version = version.clone();
                                if let Some(device) = build.target_device() {
                                    self.target_device = device;
                                }
                                self.fortforge_status = format!("Selected target version {version} for {}. Open the Play tab to prepare or launch.", self.target_device.label());
                            } else {
                                self.fortforge_status = format!("FortForge build {version} is outside the OT1-v44.10 launcher presets; review it manually before launching.");
                            }
                            self.status_log = self.fortforge_status.clone();
                        }
                        if ui.button("Fetch details").clicked() {
                            match fortforge::fetch_build_detail(&build.id) {
                                Ok(public) => {
                                    let preview = if fortforge::api_key().is_some() {
                                        match fortforge::fetch_rich_build(&build.id) {
                                            Ok(rich) => serde_json::json!({"public": public, "rich": rich}),
                                            Err(e) => serde_json::json!({"public": public, "partnerWarning": e}),
                                        }
                                    } else {
                                        serde_json::json!({"public": public, "partnerWarning": "Set FORTFORGE_API_KEY for rich build data and AES keys."})
                                    };
                                    self.fortforge_preview = serde_json::to_string_pretty(&preview).unwrap_or_default();
                                    self.fortforge_status = format!("Loaded details for {}.", build.title);
                                }
                                Err(e) => self.fortforge_status = format!("Detail lookup failed: {e}"),
                            }
                            self.status_log = self.fortforge_status.clone();
                        }
                        if ui.button("Import AES / mappings / pack").clicked() {
                            let database_dir = PathBuf::from(&self.config.storage.database_dir);
                            match fortforge::import_build(&build, &database_dir, true) {
                                Ok(summary) => {
                                    let mut lines = vec![
                                        format!("Imported {} ({}) into {}", summary.version, summary.build_id, summary.import_dir),
                                        format!("Engine: {} | CL: {} | AES keys: {} (main: {}, dynamic: {})", summary.engine_version.as_deref().unwrap_or("unknown"), summary.changelist.as_deref().unwrap_or("unknown"), summary.aes_key_count, summary.main_key_present, summary.dynamic_key_count),
                                        format!("Mappings downloaded: {} | Version pack: {}", summary.mappings_downloaded, summary.version_pack_path.as_deref().unwrap_or("none")),
                                    ];
                                    lines.extend(summary.files.iter().map(|f| format!("File: {f}")));
                                    lines.extend(summary.warnings.iter().map(|w| format!("Warning: {w}")));
                                    self.fortforge_preview = lines.join("\n");
                                    self.fortforge_status = format!("Imported {} AES key(s) for {}.", summary.aes_key_count, summary.version);
                                }
                                Err(e) => {
                                    self.fortforge_preview = format!("Import failed: {e}");
                                    self.fortforge_status = format!("Import failed: {e}");
                                }
                            }
                            self.status_log = self.fortforge_status.clone();
                        }
                    });
                }
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    ui.monospace(if self.fortforge_preview.is_empty() { "Select a build to inspect its public record." } else { &self.fortforge_preview });
                });
            }

            LauncherTab::SecurityShield => {
                ui.heading("ProjectR-Shield Status");
                ui.label("Loopback Isolation: 127.0.0.1 (3551 HTTP, 3552 XMPP, 3553 Admin, 7777 GS UDP @ 60Hz). Cross-platform anti-cheat checks cheat signals only and never blocks a platform or hardware.");
                ui.horizontal(|ui| {
                    ui.label("Admin Secret (PROJECTR_ADMIN_TOKEN):");
                    ui.add(egui::TextEdit::singleline(&mut self.admin_secret_input).password(true));
                    if ui.button("Apply Secret").clicked() {
                        let entered = self.admin_secret_input.trim();
                        let env_token = env::var("PROJECTR_ADMIN_TOKEN").unwrap_or_default();
                        let env_ok =
                            !env_token.trim().is_empty() && entered == env_token.trim();
                        if env_ok {
                            self.post_admin(
                                "/api/projectr/shield/telemetry",
                                "{\"event_id\":\"\",\"timestamp\":\"2026-01-01T00:00:00Z\",\"process_name\":\"ProjectR-Launcher.exe\",\"loopback_verified\":true,\"hook_integrity_ok\":true,\"gameserver_tick_rate\":60,\"status\":\"nominal\",\"message\":\"Admin token verified via launcher\"}",
                            );
                        } else {
                            self.status_log = "Invalid Admin Secret.".to_string();
                        }
                    }
                });
                if ui.button("Query Shield Status").clicked() {
                    let addr = self.config.admin_addr();
                    let reply = match self.admin_token() {
                        Some(token) => http_request_with_headers(
                            &addr,
                            "GET",
                            "/api/projectr/shield/status",
                            None,
                            &[("Authorization", &format!("Bearer {token}"))],
                            std::time::Duration::from_secs(2),
                            std::time::Duration::from_secs(5),
                        ),
                        None => http_request(&addr, "GET", "/api/projectr/shield/status", None),
                    };
                    match reply {
                        Ok(r) => self.shield_status_preview = r.body,
                        Err(e) => self.shield_status_preview = e,
                    }
                }
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    ui.monospace(&self.shield_status_preview);
                });
            }
        });
    }
}

impl Drop for ProjectRLauncherApp {
    fn drop(&mut self) {
        self.stop_session();
    }
}

fn cli_arg_value(args: &[String], flag: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == flag {
            if let Some(value) = iter.next() {
                if !value.starts_with("--") {
                    return Some(value.clone());
                }
            }
            return None;
        }
        if let Some(rest) = arg.strip_prefix(&format!("{flag}=")) {
            return Some(rest.to_string());
        }
    }
    None
}

fn resolve_scan_target(args: &[String], cfg: &ProjectRConfig) -> (Option<PathBuf>, String) {
    let explicit_folder = cli_arg_value(args, "--build-folder")
        .or_else(|| {
            env::var("PROJECTR_FORTNITE_DIR")
                .ok()
                .filter(|v| !v.trim().is_empty())
        })
        .map(PathBuf::from);
    let detected = scan_build_folders(&[]);
    let build_folder = explicit_folder.or_else(|| {
        let preferred = detected
            .iter()
            .find(|b| b.version == cfg.project.build_version)
            .or_else(|| detected.first());
        preferred.map(|b| b.path.clone())
    });
    let build_version = cli_arg_value(args, "--build-version")
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            build_folder
                .as_ref()
                .and_then(|folder| detect_version_from_folder(folder))
        })
        .or_else(|| {
            build_folder.as_ref().and_then(|folder| {
                detected
                    .iter()
                    .find(|b| &b.path == folder)
                    .map(|b| b.version.clone())
            })
        })
        .unwrap_or_else(|| cfg.project.build_version.clone());
    (build_folder, build_version)
}

fn run_scan_fortnite_cli(args: &[String], cfg: &ProjectRConfig) -> i32 {
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    // Accept an optional positional folder after --scan-fortnite, plus
    // --build-folder / --build-version / --database-dir / --data-dir pairs.
    let mut scan_args: Vec<String> = Vec::new();
    let mut i = 1usize;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--scan-fortnite" {
            if let Some(next) = args.get(i + 1) {
                if !next.starts_with("--") {
                    scan_args.push("--build-folder".to_string());
                    scan_args.push(next.clone());
                    i += 2;
                    continue;
                }
            }
            i += 1;
            continue;
        }
        if matches!(
            arg.as_str(),
            "--build-folder" | "--build-version" | "--database-dir" | "--data-dir"
        ) {
            scan_args.push(arg.clone());
            if let Some(value) = args.get(i + 1) {
                scan_args.push(value.clone());
                i += 2;
                continue;
            }
        }
        i += 1;
    }
    let (folder, version) = resolve_scan_target(&scan_args, cfg);
    println!("Project R Fortnite auto-update scan");
    println!(
        "  Build folder: {}",
        folder
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "(auto-detected folders)".to_string())
    );
    println!("  Build version: {version}");
    let report = auto_sync::prelaunch_sync(folder.as_deref(), &version, cfg, &exe_dir);
    println!("  {}", report.summary());
    if report.ok {
        0
    } else {
        1
    }
}

fn run_auto_update_cli(args: &[String]) -> i32 {
    let skip_packs = args.iter().any(|a| a == "--no-packs");
    let skip_auto_scan = args.iter().any(|a| a == "--no-auto-scan");
    let cfg = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
    let manifest_sources = updater::manifest_sources_for_port(cfg.network.http_eos_port);
    let manifest_url = manifest_sources
        .first()
        .cloned()
        .unwrap_or_else(|| updater::DEFAULT_REMOTE_MANIFEST_URL.to_string());
    let mut launcher_ok = true;
    println!("Project R auto-update");
    println!("  Launcher manifest: {manifest_url}");
    if manifest_sources.len() > 1 {
        println!("  Local fallback: {}", manifest_sources[1]);
    }
    let dest = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    match updater::auto_update_launcher_sources(&manifest_sources, env!("CARGO_PKG_VERSION"), &dest)
    {
        Ok(report) => {
            println!("  Launcher: {}", report.message);
            if report.update_available {
                println!(
                    "  Version: {} (current {})",
                    report.latest_version,
                    env!("CARGO_PKG_VERSION")
                );
            }
        }
        Err(err) => {
            launcher_ok = false;
            println!("  Launcher: update check skipped ({err})");
            if env::var(updater::MANIFEST_URL_ENV)
                .ok()
                .map(|v| v.trim().is_empty())
                .unwrap_or(true)
            {
                println!(
                    "  Hint: check your internet connection, publish a GitHub release with latest.json, start ProjectR-Backend for the local fallback, or set {} to a manifest URL.",
                    updater::MANIFEST_URL_ENV
                );
            }
        }
    }
    let mut packs_ok = true;
    let mut packs_skipped = false;
    if skip_packs {
        packs_skipped = true;
        println!("  Packs: skipped (--no-packs)");
    } else if !project_r_shared::version_packs::pack_sync_enabled() {
        packs_skipped = true;
        println!("  Packs: skipped (PROJECTR_PACK_SYNC=0)");
    } else {
        let url = project_r_shared::version_packs::default_pack_feed_url();
        let target = project_r_shared::version_packs::default_version_packs_dir()
            .unwrap_or_else(project_r_shared::version_packs::auto_packs_dir);
        match project_r_shared::version_packs::sync_packs_from_feed_url(&url, &target) {
            Ok(report) => {
                if report.added.is_empty() {
                    println!("  Packs: up to date ({} in feed)", report.feed_pack_count);
                } else {
                    println!("  Packs: added {}", report.added.join(", "));
                }
            }
            Err(err) => {
                packs_ok = false;
                println!("  Packs: sync skipped ({err})");
            }
        }
    }
    let mut scan_ok = true;
    if skip_auto_scan {
        println!("  Auto-update scan: skipped (--no-auto-scan)");
    } else {
        let (folder, version) = resolve_scan_target(args, &cfg);
        let report = auto_sync::prelaunch_sync(folder.as_deref(), &version, &cfg, &dest);
        scan_ok = report.ok;
        println!("  {}", report.summary());
    }
    if launcher_ok && (packs_skipped || packs_ok) && scan_ok {
        0
    } else {
        1
    }
}

fn console_command_body(command: &str, source: &str) -> String {
    serde_json::json!({
        "command": command.trim(),
        "source": source,
    })
    .to_string()
}

fn backend_error_text(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(error) = value.get("error").and_then(|v| v.as_str()) {
            return error.to_string();
        }
    }
    let trimmed = body.trim();
    if trimmed.is_empty() {
        "No response body.".to_string()
    } else {
        trimmed.chars().take(200).collect()
    }
}

fn format_console_history(body: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return body.trim().to_string();
    };
    let hook_connected = value
        .get("hookConnected")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let pending = value.get("pending").and_then(|v| v.as_u64()).unwrap_or(0);
    let mut out = format!(
        "Hook bridge: {} | Pending: {}\n",
        if hook_connected {
            "connected"
        } else {
            "waiting"
        },
        pending
    );
    let mut count = 0usize;
    if let Some(records) = value.get("records").and_then(|v| v.as_array()) {
        for record in records {
            let seq = record.get("seq").and_then(|v| v.as_u64()).unwrap_or(0);
            let status = record.get("status").and_then(|v| v.as_str()).unwrap_or("?");
            let source = record
                .get("source")
                .and_then(|v| v.as_str())
                .unwrap_or("api");
            let command = record.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let message = record.get("message").and_then(|v| v.as_str()).unwrap_or("");
            out.push_str(&format!("#{seq} [{status}] ({source}) {command}"));
            if !message.is_empty() {
                out.push_str(&format!(" -> {message}"));
            }
            out.push('\n');
            count += 1;
        }
    }
    if count == 0 {
        out.push_str("No console commands queued yet.\n");
    }
    out
}

#[allow(clippy::items_after_test_module)] // main() stays at the bottom of the binary entry file.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_request_body_has_command_and_source() {
        let body = console_command_body("  spawnboss Boss_Titan  ", "launcher");
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["command"], "spawnboss Boss_Titan");
        assert_eq!(value["source"], "launcher");
    }

    #[test]
    fn console_history_is_readable() {
        let body = r#"{"ok":true,"hookConnected":true,"pending":1,"records":[{"seq":2,"status":"queued","source":"portal","command":"god"},{"seq":1,"status":"done","source":"launcher","command":"listassets weapons","message":"Listed 12 assets"}]}"#;
        let text = format_console_history(body);
        assert!(text.contains("Hook bridge: connected | Pending: 1"));
        assert!(text.contains("#2 [queued] (portal) god"));
        assert!(text.contains("#1 [done] (launcher) listassets weapons -> Listed 12 assets"));
        let empty = format_console_history(r#"{"hookConnected":false,"pending":0,"records":[]}"#);
        assert!(empty.contains("Hook bridge: waiting"));
        assert!(empty.contains("No console commands queued yet."));
        assert_eq!(format_console_history("plain error"), "plain error");
    }

    #[test]
    fn backend_errors_are_extracted() {
        assert_eq!(
            backend_error_text(r#"{"error":"Unknown command"}"#),
            "Unknown command"
        );
        assert_eq!(backend_error_text("  "), "No response body.");
        assert!(backend_error_text("plain text").contains("plain text"));
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let is_auto_update = args.iter().any(|a| a == "--auto-update");
    let is_scan = args.iter().any(|a| a == "--scan-fortnite");
    let is_e2e = args.iter().any(|a| a == "--e2e-test");
    let is_mock_verify = args.iter().any(|a| a == "--mock-verify");
    let is_hardware_report = args.iter().any(|a| a == "--hardware-report");

    if is_hardware_report {
        let report = project_r_shared::hardware::detect_hardware_report();
        match serde_json::to_string_pretty(&report) {
            Ok(json) => println!("{json}"),
            Err(err) => {
                eprintln!("Could not serialize hardware report: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    if is_scan {
        let cfg = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
        let code = run_scan_fortnite_cli(&args, &cfg);
        std::process::exit(code);
    }

    if is_auto_update {
        let code = run_auto_update_cli(&args);
        std::process::exit(code);
    }

    if is_e2e || is_mock_verify {
        if let Err(err) = verify::run_standalone_verification(is_mock_verify) {
            eprintln!("[FAIL] {err}");
            std::process::exit(1);
        }
        return;
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1040.0, 680.0])
            .with_title("Project R Launcher — Start Here, Offline Play, Console Bridge"),
        ..Default::default()
    };

    if let Err(err) = eframe::run_native(
        "Project R Launcher",
        native_options,
        Box::new(|cc| Ok(Box::new(ProjectRLauncherApp::new(cc.egui_ctx.clone())))),
    ) {
        eprintln!("Failed starting Project R Launcher UI: {err}");
        std::process::exit(1);
    }
}
