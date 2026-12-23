//! `ProjectR-Shield` command line tool.
//!
//! Subcommands:
//!   verify-config [path]
//!   gen-ca <out-dir>
//!   plan <target> [--lan-ip IP]
//!   hosts [--lan-ip IP]
//!   doctor [--config ProjectR.toml] [--packs-dir version-packs] [--cert-dir DIR] [--backend 127.0.0.1:3551] [--no-port-probe] [--json]
//!   bridge [--backend 127.0.0.1:3551] [--lan-ip IP] [--dns-port 53] [--http-port 80] [--https-port 443] [--cert-dir DIR]

use project_r_shield::doctor::{run_doctor, DoctorOptions};
use project_r_shield::platform_bridge::{
    build_connection_plan, hosts_file_lines, start_bridge, CertAuthority, ROOT_CA_FILE,
};
use std::net::{IpAddr, SocketAddr};

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("help");
    match command {
        "verify-config" => {
            let path = args
                .get(1)
                .cloned()
                .unwrap_or_else(|| "projectr_anticheat.toml".to_string());
            let cfg = project_r_shield::anticheat::AnticheatConfig::load_or_default(
                std::path::Path::new(&path),
            );
            println!(
                "ProjectR-Shield config OK: enabled={} ({}), {} linux libs, {} macOS/CrossOver libs, {} VM libs, {} blocked names, kick={} ban={}",
                cfg.effective_enabled(),
                if cfg.enabled { "config on" } else { "config off" },
                cfg.exemptions.linux_libs.len(),
                cfg.exemptions.macos_libs.len(),
                cfg.exemptions.vm_libs.len(),
                cfg.exemptions.blocked_names.len(),
                cfg.scoring.kick_threshold,
                cfg.scoring.ban_threshold
            );
        }
        "gen-ca" => {
            let dir = args.get(1).cloned().unwrap_or_else(|| ".".to_string());
            match CertAuthority::load_or_create(&dir) {
                Ok(ca) => {
                    let path = std::path::Path::new(&dir).join(ROOT_CA_FILE);
                    println!("{}", path.display());
                    let _ = ca;
                }
                Err(err) => {
                    eprintln!("gen-ca failed: {err}");
                    std::process::exit(1);
                }
            }
        }
        "plan" => {
            let target = args.get(1).map(String::as_str).unwrap_or("windows_pc");
            let lan_ip = arg_value(&args, "--lan-ip").unwrap_or_else(|| "127.0.0.1".to_string());
            let backend = arg_value(&args, "--backend-host").unwrap_or_else(|| lan_ip.clone());
            match build_connection_plan(target, &backend, 3551, 3552, 3553, 7777, &lan_ip) {
                Ok(plan) => println!(
                    "{}",
                    serde_json::to_string_pretty(&plan).unwrap_or_default()
                ),
                Err(err) => {
                    eprintln!("{err}");
                    std::process::exit(1);
                }
            }
        }
        "hosts" => {
            let lan_ip = arg_value(&args, "--lan-ip").unwrap_or_else(|| "127.0.0.1".to_string());
            for line in hosts_file_lines(&lan_ip) {
                println!("{line}");
            }
        }
        "versions" => {
            let dir = arg_value(&args, "--dir")
                .map(std::path::PathBuf::from)
                .or_else(project_r_shared::version_packs::default_version_packs_dir);
            let version = arg_value(&args, "--version").unwrap_or_else(|| "44.10".to_string());
            let catalog =
                project_r_shared::version_packs::versions_catalog(dir.as_deref(), &version);
            println!(
                "{}",
                serde_json::to_string_pretty(&catalog).unwrap_or_default()
            );
        }
        "export-version-packs" => {
            let dir = args
                .get(1)
                .cloned()
                .unwrap_or_else(|| "version-packs".to_string());
            if let Err(err) = std::fs::create_dir_all(&dir) {
                eprintln!("cannot create {dir}: {err}");
                std::process::exit(1);
            }
            let packs = project_r_shared::version_packs::builtin_version_packs();
            for pack in &packs {
                let path = std::path::Path::new(&dir).join(format!("{}.json", pack.version));
                let body = serde_json::to_string_pretty(pack).unwrap_or_default() + "\n";
                if let Err(err) = std::fs::write(&path, body) {
                    eprintln!("cannot write {}: {err}", path.display());
                    std::process::exit(1);
                }
            }
            println!("Wrote {} built-in version packs to {dir}", packs.len());
            match project_r_shared::version_packs::write_pack_index(std::path::Path::new(&dir)) {
                Ok(count) => println!("Wrote index.json with {count} packs for auto-sync clients"),
                Err(err) => {
                    eprintln!("cannot write index.json: {err}");
                    std::process::exit(1);
                }
            }
        }
        "auto-pack" => {
            let version = match args.get(1) {
                Some(v) if !v.starts_with("--") => v.clone(),
                _ => {
                    eprintln!("Usage: ProjectR-Shield auto-pack <version> [--dir DIR]");
                    std::process::exit(1);
                }
            };
            let pack = match project_r_shared::version_packs::synth_version_pack(&version) {
                Some(p) => p,
                None => {
                    eprintln!("'{version}' is not a build version (try 45.00 or OT12)");
                    std::process::exit(1);
                }
            };
            let dir = arg_value(&args, "--dir")
                .map(std::path::PathBuf::from)
                .or_else(project_r_shared::version_packs::default_version_packs_dir)
                .unwrap_or_else(project_r_shared::version_packs::auto_packs_dir);
            if let Err(err) = std::fs::create_dir_all(&dir) {
                eprintln!("cannot create {}: {err}", dir.display());
                std::process::exit(1);
            }
            let path = dir.join(format!("{}.json", pack.version));
            let body = serde_json::to_string_pretty(&pack).unwrap_or_default() + "\n";
            if let Err(err) = std::fs::write(&path, body) {
                eprintln!("cannot write {}: {err}", path.display());
                std::process::exit(1);
            }
            println!("Wrote auto pack {} to {}", pack.version, path.display());
            println!("Label: {}", pack.label);
            println!(
                "Engine: {} | default playlist: {}",
                pack.engine_label, pack.default_playlist
            );
            println!("Note: auto pack, not tested on real hardware.");
        }
        "sync-packs" => {
            let url = arg_value(&args, "--url")
                .unwrap_or_else(project_r_shared::version_packs::default_pack_feed_url);
            let dir = arg_value(&args, "--dir")
                .map(std::path::PathBuf::from)
                .or_else(project_r_shared::version_packs::default_version_packs_dir)
                .unwrap_or_else(project_r_shared::version_packs::auto_packs_dir);
            match project_r_shared::version_packs::sync_packs_from_feed_url(&url, &dir) {
                Ok(report) => {
                    println!("Pack feed: {url}");
                    println!("Target: {}", dir.display());
                    println!("Feed packs: {}", report.feed_pack_count);
                    if report.added.is_empty() {
                        println!("New packs: none");
                    } else {
                        println!("New packs: {}", report.added.join(", "));
                    }
                    println!("Already present (kept): {}", report.skipped_existing);
                    if !report.feed_errors.is_empty() {
                        eprintln!("Skipped feed errors: {}", report.feed_errors.join("; "));
                    }
                }
                Err(err) => {
                    eprintln!("Pack sync failed: {err}");
                    std::process::exit(1);
                }
            }
        }
        "doctor" => {
            let opts = DoctorOptions {
                config_path: arg_value(&args, "--config")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| std::path::PathBuf::from("ProjectR.toml")),
                packs_dir: arg_value(&args, "--packs-dir").map(std::path::PathBuf::from),
                cert_dir: arg_value(&args, "--cert-dir")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| std::path::PathBuf::from("./ProjectR_Data/bridge")),
                backend_addr: arg_value(&args, "--backend")
                    .and_then(|v| v.parse::<SocketAddr>().ok()),
                probe_ports: !args.iter().any(|a| a == "--no-port-probe"),
                auto_packs: !args.iter().any(|a| a == "--no-auto-packs")
                    && project_r_shared::version_packs::auto_packs_enabled(),
            };
            let report = run_doctor(&opts);
            if args.iter().any(|a| a == "--json") {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                );
            } else {
                for check in &report.checks {
                    let tag = match check.status.as_str() {
                        "pass" => "PASS",
                        "warn" => "WARN",
                        _ => "FAIL",
                    };
                    println!("[{tag}] {}: {}", check.id, check.detail);
                }
                println!(
                    "ProjectR doctor: {} passed, {} warnings, {} failed",
                    report.passes, report.warnings, report.failures
                );
            }
            if !report.ok() {
                std::process::exit(1);
            }
        }
        "bridge" => {
            let backend: SocketAddr = arg_value(&args, "--backend")
                .unwrap_or_else(|| "127.0.0.1:3551".to_string())
                .parse()
                .expect("--backend must be host:port");
            let lan_ip: IpAddr = arg_value(&args, "--lan-ip")
                .unwrap_or_else(|| "127.0.0.1".to_string())
                .parse()
                .expect("--lan-ip must be an IP address");
            let dns_port: u16 = arg_value(&args, "--dns-port")
                .and_then(|v| v.parse().ok())
                .unwrap_or(53);
            let http_port: u16 = arg_value(&args, "--http-port")
                .and_then(|v| v.parse().ok())
                .unwrap_or(80);
            let https_port: u16 = arg_value(&args, "--https-port")
                .and_then(|v| v.parse().ok())
                .unwrap_or(443);
            let cert_dir = arg_value(&args, "--cert-dir")
                .unwrap_or_else(|| "./ProjectR_Data/bridge".to_string());
            let bind: IpAddr = arg_value(&args, "--bind")
                .unwrap_or_else(|| "0.0.0.0".to_string())
                .parse()
                .unwrap_or(IpAddr::from([0, 0, 0, 0]));
            let upstream: SocketAddr = arg_value(&args, "--upstream-dns")
                .unwrap_or_else(|| "1.1.1.1:53".to_string())
                .parse()
                .expect("--upstream-dns must be host:port");
            let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
            rt.block_on(async move {
                match start_bridge(
                    lan_ip,
                    SocketAddr::new(bind, dns_port),
                    SocketAddr::new(bind, http_port),
                    SocketAddr::new(bind, https_port),
                    backend,
                    upstream,
                    &cert_dir,
                )
                .await
                {
                    Ok(handles) => {
                        println!(
                            "ProjectR bridge active: DNS {}:{} -> {}, HTTP {}:{}, HTTPS {}:{} -> {} (Root CA in {})",
                            bind, dns_port, lan_ip, bind, http_port, bind, https_port, backend, cert_dir
                        );
                        for task in handles.tasks {
                            let _ = task.await;
                        }
                    }
                    Err(err) => {
                        eprintln!("bridge failed: {err}");
                        std::process::exit(1);
                    }
                }
            });
        }
        _ => {
            println!(
                "ProjectR-Shield\n  verify-config [path]\n  gen-ca <out-dir>\n  plan <target> [--lan-ip IP]\n  hosts [--lan-ip IP]\n  versions [--dir version-packs] [--version 44.10]\n  export-version-packs <dir>\n  auto-pack <version> [--dir DIR]\n  sync-packs [--url URL] [--dir DIR]\n  doctor [--config ProjectR.toml] [--packs-dir version-packs] [--cert-dir DIR] [--backend 127.0.0.1:3551] [--no-port-probe] [--no-auto-packs] [--json]\n  bridge [--backend 127.0.0.1:3551] [--lan-ip IP] [--dns-port 53] [--http-port 80] [--https-port 443] [--cert-dir DIR]"
            );
        }
    }
}
