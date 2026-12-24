#![allow(non_snake_case)] // The cdylib keeps its C ABI name ProjectR_Hook.dll.

pub mod hooks_bypass;
pub mod hooks_console;
pub mod hooks_isolation;
pub mod hooks_network;
pub mod reflection_bridge;
pub mod shield_guard;
pub mod trainer;

use std::ffi::{c_char, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::OnceLock;

static INITIALIZED: AtomicBool = AtomicBool::new(false);
static ACTIVE_HOOK_COUNT: AtomicUsize = AtomicUsize::new(0);
static TARGET_URL: OnceLock<CString> = OnceLock::new();

thread_local! {
    /// Per-thread trainer status buffer. A returned pointer stays valid until
    /// the next call on the same thread replaces it.
    static TRAINER_JSON: std::cell::RefCell<CString> =
        std::cell::RefCell::new(CString::new("{}").expect("valid JSON"));
}

fn resolve_target_url() -> &'static CString {
    TARGET_URL.get_or_init(|| {
        let port = hooks_network::backend_http_port();
        CString::new(format!("http://127.0.0.1:{port}")).expect("valid target URL")
    })
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_Init() -> bool {
    if INITIALIZED.swap(true, Ordering::SeqCst) {
        return true;
    }
    let _ = resolve_target_url();
    shield_guard::init_from_env();

    #[cfg(windows)]
    unsafe {
        let mut count = 0usize;
        count += hooks_network::win::install();
        count += hooks_isolation::win::install();
        count += hooks_bypass::win::install();
        count += shield_guard::win::install();
        ACTIVE_HOOK_COUNT.store(count, Ordering::SeqCst);
        trainer::win::spawn_hotkey_watcher();
        hooks_console::win::start_console_bridge();
    }

    true
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_Shutdown() {
    INITIALIZED.store(false, Ordering::SeqCst);
    ACTIVE_HOOK_COUNT.store(0, Ordering::SeqCst);
    shield_guard::revoke_admin_bypass();
    #[cfg(windows)]
    {
        trainer::win::stop_hotkey_watcher();
        hooks_console::win::stop_console_bridge();
    }
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_GetTargetUrl() -> *const c_char {
    resolve_target_url().as_ptr()
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_VerifyExports() -> u32 {
    10 // Number of ProjectR_Hook_* exported symbols
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_GetActiveCount() -> usize {
    ACTIVE_HOOK_COUNT.load(Ordering::Relaxed)
}

/// Pure admin token check. It never grants a bypass or changes guard state.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI export validates non-null before CStr::from_ptr.
pub extern "C" fn ProjectR_Hook_VerifyAdminSecret(secret_ptr: *const c_char) -> bool {
    if secret_ptr.is_null() {
        return false;
    }
    let secret = unsafe { CStr::from_ptr(secret_ptr) }.to_string_lossy();
    shield_guard::verify_admin_secret(&secret)
}

/// Grant a 15-minute admin bypass after verifying the token. Kept separate
/// from `ProjectR_Hook_VerifyAdminSecret` so a check has no side effect.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI export validates non-null before CStr::from_ptr.
pub extern "C" fn ProjectR_Hook_AuthorizeAdmin(secret_ptr: *const c_char) -> bool {
    if secret_ptr.is_null() {
        return false;
    }
    let secret = unsafe { CStr::from_ptr(secret_ptr) }.to_string_lossy();
    shield_guard::authorize_admin_bypass(&secret)
}

/// Clear the in-process admin bypass immediately.
#[no_mangle]
pub extern "C" fn ProjectR_Hook_RevokeAdmin() {
    shield_guard::revoke_admin_bypass();
}

/// Returns the trainer state JSON. The returned pointer is owned by the
/// calling thread's cache and stays valid until the next call on that thread.
#[no_mangle]
pub extern "C" fn ProjectR_Hook_GetTrainerStateJson() -> *const c_char {
    let json = trainer::snapshot_json();
    let value = CString::new(json).unwrap_or_else(|_| CString::new("{}").expect("valid JSON"));
    TRAINER_JSON.with(|cell| {
        let mut guard = cell.borrow_mut();
        *guard = value;
        guard.as_ptr()
    })
}

#[cfg(windows)]
#[no_mangle]
pub extern "system" fn DllMain(
    hinst_dll: windows::Win32::Foundation::HMODULE,
    fdw_reason: u32,
    _lpv_reserved: *mut std::ffi::c_void,
) -> i32 {
    const DLL_PROCESS_ATTACH: u32 = 1;
    const DLL_PROCESS_DETACH: u32 = 0;

    match fdw_reason {
        DLL_PROCESS_ATTACH => {
            unsafe {
                let _ = windows::Win32::System::LibraryLoader::DisableThreadLibraryCalls(hinst_dll);
            }
            if std::env::var("PROJECTR_HOOK_VERIFY_ONLY").as_deref() != Ok("1") {
                std::thread::spawn(|| {
                    ProjectR_Hook_Init();
                });
            }
        }
        DLL_PROCESS_DETACH => {
            ProjectR_Hook_Shutdown();
        }
        _ => {}
    }
    1
}
