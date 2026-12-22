mod http_client;
mod setup;
mod verify;

use eframe::egui;
use http_client::{http_request, http_request_with_timeout};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LauncherTab {
    PlaySetup,
    AdminLocker,
    ShopAiStudio,
    BackportStudio,
    SecurityShield,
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
}

impl ProjectRLauncherApp {
    fn new(ctx: egui::Context) -> Self {
        let config = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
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
            ios_ipa_path: "ProjectR-3.5.ipa".to_string(),
            config,
            active_tab: LauncherTab::PlaySetup,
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
            status_log: "Ready. Select Desktop, Gaming Laptop, Handheld, Linux Desktop, Mac (M1–M6+), Xbox Dev Mode, PS5, or iOS."
                .to_string(),
            shop_catalog_preview: "Click 'Refresh ShopAI Rotation' to inspect today's 24h catalog."
                .to_string(),
            shield_status_preview: "Click 'Query Shield Integrity' to inspect ProjectR-Shield."
                .to_string(),
            backend_child: None,
            bot_child: None,
            client_child: None,
            remote_rx,
        }
    }

    fn stop_session(&mut self) {
        for child_opt in [&mut self.client_child, &mut self.bot_child, &mut self.backend_child] {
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
        self.config.platform.target_device = self.target_device;
        self.config.platform.lan_host_ip = self.lan_host_ip.clone();
        self.config.platform.lan_bridge_enabled = self.target_device.requires_lan_bridge();
        let body = format!("{{\"build_version\":\"{}\"}}", self.target_version);
        self.post_admin("/api/projectr/admin/season", &body);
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
                    "playlist_id": self.selected_playlist.playlist_id(),
                    "bot_count": self.bot_count,
                    "inject_gameserver": self.inject_gameserver,
                    "target_device": self.target_device,
                    "lan_host_ip": self.lan_host_ip,
                    "session_active": true
                })
                .to_string();
                let addr = self.config.admin_addr();
                let _ = http_request(&addr, "POST", "/api/projectr/launcher/remote", Some(&remote_sync));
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
                if let Some(found) = PlaylistOption::all().iter().copied().find(|p| p.playlist_id() == pl) {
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
                    let _ = http_request(&addr, "POST", "/api/projectr/launcher/remote", Some("{\"action\":\"clear\"}"));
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

    fn post_admin(&mut self, path: &str, body: &str) {
        let addr = self.config.admin_addr();
        match http_request(&addr, "POST", path, Some(body)) {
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
        egui::TopBottomPanel::top("projectr_header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Project R — OT1 (Alpha) to Current Season (v44.10)");
                ui.separator();
                ui.selectable_value(&mut self.active_tab, LauncherTab::PlaySetup, "Play & Setup");
                ui.selectable_value(&mut self.active_tab, LauncherTab::AdminLocker, "Admin Locker");
                ui.selectable_value(&mut self.active_tab, LauncherTab::ShopAiStudio, "ProjectR-ShopAI");
                ui.selectable_value(&mut self.active_tab, LauncherTab::BackportStudio, "Backport Studio");
                ui.selectable_value(&mut self.active_tab, LauncherTab::SecurityShield, "Security (Shield)");
            });
        });

        egui::TopBottomPanel::bottom("projectr_status").show(ctx, |ui| {
            ui.label(format!("Status: {}", self.status_log));
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            LauncherTab::PlaySetup => {
                ui.heading("1-Click Setup & Play (OT1 – v44.10)");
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
                    if ui.button("Force 24h AI Rotation").clicked() {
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

            LauncherTab::SecurityShield => {
                ui.heading("ProjectR-Shield Security");
                ui.label("Loopback Isolation: 127.0.0.1 (3551 HTTP, 3552 XMPP, 3553 Admin, 7777 GS UDP @ 60Hz)");
                ui.horizontal(|ui| {
                    ui.label("Admin Secret Whitelist:");
                    ui.add(egui::TextEdit::singleline(&mut self.admin_secret_input).password(true));
                    if ui.button("Apply Secret").clicked() {
                        if self.admin_secret_input == "projectr_v31_40_admin_secret" {
                            self.post_admin(
                                "/api/projectr/shield/telemetry",
                                "{\"event_id\":\"\",\"timestamp\":\"2026-01-01T00:00:00Z\",\"process_name\":\"ProjectR-Launcher.exe\",\"loopback_verified\":true,\"hook_integrity_ok\":true,\"gameserver_tick_rate\":60,\"status\":\"nominal\",\"message\":\"Admin secret whitelisted via launcher\"}",
                            );
                        } else {
                            self.status_log = "Invalid Admin Secret.".to_string();
                        }
                    }
                });
                if ui.button("Query Shield Integrity").clicked() {
                    let addr = self.config.admin_addr();
                    match http_request(&addr, "GET", "/api/projectr/shield/status", None) {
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

fn main() {
    let args: Vec<String> = env::args().collect();
    let is_e2e = args.iter().any(|a| a == "--e2e-test");
    let is_mock_verify = args.iter().any(|a| a == "--mock-verify");

    if is_e2e || is_mock_verify {
        if let Err(err) = verify::run_standalone_verification(is_mock_verify) {
            eprintln!("[FAIL] {err}");
            std::process::exit(1);
        }
        return;
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 640.0])
            .with_title("Project R Launcher — OT1 to Current Season (v44.10)"),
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
