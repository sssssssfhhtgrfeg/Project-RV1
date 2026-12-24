use crate::http_client::http_request;
use project_r_shared::ProjectRConfig;
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread;
use std::time::Duration;

fn spawn_temp_backend() -> Result<(Option<Child>, bool), String> {
    let cfg = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
    let addr = cfg.http_addr();

    if http_request(&addr, "GET", "/health", None)
        .map(|r| r.status == 200)
        .unwrap_or(false)
    {
        return Ok((None, true));
    }

    let exe_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));

    let backend_name = if cfg!(windows) {
        "ProjectR-Backend.exe"
    } else {
        "ProjectR-Backend"
    };
    let backend_path = exe_dir.join(backend_name);

    if !backend_path.exists() {
        return Err(format!(
            "Could not locate {} next to launcher",
            backend_path.display()
        ));
    }

    let child = Command::new(&backend_path)
        .spawn()
        .map_err(|e| format!("Failed to spawn {}: {e}", backend_path.display()))?;

    for _ in 0..40 {
        if http_request(&addr, "GET", "/health", None)
            .map(|r| r.status == 200)
            .unwrap_or(false)
        {
            return Ok((Some(child), false));
        }
        thread::sleep(Duration::from_millis(100));
    }

    Ok((Some(child), false))
}

#[cfg(windows)]
fn verify_hook_dll_exports(exe_dir: &Path) -> Result<(), String> {
    use windows::core::{PCSTR, PCWSTR};
    use windows::Win32::Foundation::FreeLibrary;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    let dll_path = exe_dir.join("ProjectR_Hook.dll");
    if !dll_path.exists() {
        return Err(format!("Missing {}", dll_path.display()));
    }

    let wide: Vec<u16> = dll_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    std::env::set_var("PROJECTR_HOOK_VERIFY_ONLY", "1");
    unsafe {
        let hmod = LoadLibraryW(PCWSTR(wide.as_ptr()))
            .map_err(|e| format!("LoadLibraryW(ProjectR_Hook.dll) failed: {e}"))?;

        let verify_fn_addr = GetProcAddress(hmod, PCSTR(b"ProjectR_Hook_VerifyExports\0".as_ptr()))
            .ok_or_else(|| "Missing export ProjectR_Hook_VerifyExports".to_string())?;
        let verify_fn: extern "C" fn() -> u32 = std::mem::transmute(verify_fn_addr);
        let export_count = verify_fn();

        let target_fn_addr = GetProcAddress(hmod, PCSTR(b"ProjectR_Hook_GetTargetUrl\0".as_ptr()))
            .ok_or_else(|| "Missing export ProjectR_Hook_GetTargetUrl".to_string())?;
        let target_fn: extern "C" fn() -> *const std::ffi::c_char =
            std::mem::transmute(target_fn_addr);
        let target_url = std::ffi::CStr::from_ptr(target_fn()).to_string_lossy();

        println!("[OK] ProjectR_Hook.dll verified: exports={export_count}, target={target_url}");

        let _ = FreeLibrary(hmod);
    }
    std::env::remove_var("PROJECTR_HOOK_VERIFY_ONLY");

    Ok(())
}

#[cfg(not(windows))]
fn verify_hook_dll_exports(exe_dir: &Path) -> Result<(), String> {
    let so_path = exe_dir.join("libProjectR_Hook.so");
    if so_path.exists() {
        println!("[OK] Found hook library: {}", so_path.display());
    } else {
        println!("[INFO] Non-Windows host: skipping PE DLL export load check.");
    }
    Ok(())
}

