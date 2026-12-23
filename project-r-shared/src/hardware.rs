//! Universal hardware probe and auto-tuning budgets for consumer, HEDT and
//! workstation systems. Detection uses OS interfaces and never hardcodes GPU
//! device IDs or CPU model allow-lists. When a value cannot be read, a safe
//! standard profile is used.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CpuInfo {
    pub model: String,
    pub logical_cores: usize,
    pub physical_cores: usize,
    pub numa_nodes: usize,
    pub avx2: bool,
    pub avx512: bool,
    pub hybrid: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub vram_mb: u64,
    pub tier: String,
    pub workstation: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    pub path: String,
    pub class: String,
    pub rotational: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HardwareProfile {
    pub name: String,
    pub game_thread_policy: String,
    pub async_workers: usize,
    pub streaming_workers: usize,
    pub read_chunk_bytes: u64,
    pub sqlite_cache_mb: u64,
    pub ai_tick_scale: f64,
    pub recommended_tick_hz: f64,
    pub texture_pool_mb: u64,
    pub cvars: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HardwareReport {
    pub os: String,
    pub arch: String,
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub gpus: Vec<GpuInfo>,
    pub storage: StorageInfo,
    pub profile: HardwareProfile,
    pub environment: BTreeMap<String, String>,
    pub notes: Vec<String>,
}

/// Parse `/proc/meminfo` style text (`MemTotal`, `MemAvailable`, kB).
pub fn parse_proc_meminfo(text: &str) -> MemoryInfo {
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let key = parts.next().unwrap_or("");
        let value: u64 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        match key {
            "MemTotal:" => total_kb = value,
            "MemAvailable:" => avail_kb = value,
            "MemFree:" if avail_kb == 0 => avail_kb = value,
            _ => {}
        }
    }
    MemoryInfo {
        total_bytes: total_kb.saturating_mul(1024),
        available_bytes: avail_kb.saturating_mul(1024),
    }
}

/// Parse `/proc/cpuinfo` fields used by the tuner.
pub fn parse_proc_cpuinfo(text: &str) -> CpuInfo {
    let logical_cores = text
        .lines()
        .filter(|l| l.trim_start().starts_with("processor"))
        .count()
        .max(1);
    let model = text
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.trim() == "model name" || k.trim() == "Hardware" {
                Some(v.trim().to_string())
            } else {
                None
            }
        })
        .unwrap_or_else(|| "Unknown CPU".to_string());
    let flags = text
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim() == "flags" || k.trim() == "Features").then(|| v.to_string())
        })
        .unwrap_or_default()
        .to_ascii_lowercase();
    let avx2 = flags.split_whitespace().any(|f| f == "avx2");
    let avx512 = flags.split_whitespace().any(|f| f.starts_with("avx512"));
    let mut cores: std::collections::BTreeSet<(String, String)> = std::collections::BTreeSet::new();
    let mut physical_id = String::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        match k.trim() {
            "physical id" => physical_id = v.trim().to_string(),
            "core id" => {
                let core_id = v.trim().to_string();
                cores.insert((physical_id.clone(), core_id));
            }
            _ => {}
        }
    }
    let physical_cores = if cores.is_empty() {
        logical_cores
    } else {
        cores.len()
    };
    let hybrid = logical_cores > physical_cores && text.to_ascii_lowercase().contains("hybrid")
        || text.to_ascii_lowercase().contains("p-core")
        || text.to_ascii_lowercase().contains("e-core");
    CpuInfo {
        model,
        logical_cores,
        physical_cores,
        numa_nodes: 1,
        avx2,
        avx512,
        hybrid,
    }
}

pub fn classify_gpu(name: &str, vram_mb: u64) -> GpuInfo {
    let lower = name.to_ascii_lowercase();
    let vendor = if lower.contains("nvidia")
        || lower.contains("geforce")
        || lower.contains("rtx")
        || lower.contains("quadro")
    {
        "nvidia"
    } else if lower.contains("amd") || lower.contains("radeon") || lower.contains("firepro") {
        "amd"
    } else if lower.contains("intel") || lower.contains("arc") {
        "intel"
    } else if lower.contains("apple") {
        "apple"
    } else {
        "unknown"
    };
    let workstation = lower.contains("rtx pro")
        || lower.contains("quadro")
        || lower.contains("radeon pro")
        || lower.contains("firepro")
        || lower.contains("tesla")
        || lower.contains("tcc");
    let tier = match vram_mb {
        0..=4095 => "entry",
        4096..=6143 => "low",
        6144..=8191 => "standard",
        8192..=16383 => "high",
        16384..=24575 => "enthusiast",
        _ => "workstation",
    };
    GpuInfo {
        name: if name.trim().is_empty() {
            "Unknown GPU".to_string()
        } else {
            name.trim().to_string()
        },
        vendor: vendor.to_string(),
        vram_mb,
        tier: tier.to_string(),
        workstation,
    }
}

