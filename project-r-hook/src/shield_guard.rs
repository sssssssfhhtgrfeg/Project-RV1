use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

static SHIELD_ACTIVE: AtomicBool = AtomicBool::new(true);
static BLOCKED_ATTEMPTS: AtomicUsize = AtomicUsize::new(0);
static ADMIN_BYPASS_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
const ADMIN_BYPASS_TTL_MS: u64 = 15 * 60 * 1000;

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

/// Verify the runtime admin token. This is pure: a successful check never
/// grants or extends a bypass.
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

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Grant a short-lived admin bypass after a successful secret check. The
/// bypass is bound to this process for at most 15 minutes and is cleared on
/// shutdown or by `revoke_admin_bypass`.
pub fn authorize_admin_bypass(secret: &str) -> bool {
    if !verify_admin_secret(secret) {
        return false;
    }
    ADMIN_BYPASS_UNTIL_MS.store(
        now_unix_ms().saturating_add(ADMIN_BYPASS_TTL_MS),
        Ordering::SeqCst,
    );
    true
}

pub fn revoke_admin_bypass() {
    ADMIN_BYPASS_UNTIL_MS.store(0, Ordering::SeqCst);
}

pub fn admin_bypass_active() -> bool {
    let until = ADMIN_BYPASS_UNTIL_MS.load(Ordering::Relaxed);
    if until == 0 {
        return false;
    }
    if now_unix_ms() >= until {
        // Only clear the expiry we observed; a concurrent authorize wins.
        let _ =
            ADMIN_BYPASS_UNTIL_MS.compare_exchange(until, 0, Ordering::SeqCst, Ordering::Relaxed);
        return false;
    }
    true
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
    revoke_admin_bypass();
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
        assert!(!authorize_admin_bypass("projectr_v31_40_admin_secret"));
    }

    struct TokenEnvGuard;

    impl TokenEnvGuard {
        fn set(value: &str) -> Self {
            std::env::set_var("PROJECTR_ADMIN_TOKEN", value);
            Self
        }
    }

    impl Drop for TokenEnvGuard {
        fn drop(&mut self) {
            std::env::remove_var("PROJECTR_ADMIN_TOKEN");
            revoke_admin_bypass();
        }
    }

    #[test]
    fn admin_verification_is_pure_and_bypass_is_revocable() {
        revoke_admin_bypass();
        let _guard = TokenEnvGuard::set("unit_test_admin_token");
        assert!(verify_admin_secret("unit_test_admin_token"));
        assert!(
            !admin_bypass_active(),
            "verification must not grant a bypass"
        );
        assert!(!authorize_admin_bypass("wrong"));
        assert!(!admin_bypass_active());
        assert!(authorize_admin_bypass("unit_test_admin_token"));
        assert!(admin_bypass_active());
        revoke_admin_bypass();
        assert!(!admin_bypass_active());
        assert!(verify_admin_secret("unit_test_admin_token"));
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
    use super::{admin_bypass_active, is_blocked_module_name, BLOCKED_ATTEMPTS, SHIELD_ACTIVE};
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

    const STATUS_ACCESS_DENIED: i32 = -1073741790; // 0xC0000022

    unsafe extern "system" fn hooked_ldr_load_dll(
        path_to_file: *const u16,
        flags: *const u32,
        module_file_name: *const UnicodeString,
        module_handle: *mut *mut c_void,
    ) -> i32 {
        if SHIELD_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
            && !admin_bypass_active()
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
