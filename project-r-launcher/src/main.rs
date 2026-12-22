mod http_client;
mod setup;
mod verify;

use eframe::egui;
use http_client::http_request;
use project_r_shared::{ProgressionMode, ProjectRConfig};
use setup::{launch_offline_session, prepare_v31_build_folder, PlaylistOption};
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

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
    selected_playlist: PlaylistOption,
    bot_count: u32,
    progression_mode: ProgressionMode,
    peely_percent: u32,
    scratched_8ball_percent: u32,
    vbucks_input: String,
    grant_template_input: String,
    pak_source_input: String,
    admin_secret_input: String,
    status_log: String,
    shop_catalog_preview: String,
    shield_status_preview: String,
    backend_child: Option<Child>,
}

impl ProjectRLauncherApp {
    fn new() -> Self {
        let config = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
        Self {
            progression_mode: config.project.progression_mode,
            config,
            active_tab: LauncherTab::PlaySetup,
            build_folder: r"C:\Games\Fortnite_31.40".to_string(),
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
            status_log: "Ready. Strictly bound to 127.0.0.1 (HTTP 3551, XMPP 3552, Admin 3553, GS UDP 7777)."
                .to_string(),
            shop_catalog_preview: "Click 'Refresh ShopAI Rotation' to inspect today's 24h catalog."
                .to_string(),
            shield_status_preview: "Click 'Query Shield Integrity' to inspect ProjectR-Shield."
                .to_string(),
            backend_child: None,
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
        egui::TopBottomPanel::top("projectr_header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Project R — Chapter 5 Season 4 (v31.40)");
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
                ui.heading("1-Click Setup & Play");
                ui.horizontal(|ui| {
                    ui.label("v31.40 Build Folder:");
                    ui.text_edit_singleline(&mut self.build_folder);
                    if ui.button("Prepare & Clone Client").clicked() {
                        match prepare_v31_build_folder(Path::new(&self.build_folder)) {
                            Ok(msg) => self.status_log = msg,
                            Err(err) => self.status_log = err,
                        }
                    }
                });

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
                });

                ui.add_space(8.0);
                ui.add(egui::Slider::new(&mut self.bot_count, 0..=99).text("AI Bot Fill (0-99)"));

                ui.add_space(12.0);
                if ui.button("Play Offline Session").clicked() {
                    match launch_offline_session(
                        Path::new(&self.build_folder),
                        self.selected_playlist,
                        self.bot_count,
                        &self.config,
                    ) {
                        Ok((child, msg)) => {
                            if child.is_some() {
                                self.backend_child = child;
                            }
                            self.status_log = msg;
                        }
                        Err(err) => self.status_log = err,
                    }
                }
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
        if let Some(ref mut child) = self.backend_child {
            let _ = child.kill();
            let _ = child.wait();
        }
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
            .with_title("Project R Launcher — Chapter 5 Season 4 (v31.40)"),
        ..Default::default()
    };

    if let Err(err) = eframe::run_native(
        "Project R Launcher",
        native_options,
        Box::new(|_cc| Ok(Box::new(ProjectRLauncherApp::new()))),
    ) {
        eprintln!("Failed starting Project R Launcher UI: {err}");
        std::process::exit(1);
    }
}