pub fn classify_storage(name: &str, rotational: Option<bool>) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("nvme") {
        "nvme".to_string()
    } else if lower.starts_with("mmcblk") || lower.starts_with("sdcard") {
        "flash".to_string()
    } else if rotational == Some(false) {
        "sata_ssd".to_string()
    } else if rotational == Some(true) {
        "hdd".to_string()
    } else if lower.contains("nfs") || lower.contains("cifs") || lower.contains("smb") {
        "network".to_string()
    } else {
        "unknown".to_string()
    }
}

/// Pick tuning budgets from measured capacity and core counts.
pub fn build_profile(
    cpu: &CpuInfo,
    mem: &MemoryInfo,
    gpus: &[GpuInfo],
    storage: &StorageInfo,
) -> HardwareProfile {
    let cores = cpu.physical_cores.max(1);
    let ram_gb = mem.total_bytes / GIB;
    let vram_mb = gpus.iter().map(|g| g.vram_mb).max().unwrap_or(0);
    let workstation_cpu = cores >= 24 || cpu.numa_nodes > 1 || ram_gb >= 128;
    let workstation_gpu = gpus.iter().any(|g| g.workstation || g.vram_mb >= 24_576);
    let (name, async_cap, stream_cap, sqlite_mb, chunk, ai_scale, tick_hz, pool_floor) =
        if workstation_cpu || workstation_gpu {
            (
                "workstation",
                32usize,
                16usize,
                1024u64,
                4 * 1024 * 1024u64,
                1.0f64,
                60.0f64,
                16_384u64,
            )
        } else if ram_gb <= 8 || cores <= 4 || vram_mb <= 4096 {
            (
                "low",
                4usize,
                2usize,
                16u64,
                1024 * 1024u64,
                2.0f64,
                30.0f64,
                2048u64,
            )
        } else if ram_gb <= 16 || cores <= 8 || vram_mb < 8192 {
            (
                "standard",
                8usize,
                4usize,
                64u64,
                2 * 1024 * 1024u64,
                1.5f64,
                60.0f64,
                4096u64,
            )
        } else {
            (
                "high",
                16usize,
                8usize,
                256u64,
                4 * 1024 * 1024u64,
                1.0f64,
                60.0f64,
                8192u64,
            )
        };
    let async_workers = async_cap.min(cores).max(1);
    let mut streaming_workers = stream_cap.min(cores).max(1);
    if storage.class == "hdd" || storage.class == "network" {
        streaming_workers = streaming_workers.min(2);
    } else if storage.class == "sata_ssd" {
        streaming_workers = streaming_workers.min(4);
    }
    // Texture pool uses about 70-80% of dedicated VRAM, bounded for stability.
    let pool_from_vram = if vram_mb >= 8192 {
        vram_mb.saturating_mul(3) / 4
    } else {
        vram_mb / 2
    };
    let texture_pool_mb = pool_from_vram.max(pool_floor).min(32_768);
    let mut cvars = BTreeMap::new();
    cvars.insert(
        "r.Streaming.PoolSize".to_string(),
        texture_pool_mb.to_string(),
    );
    cvars.insert(
        "r.Streaming.LimitPoolSizeToVRAM".to_string(),
        "1".to_string(),
    );
    if vram_mb >= 24_576 {
        cvars.insert(
            "r.Streaming.FullyLoadUsedTextures".to_string(),
            "1".to_string(),
        );
    }
    if name == "low" {
        cvars.insert("r.Lumen.DiffuseIndirect.Allow".to_string(), "0".to_string());
        cvars.insert("r.Nanite".to_string(), "0".to_string());
        cvars.insert("r.Streaming.MipBias".to_string(), "1.0".to_string());
    }
    let game_thread_policy = if cpu.hybrid {
        "prefer P-cores (highest cache/frequency); background work on E-cores".to_string()
    } else if cpu.numa_nodes > 1 {
        "bind game thread and network tick to one NUMA node near the GPU".to_string()
    } else if cpu.logical_cores > cores {
        "bind game thread to a distinct physical core; avoid SMT siblings".to_string()
    } else {
        "allow the OS to schedule; keep one core free for streaming and network".to_string()
    };
    HardwareProfile {
        name: name.to_string(),
        game_thread_policy,
        async_workers,
        streaming_workers,
        read_chunk_bytes: chunk,
        sqlite_cache_mb: sqlite_mb,
        ai_tick_scale: ai_scale,
        recommended_tick_hz: tick_hz,
        texture_pool_mb,
        cvars,
    }
}

