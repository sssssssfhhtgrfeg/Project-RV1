use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static SHIELD_ACTIVE: AtomicBool = AtomicBool::new(true);
static BLOCKED_ATTEMPTS: AtomicUsize = AtomicUsize::new(0);

const BLOCKED_MODULES: &[&str] = &[
    "cheatengine",
    "x64dbg",
    "x32dbg",
    "processhacker",
    "systeminformer",
    "reclass",
    "extremeinjector",
    "scylla",
    "ida64",
    "ghidra",
    "frida",
    "dnspy",
    "process hacker",
];

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Authorized admin/trainer bypass uses the runtime admin token only. There is
/// no hardcoded secret.
pub fn verify_admin_secret(secret: &str) -> bool {
    if secret.is_empty() {
        return false;
    }
    match std::env::var("PROJECTR_ADMIN_TOKEN") {
        Ok(token) if !token.trim().is_empty() => {
            constant_time_eq(secret.as_bytes(), token.trim().as_bytes())
        }
        _ => false,
    }
}

/// Only known cheat/injector modules are blocked. OS, hardware, handheld,
/// Wine/Proton, CrossOver and virtual-machine modules are never in this list.
pub fn is_blocked_module_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    BLOCKED_MODULES.iter().any(|bad| lower.contains(bad))
}

pub fn blocked_attempts() -> usize {
    BLOCKED_ATTEMPTS.load(Ordering::Relaxed)
}

pub fn set_shield_enabled(enabled: bool) {
    SHIELD_ACTIVE.store(enabled, Ordering::SeqCst);
}

/// The automatic guard is on by default and can be turned off with
/// `PROJECTR_ANTICHEAT_ENABLED=0/false/off/no`.
pub fn init_from_env() {
    let enabled = match std::env::var("PROJECTR_ANTICHEAT_ENABLED") {
        Ok(raw) => !matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => true,
    };
    set_shield_enabled(enabled);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_only_actual_cheat_tools() {
        assert!(is_blocked_module_name("CheatEngine70.dll"));
        assert!(is_blocked_module_name("x64dbg.exe"));
        assert!(is_blocked_module_name("ExtremeInjector.dll"));
        assert!(!is_blocked_module_name("libMoltenVK.dylib"));
        assert!(!is_blocked_module_name("dxvk_d3d11.dll"));
        assert!(!is_blocked_module_name("vmware-vmx.exe"));
        assert!(!is_blocked_module_name("VBoxGuest.sys"));
        assert!(!is_blocked_module_name("wine64-preloader"));
        assert!(!is_blocked_module_name("LegionZone.exe"));
    }

    #[test]
    fn no_hardcoded_admin_secret() {
        assert!(!verify_admin_secret("projectr_v31_40_admin_secret"));
        assert!(!verify_admin_secret(""));
    }

    #[test]
    fn toggle_controls_guard_state() {
        set_shield_enabled(false);
        assert!(!SHIELD_ACTIVE.load(Ordering::Relaxed));
        set_shield_enabled(true);
        assert!(SHIELD_ACTIVE.load(Ordering::Relaxed));
    }
}

#[cfg(windows)]
pub mod win {
    use super::{is_blocked_module_name, verify_admin_secret, BLOCKED_ATTEMPTS, SHIELD_ACTIVE};
    use retour::GenericDetour;
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use windows::core::PCSTR;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    #[repr(C)]
    pub struct UnicodeString {
        pub length: u16,
        pub maximum_length: u16,
        pub buffer: *mut u16,
    }

    type LdrLoadDllFn = unsafe extern "system" fn(
        *const u16,
        *const u32,
        *const UnicodeString,
        *mut *mut c_void,
    ) -> i32;

    static LDR_LOAD_DLL_HOOK: OnceLock<GenericDetour<LdrLoadDllFn>> = OnceLock::new();
    /// Original LdrLoadDll target, set before the detour is enabled so a
    /// concurrent load during install can always pass through safely.
    static ORIGINAL_LDR_LOAD_DLL: OnceLock<LdrLoadDllFn> = OnceLock::new();
    static ADMIN_WHITELISTED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    const STATUS_ACCESS_DENIED: i32 = -1073741790; // 0xC0000022

    pub fn authorize_admin_secret(secret: &str) -> bool {
        let ok = verify_admin_secret(secret);
        if ok {
            ADMIN_WHITELISTED.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        ok
    }

    unsafe extern "system" fn hooked_ldr_load_dll(
        path_to_file: *const u16,
        flags: *const u32,
        module_file_name: *const UnicodeString,
        module_handle: *mut *mut c_void,
    ) -> i32 {
        if SHIELD_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
            && !ADMIN_WHITELISTED.load(std::sync::atomic::Ordering::Relaxed)
            && !module_file_name.is_null()
        {
            let ustr = &*module_file_name;
            if !ustr.buffer.is_null() && ustr.length > 0 {
                let slice = std::slice::from_raw_parts(ustr.buffer, (ustr.length / 2) as usize);
                let name = String::from_utf16_lossy(slice);
                if is_blocked_module_name(&name) {
                    BLOCKED_ATTEMPTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    return STATUS_ACCESS_DENIED;
                }
            }
        }

        if let Some(detour) = LDR_LOAD_DLL_HOOK.get() {
            return detour.call(path_to_file, flags, module_file_name, module_handle);
        }
        if let Some(original) = ORIGINAL_LDR_LOAD_DLL.get() {
            return original(path_to_file, flags, module_file_name, module_handle);
        }
        STATUS_ACCESS_DENIED
    }

    pub unsafe fn install() -> usize {
        if !SHIELD_ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
            return 0;
        }
        let mut count = 0usize;
        let Ok(ntdll) = GetModuleHandleA(PCSTR(b"ntdll.dll\0".as_ptr())) else {
            return 0;
        };

        if let Some(addr) = GetProcAddress(ntdll, PCSTR(b"LdrLoadDll\0".as_ptr())) {
            let target: LdrLoadDllFn = std::mem::transmute(addr);
            let _ = ORIGINAL_LDR_LOAD_DLL.set(target);
            // Store the detour before enabling it so concurrent DLL loads never
            // hit a window where no detour is registered and get denied.
            if let Ok(detour) = GenericDetour::new(target, hooked_ldr_load_dll) {
                if LDR_LOAD_DLL_HOOK.set(detour).is_ok() {
                    if let Some(d) = LDR_LOAD_DLL_HOOK.get() {
                        if d.enable().is_ok() {
                            count += 1;
                        }
                    }
                }
            }
        }

        // Only known cheat/debugger module names are blocked when they load.
        // Normal overlays (Steam, Discord, capture tools), OS modules, hardware
        // drivers, Wine/Proton, CrossOver and VM modules are never blocked here.
        count
    }
}
