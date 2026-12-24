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
];

pub fn verify_admin_secret(secret: &str) -> bool {
    let expected = match std::env::var("PROJECTR_ADMIN_SECRET") {
        Ok(val) if !val.is_empty() => val,
        _ => return false,
    };
    constant_time_eq(secret.as_bytes(), expected.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff = (a.len() ^ b.len()) as u8;
    for i in 0..max_len {
        let ab = if i < a.len() { a[i] } else { 0 };
        let bb = if i < b.len() { b[i] } else { 0 };
        diff |= ab ^ bb;
    }
    diff == 0 && !a.is_empty()
}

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

#[cfg(windows)]
pub mod win {
    use super::{is_blocked_module_name, verify_admin_secret, BLOCKED_ATTEMPTS, SHIELD_ACTIVE};
    use retour::GenericDetour;
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use windows::core::PCSTR;
    use windows::Win32::Foundation::HANDLE;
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

    type NtCreateThreadExFn = unsafe extern "system" fn(
        *mut HANDLE,
        u32,
        *const c_void,
        HANDLE,
        *const c_void,
        *const c_void,
        u32,
        usize,
        usize,
        usize,
        *const c_void,
    ) -> i32;

    static LDR_LOAD_DLL_HOOK: OnceLock<GenericDetour<LdrLoadDllFn>> = OnceLock::new();
    static NT_CREATE_THREAD_EX_HOOK: OnceLock<GenericDetour<NtCreateThreadExFn>> = OnceLock::new();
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
        STATUS_ACCESS_DENIED
    }

    unsafe extern "system" fn hooked_nt_create_thread_ex(
        thread_handle: *mut HANDLE,
        desired_access: u32,
        object_attributes: *const c_void,
        process_handle: HANDLE,
        start_address: *const c_void,
        parameter: *const c_void,
        create_flags: u32,
        zero_bits: usize,
        stack_size: usize,
        max_stack_size: usize,
        attribute_list: *const c_void,
    ) -> i32 {
        // Block remote LoadLibrary thread injections unless admin_secret is whitelisted.
        if SHIELD_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
            && !ADMIN_WHITELISTED.load(std::sync::atomic::Ordering::Relaxed)
        {
            if let Ok(k32) = GetModuleHandleA(PCSTR(b"kernel32.dll\0".as_ptr())) {
                let ll_a = GetProcAddress(k32, PCSTR(b"LoadLibraryA\0".as_ptr()))
                    .map(|f| f as *const c_void);
                let ll_w = GetProcAddress(k32, PCSTR(b"LoadLibraryW\0".as_ptr()))
                    .map(|f| f as *const c_void);
                if Some(start_address) == ll_a || Some(start_address) == ll_w {
                    BLOCKED_ATTEMPTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    return STATUS_ACCESS_DENIED;
                }
            }
        }

        if let Some(detour) = NT_CREATE_THREAD_EX_HOOK.get() {
            return detour.call(
                thread_handle,
                desired_access,
                object_attributes,
                process_handle,
                start_address,
                parameter,
                create_flags,
                zero_bits,
                stack_size,
                max_stack_size,
                attribute_list,
            );
        }
        STATUS_ACCESS_DENIED
    }

    pub unsafe fn install() -> usize {
        let mut count = 0usize;
        let Ok(ntdll) = GetModuleHandleA(PCSTR(b"ntdll.dll\0".as_ptr())) else {
            return 0;
        };

        if let Some(addr) = GetProcAddress(ntdll, PCSTR(b"LdrLoadDll\0".as_ptr())) {
            let target: LdrLoadDllFn = std::mem::transmute(addr);
            if let Ok(detour) = GenericDetour::new(target, hooked_ldr_load_dll) {
                if detour.enable().is_ok() {
                    let _ = LDR_LOAD_DLL_HOOK.set(detour);
                    count += 1;
                }
            }
        }

        if let Some(addr) = GetProcAddress(ntdll, PCSTR(b"NtCreateThreadEx\0".as_ptr())) {
            let target: NtCreateThreadExFn = std::mem::transmute(addr);
            if let Ok(detour) = GenericDetour::new(target, hooked_nt_create_thread_ex) {
                if detour.enable().is_ok() {
                    let _ = NT_CREATE_THREAD_EX_HOOK.set(detour);
                    count += 1;
                }
            }
        }

        count
    }
}