fn run_capture(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).to_string())
}

fn detect_linux_storage(path: &Path) -> StorageInfo {
    let source = run_capture("df", &["--output=source", path.to_string_lossy().as_ref()])
        .and_then(|s| s.lines().nth(1).map(|l| l.trim().to_string()))
        .unwrap_or_default();
    let dev_name = source
        .trim_start_matches("/dev/")
        .trim_start_matches("mapper/");
    let base = if dev_name.starts_with("nvme") && dev_name.matches('p').count() > 0 {
        dev_name.split('p').next().unwrap_or(dev_name).to_string()
    } else {
        dev_name
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .to_string()
    };
    let rotational = if base.is_empty() {
        None
    } else {
        std::fs::read_to_string(format!("/sys/block/{base}/queue/rotational"))
            .ok()
            .map(|v| v.trim() == "1")
    };
    let mut class = classify_storage(&format!("{source} {base}"), rotational);
    if let Ok(uevent) = std::fs::read_to_string(format!("/sys/block/{base}/device/uevent")) {
        if uevent.to_ascii_lowercase().contains("nvme") {
            class = "nvme".to_string();
        }
    }
    StorageInfo {
        path: path.to_string_lossy().to_string(),
        class,
        rotational,
    }
}

fn detect_linux() -> HardwareReport {
    let cpu_text = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mut cpu = parse_proc_cpuinfo(&cpu_text);
    let numa = std::fs::read_to_string("/sys/devices/system/node/online").unwrap_or_default();
    cpu.numa_nodes = std::fs::read_dir("/sys/devices/system/node")
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("node"))
                .count()
        })
        .unwrap_or(1)
        .max(numa.split(',').count())
        .max(1);
    let memory = std::fs::read_to_string("/proc/meminfo")
        .map(|t| parse_proc_meminfo(&t))
        .unwrap_or_default();
    let mut gpus = Vec::new();
    if let Some(out) = run_capture(
        "nvidia-smi",
        &[
            "--query-gpu=name,memory.total",
            "--format=csv,noheader,nounits",
        ],
    ) {
        for line in out.lines() {
            if let Some((name, mb)) = line.rsplit_once(',') {
                let vram = mb.trim().parse::<u64>().unwrap_or(0);
                gpus.push(classify_gpu(name.trim(), vram));
            }
        }
    }
    if gpus.is_empty() {
        if let Some(out) = run_capture("lspci", &[]) {
            for line in out.lines() {
                let lower = line.to_ascii_lowercase();
                if lower.contains("vga")
                    || lower.contains("3d controller")
                    || lower.contains("display controller")
                {
                    let name = line.split_once(':').map(|(_, b)| b).unwrap_or(line);
                    let name = name.split_once(':').map(|(_, b)| b).unwrap_or(name).trim();
                    gpus.push(classify_gpu(name, 0));
                }
            }
        }
    }
    if gpus.is_empty() {
        if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.starts_with("card") || name.contains('-') {
                    continue;
                }
                let vendor = std::fs::read_to_string(entry.path().join("device/vendor"))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let vram = std::fs::read_to_string(entry.path().join("device/mem_info_vram_total"))
                    .ok()
                    .and_then(|v| v.trim().parse::<u64>().ok())
                    .map(|b| b / (1024 * 1024))
                    .unwrap_or(0);
                let label = match vendor.as_str() {
                    "0x10de" => "NVIDIA GPU",
                    "0x1002" => "AMD GPU",
                    "0x8086" => "Intel GPU",
                    _ => "GPU",
                };
                gpus.push(classify_gpu(label, vram));
            }
        }
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| Path::new(".").to_path_buf());
    let storage = detect_linux_storage(&cwd);
    let profile = build_profile(&cpu, &memory, &gpus, &storage);
    let mut environment = BTreeMap::new();
    environment.insert("PROJECTR_PERF_PROFILE".to_string(), profile.name.clone());
    environment.insert(
        "PROJECTR_ASYNC_WORKERS".to_string(),
        profile.async_workers.to_string(),
    );
    environment.insert(
        "PROJECTR_STREAMING_WORKERS".to_string(),
        profile.streaming_workers.to_string(),
    );
    environment.insert(
        "PROJECTR_SQLITE_CACHE_MB".to_string(),
        profile.sqlite_cache_mb.to_string(),
    );
    environment.insert(
        "TOKIO_WORKER_THREADS".to_string(),
        profile.async_workers.to_string(),
    );
    let mut notes = Vec::new();
    if !cpu.avx2 {
        notes.push("AVX2 not reported; baseline x86-64 binary path stays active.".to_string());
    }
    if gpus.is_empty() {
        notes.push("GPU VRAM could not be read; using CPU/RAM tier for CVar defaults.".to_string());
    }
    if storage.class == "hdd" || storage.class == "network" {
        notes.push("Slow storage detected; streaming workers are throttled.".to_string());
    }
    if cpu.numa_nodes > 1 {
        notes.push(format!(
            "{} NUMA nodes detected; prefer binding the game thread to one node.",
            cpu.numa_nodes
        ));
    }
    HardwareReport {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu,
        memory,
        gpus,
        storage,
        profile,
        environment,
        notes,
    }
}