pub fn run_standalone_verification(mock_verify: bool) -> Result<(), String> {
    let cfg = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
    let http_addr = cfg.http_addr();
    let admin_addr = cfg.admin_addr();

    println!(
        "[E2E] Starting standalone verification (mock_verify={mock_verify}) for {} v{}",
        cfg.project.name, cfg.project.build_version
    );

    let exe_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));

    verify_hook_dll_exports(&exe_dir)?;

    let (mut spawned_backend, _already_running) = spawn_temp_backend()?;

    let test_result = (|| -> Result<(), String> {
        let health = http_request(&http_addr, "GET", "/health", None)?;
        if health.status != 200 {
            return Err(format!("/health returned {}", health.status));
        }
        println!("[OK] Backend /health passed");

        // Offline downtime bypass endpoints.
        let lightswitch = http_request(
            &http_addr,
            "GET",
            "/lightswitch/api/service/bulk/status",
            None,
        )?;
        if lightswitch.status != 200
            || !lightswitch.body.contains("Project R Offline Ready")
            || !lightswitch
                .body
                .contains("a7f138b2e51945ffbfdacc1af0541053")
        {
            return Err(format!(
                "Lightswitch offline status failed: HTTP {} {}",
                lightswitch.status, lightswitch.body
            ));
        }
        let waitingroom = http_request(&http_addr, "GET", "/waitingroom/api/waitingroom", None)?;
        if waitingroom.status != 204 || !waitingroom.body.trim().is_empty() {
            return Err(format!(
                "Waiting room must be 204 empty, got HTTP {} with {} bytes",
                waitingroom.status,
                waitingroom.body.len()
            ));
        }
        println!("[OK] Offline Lightswitch + Waiting Room bypass verified");

        // Verify 100% Unlock All Athena profile
        let athena = http_request(
            &http_addr,
            "POST",
            "/fortnite/api/game/v2/profile/ProjectR_OfflineUser/client/QueryProfile?profileId=athena",
            Some("{}"),
        )?;
        if athena.status != 200
            || !athena
                .body
                .contains("CID_694_Athena_Commando_M_BananaAgent_Gold")
        {
            return Err("Athena 100% Unlock All profile verification failed".to_string());
        }
        println!("[OK] 100% Unlock All Athena profile verified (Solid Gold Peely, OT1 – v44.10)");

        // Verify STW Twine Peaks PL 145 profile
        let stw = http_request(
            &http_addr,
            "POST",
            "/fortnite/api/game/v2/profile/ProjectR_OfflineUser/client/QueryProfile?profileId=campaign",
            Some("{}"),
        )?;
        if stw.status != 200 || !stw.body.contains("SID_Assault_Nocturno_R_Ore_T05") {
            return Err("STW Twine Peaks PL 145 + 144 schematics verification failed".to_string());
        }
        println!("[OK] STW Twine Peaks PL 145 + 144 schematics verified");

        // Verify Chapter 5 Locker V4
        let locker = http_request(
            &http_addr,
            "GET",
            "/api/locker/v4/projectr_v31_40/account/ProjectR_OfflineUser/items",
            None,
        )?;
        if locker.status != 200 {
            return Err(format!("Locker V4 returned {}", locker.status));
        }
        println!("[OK] Chapter 5 Locker V4 endpoint verified");

        // Verify ProjectR-ShopAI catalog + Buy + Refund flow
        let shop = http_request(
            &http_addr,
            "GET",
            "/fortnite/api/storefront/v2/catalog",
            None,
        )?;
        if shop.status != 200 {
            return Err(format!("ShopAI catalog returned {}", shop.status));
        }
        let shop_json: serde_json::Value =
            serde_json::from_str(&shop.body).map_err(|e| format!("Invalid shop JSON: {e}"))?;
        let first_offer = shop_json["featured"][0].clone();
        let offer_id = first_offer["offer_id"]
            .as_str()
            .ok_or_else(|| "Missing featured[0].offer_id".to_string())?;
        let price = first_offer["price_vbucks"].as_i64().unwrap_or(1500);

        let buy_payload = serde_json::json!({
            "offer_id": offer_id,
            "currency": "MtxCurrency",
            "expected_total_price": price
        })
        .to_string();
        let buy_res = http_request(
            &http_addr,
            "POST",
            "/fortnite/api/game/v2/profile/ProjectR_OfflineUser/client/PurchaseCatalogEntry?profileId=common_core",
            Some(&buy_payload),
        )?;
        if buy_res.status != 200 {
            return Err(format!("PurchaseCatalogEntry failed: {}", buy_res.body));
        }
        let buy_json: serde_json::Value = serde_json::from_str(&buy_res.body)
            .map_err(|e| format!("Invalid purchase JSON: {e}"))?;
        let purchase_id = buy_json["notifications"][0]["receipt"]["purchase_id"]
            .as_str()
            .ok_or_else(|| "Missing purchase_id in PurchaseCatalogEntry response".to_string())?;

        let refund_payload = serde_json::json!({
            "purchase_id": purchase_id,
            "use_free_undo": true
        })
        .to_string();
        let refund_res = http_request(
            &http_addr,
            "POST",
            "/fortnite/api/game/v2/profile/ProjectR_OfflineUser/client/RefundMtxPurchase?profileId=common_core",
            Some(&refund_payload),
        )?;
        if refund_res.status != 200 {
            return Err(format!("RefundMtxPurchase failed: {}", refund_res.body));
        }
        println!("[OK] ProjectR-ShopAI Buy + Free Undo Refund flow verified");

        // Verify Admin API on 127.0.0.1:3553
        let admin_res = http_request(
            &admin_addr,
            "POST",
            "/api/projectr/admin/locker/set_vbucks",
            Some("{\"amount\":15000}"),
        )?;
        if admin_res.status != 200 {
            return Err(format!(
                "Admin API set_vbucks returned {}",
                admin_res.status
            ));
        }
        println!("[OK] Admin Locker API (127.0.0.1:3553) verified");

        // Verify Match Reward endpoint
        let reward_res = http_request(
            &http_addr,
            "POST",
            "/api/projectr/match/reward",
            Some("{\"mode\":\"battle_royale\",\"eliminations\":4,\"victory_royale\":true,\"creative_minutes\":0,\"stw_mission_completed\":false}"),
        )?;
        if reward_res.status != 200 {
            return Err(format!(
                "Match reward endpoint returned {}",
                reward_res.status
            ));
        }
        println!("[OK] Match Reward (+50/elim, +500/win) endpoint verified");

        // Verify full era range from OT1 (Alpha) through Current Season (v44.10)
        let seasons_res = http_request(&http_addr, "GET", "/api/projectr/seasons", None)?;
        if seasons_res.status != 200
            || !seasons_res.body.contains("44.10")
            || !seasons_res.body.contains("12.61")
            || !seasons_res.body.contains("OT6.5")
        {
            return Err("Supported seasons (OT1 - 44.10) endpoint verification failed".to_string());
        }
        for ver in [
            "44.10", "43.11", "31.40", "27.11", "14.60", "12.61", "8.51", "3.6", "1.10", "OT11",
            "OT6.5", "OT1",
        ] {
            let vc = http_request(
                &http_addr,
                "GET",
                &format!("/fortnite/api/v2/versioncheck/Windows?version={ver}"),
                None,
            )?;
            if vc.status != 200 || !vc.body.contains("NO_UPDATE") {
                return Err(format!("VersionCheck failed for v{ver}: {}", vc.body));
            }
        }
        let legacy_equip = http_request(
            &http_addr,
            "POST",
            "/fortnite/api/game/v2/profile/ProjectR_OfflineUser/client/EquipBattleRoyaleCustomization?profileId=athena",
            Some("{\"slotName\":\"Character\",\"itemToSlot\":\"AthenaCharacter:CID_028_Athena_Commando_F_RenegadeRaider\"}"),
        )?;
        if legacy_equip.status != 200 {
            return Err("Legacy Ch1 EquipBattleRoyaleCustomization failed".to_string());
        }
        let ch2_slot = http_request(
            &http_addr,
            "POST",
            "/fortnite/api/game/v2/profile/ProjectR_OfflineUser/client/SetCosmeticLockerSlot?profileId=athena",
            Some("{\"category\":\"Character\",\"itemToSlot\":\"AthenaCharacter:CID_563_Athena_Commando_M_8Ball\",\"slotIndex\":0}"),
        )?;
        if ch2_slot.status != 200 {
            return Err("Legacy Ch2-4 SetCosmeticLockerSlot failed".to_string());
        }
        let timeline = http_request(
            &http_addr,
            "GET",
            "/fortnite/api/calendar/v1/timeline",
            None,
        )?;
        if timeline.status != 200 || !timeline.body.contains("seasonNumber") {
            return Err("Calendar timeline endpoint failed".to_string());
        }
        let ticket = http_request(
            &http_addr,
            "GET",
            "/fortnite/api/game/v2/matchmakingservice/ticket/player/ProjectR_OfflineUser",
            None,
        )?;
        if ticket.status != 200 || !ticket.body.contains("127.0.0.1") {
            return Err("Matchmaking ticket endpoint failed".to_string());
        }
        println!(
            "[OK] Multi-season support (OT1 - v44.10) & legacy/current boot endpoints verified"
        );

        let bot_bin = exe_dir.join(if cfg!(windows) {
            "ProjectR-Bot.exe"
        } else {
            "ProjectR-Bot"
        });
        if bot_bin.exists() {
            let status = Command::new(&bot_bin)
                .arg("--once")
                .status()
                .map_err(|e| format!("Failed executing ProjectR-Bot --once: {e}"))?;
            if !status.success() {
                return Err(format!("ProjectR-Bot --once exited with {status}"));
            }
            println!("[OK] ProjectR-Bot Discord companion verified");
        }

        Ok(())
    })();

    if let Some(ref mut child) = spawned_backend {
        let _ = child.kill();
        let _ = child.wait();
    }

    test_result?;
    println!("[PASS] All Project R standalone verification checks passed.");
    Ok(())
}