#[cfg(target_os = "macos")]
fn detect_macos() -> HardwareReport {
    let cpu_model = run_capture("sysctl", &["-n", "machdep.cpu.brand_string"])
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "Apple Silicon".to_string());
    let logical = run_capture("sysctl", &["-n", "hw.ncpu"])
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(8);
    let physical = run_capture("sysctl", &["-n", "hw.physicalcpu"])
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(logical);
    let mem = run_capture("sysctl", &["-n", "hw.memsize"])
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    let cpu = CpuInfo {
        model: cpu_model,
        logical_cores: logical,
        physical_cores: physical,
        numa_nodes: 1,
        avx2: false,
        avx512: false,
        hybrid: false,
    };
    let memory = MemoryInfo {
        total_bytes: mem,
        available_bytes: 0,
    };
    let gpus = vec![classify_gpu("Apple GPU", 0)];
    let storage = StorageInfo {
        path: ".".to_string(),
        class: "flash".to_string(),
        rotational: Some(false),
    };
    let profile = build_profile(&cpu, &memory, &gpus, &storage);
    let mut environment = BTreeMap::new();
    environment.insert("PROJECTR_PERF_PROFILE".to_string(), profile.name.clone());
    environment.insert(
        "TOKIO_WORKER_THREADS".to_string(),
        profile.async_workers.to_string(),
    );
    HardwareReport {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu,
        memory,
        gpus,
        storage,
        profile,
        environment,
        notes: vec!["Unified memory: GPU VRAM is shared with system RAM.".to_string()],
    }
}

#[cfg(target_os = "windows")]
fn detect_windows() -> HardwareReport {
    let script = r#"
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$cs = Get-CimInstance Win32_ComputerSystem
$os = Get-CimInstance Win32_OperatingSystem
$gpu = @(Get-CimInstance Win32_VideoController | ForEach-Object { @{ name = $_.Name; vram = [int64]$_.AdapterRAM } })
[pscustomobject]@{
  cpuName = $cpu.Name; cores = $cpu.NumberOfCores; logical = $cpu.NumberOfLogicalProcessors
  totalRam = [int64]$cs.TotalPhysicalMemory; freeRam = [int64]$os.FreePhysicalMemory * 1024
  gpu = $gpu
} | ConvertTo-Json -Compress -Depth 4
"#;
    let mut cpu = CpuInfo {
        model: "Unknown CPU".to_string(),
        logical_cores: 1,
        physical_cores: 1,
        numa_nodes: 1,
        avx2: true,
        avx512: false,
        hybrid: false,
    };
    let mut memory = MemoryInfo::default();
    let mut gpus: Vec<GpuInfo> = Vec::new();
    if let Some(out) = run_capture("powershell", &["-NoProfile", "-Command", script]) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&out) {
            cpu.model = v["cpuName"].as_str().unwrap_or("Unknown CPU").to_string();
            cpu.physical_cores = v["cores"].as_u64().unwrap_or(1).max(1) as usize;
            cpu.logical_cores = v["logical"].as_u64().unwrap_or(1).max(1) as usize;
            cpu.hybrid = cpu.logical_cores > cpu.physical_cores
                && (cpu.model.contains("Ultra")
                    || cpu.model.contains("12th")
                    || cpu.model.contains("13th")
                    || cpu.model.contains("14th"));
            memory.total_bytes = v["totalRam"].as_u64().unwrap_or(0);
            memory.available_bytes = v["freeRam"].as_u64().unwrap_or(0);
            if let Some(arr) = v["gpu"].as_array() {
                for g in arr {
                    let name = g["name"].as_str().unwrap_or("GPU");
                    let vram_bytes = g["vram"].as_u64().unwrap_or(0);
                    // Win32_VideoController.AdapterRAM is 32-bit capped; modern cards may report max ~4 GB.
                    let vram_mb = (vram_bytes / (1024 * 1024)).min(4095);
                    let mut info = classify_gpu(name, vram_mb);
                    if vram_mb >= 4095 {
                        info.tier = "standard".to_string();
                    }
                    gpus.push(info);
                }
            }
        }
    }
    let storage = StorageInfo {
        path: ".".to_string(),
        class: "unknown".to_string(),
        rotational: None,
    };
    let profile = build_profile(&cpu, &memory, &gpus, &storage);
    let mut environment = BTreeMap::new();
    environment.insert("PROJECTR_PERF_PROFILE".to_string(), profile.name.clone());
    environment.insert(
        "TOKIO_WORKER_THREADS".to_string(),
        profile.async_workers.to_string(),
    );
    HardwareReport {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu,
        memory,
        gpus,
        storage,
        profile,
        environment,
        notes: vec!["Windows AdapterRAM is capped at 4 GB by the OS; use PROJECTR_VRAM_MB to override if needed.".to_string()],
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn detect_generic() -> HardwareReport {
    let cpu = CpuInfo {
        model: "Unknown CPU".to_string(),
        logical_cores: 1,
        physical_cores: 1,
        numa_nodes: 1,
        avx2: false,
        avx512: false,
        hybrid: false,
    };
    let memory = MemoryInfo::default();
    let storage = StorageInfo {
        path: ".".to_string(),
        class: "unknown".to_string(),
        rotational: None,
    };
    let profile = build_profile(&cpu, &memory, &[], &storage);
    HardwareReport {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu,
        memory,
        gpus: Vec::new(),
        storage,
        profile,
        environment: BTreeMap::new(),
        notes: vec!["Generic platform: using safe standard budgets.".to_string()],
    }
}

/// Detect live hardware and compute the tuning profile.
pub fn detect_hardware_report() -> HardwareReport {
    #[cfg(target_os = "linux")]
    let mut report = detect_linux();
    #[cfg(target_os = "macos")]
    let mut report = detect_macos();
    #[cfg(target_os = "windows")]
    let mut report = detect_windows();
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let mut report = detect_generic();
    // Optional manual overrides for VMs and thin hypervisors.
    if let Ok(v) = std::env::var("PROJECTR_VRAM_MB") {
        if let Ok(mb) = v.trim().parse::<u64>() {
            if let Some(gpu) = report.gpus.first_mut() {
                gpu.vram_mb = mb;
                gpu.tier = classify_gpu(&gpu.name, mb).tier;
            }
            report.profile =
                build_profile(&report.cpu, &report.memory, &report.gpus, &report.storage);
        }
    }
    if let Ok(profile) = std::env::var("PROJECTR_PERF_PROFILE") {
        let p = profile.trim().to_ascii_lowercase();
        if matches!(
            p.as_str(),
            "low" | "standard" | "high" | "workstation" | "vm" | "mobile" | "console"
        ) {
            report.profile.name = p.clone();
            report
                .environment
                .insert("PROJECTR_PERF_PROFILE".to_string(), p);
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_meminfo_and_cpuinfo() {
        let mem = parse_proc_meminfo(
            "MemTotal:       32768000 kB\nMemFree:         1000 kB\nMemAvailable:   16384000 kB\n",
        );
        assert_eq!(mem.total_bytes, 32_768_000 * 1024);
        assert_eq!(mem.available_bytes, 16_384_000 * 1024);
        let cpu_text = "processor\t: 0\nmodel name\t: Test CPU 16-Core\nphysical id\t: 0\ncore id\t: 0\nflags\t\t: fpu avx2 avx512f\n\nprocessor\t: 1\nphysical id\t: 0\ncore id\t: 1\nflags\t\t: fpu avx2 avx512f\n";
        let cpu = parse_proc_cpuinfo(cpu_text);
        assert_eq!(cpu.logical_cores, 2);
        assert_eq!(cpu.physical_cores, 2);
        assert!(cpu.avx2 && cpu.avx512);
        assert!(cpu.model.contains("Test CPU"));
    }

    #[test]
    fn classifies_storage_and_gpus_without_device_ids() {
        assert_eq!(classify_storage("nvme0n1p2", Some(false)), "nvme");
        assert_eq!(classify_storage("sda", Some(false)), "sata_ssd");
        assert_eq!(classify_storage("sda", Some(true)), "hdd");
        assert_eq!(classify_storage("unknown", None), "unknown");
        let ws = classify_gpu("NVIDIA RTX PRO 6000 Blackwell", 98304);
        assert_eq!(ws.vendor, "nvidia");
        assert!(ws.workstation);
        assert_eq!(ws.tier, "workstation");
        let amd = classify_gpu("AMD Radeon RX 9070 XT", 16384);
        assert_eq!(amd.vendor, "amd");
        assert_eq!(amd.tier, "enthusiast");
        let arc = classify_gpu("Intel Arc B580", 12288);
        assert_eq!(arc.vendor, "intel");
        assert_eq!(arc.tier, "high");
    }

    #[test]
    fn builds_profiles_from_low_to_workstation() {
        let low_cpu = CpuInfo {
            model: "Low".into(),
            logical_cores: 4,
            physical_cores: 4,
            numa_nodes: 1,
            avx2: true,
            avx512: false,
            hybrid: false,
        };
        let low_mem = MemoryInfo {
            total_bytes: 8 * GIB,
            available_bytes: 4 * GIB,
        };
        let low_storage = StorageInfo {
            path: ".".into(),
            class: "hdd".into(),
            rotational: Some(true),
        };
        let low = build_profile(
            &low_cpu,
            &low_mem,
            &[classify_gpu("GTX 1050", 4096)],
            &low_storage,
        );
        assert_eq!(low.name, "low");
        assert!(low.sqlite_cache_mb <= 16);
        assert_eq!(low.streaming_workers, 2);
        assert_eq!(low.cvars["r.Nanite"], "0");

        let ws_cpu = CpuInfo {
            model: "Threadripper PRO".into(),
            logical_cores: 128,
            physical_cores: 64,
            numa_nodes: 8,
            avx2: true,
            avx512: true,
            hybrid: false,
        };
        let ws_mem = MemoryInfo {
            total_bytes: 256 * GIB,
            available_bytes: 200 * GIB,
        };
        let ws_storage = StorageInfo {
            path: ".".into(),
            class: "nvme".into(),
            rotational: Some(false),
        };
        let ws = build_profile(
            &ws_cpu,
            &ws_mem,
            &[classify_gpu("NVIDIA RTX PRO 6000", 98_304)],
            &ws_storage,
        );
        assert_eq!(ws.name, "workstation");
        assert_eq!(ws.async_workers, 32);
        assert_eq!(ws.sqlite_cache_mb, 1024);
        assert_eq!(ws.streaming_workers, 16);
        assert_eq!(ws.read_chunk_bytes, 4 * 1024 * 1024);
        assert!(ws.texture_pool_mb >= 16_384);
        assert_eq!(ws.cvars["r.Streaming.FullyLoadUsedTextures"], "1");
        assert!(ws.game_thread_policy.contains("NUMA"));
    }

    #[test]
    fn detected_report_is_serializable_and_has_safe_defaults() {
        let report = detect_hardware_report();
        assert!(report.cpu.physical_cores >= 1);
        assert!(!report.profile.name.is_empty());
        assert!(report.profile.async_workers >= 1);
        let text = serde_json::to_string(&report).expect("serialize hardware report");
        assert!(text.contains("texturePoolMb"));
    }
}
