#![allow(non_snake_case)] // The cdylib keeps its C ABI name ProjectR_Hook.dll.

pub mod hooks_bypass;
pub mod hooks_console;
pub mod hooks_isolation;
pub mod hooks_network;
pub mod hooks_replays;
pub mod live_status;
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
    static REPLAY_CONFIG_JSON: std::cell::RefCell<CString> =
        std::cell::RefCell::new(CString::new("{}").expect("valid JSON"));
    static REPLAY_BASE_URL: std::cell::RefCell<CString> =
        std::cell::RefCell::new(CString::new("").expect("empty CString"));
    static LIVE_STATUS_JSON: std::cell::RefCell<CString> =
        std::cell::RefCell::new(CString::new("{}").expect("valid JSON"));
}

fn resolve_target_url() -> &'static CString {
    TARGET_URL.get_or_init(|| {
        let port = hooks_network::backend_http_port();
        CString::new(format!("http://127.0.0.1:{port}")).expect("valid target URL")
    })
}

fn init_hook() -> bool {
    if INITIALIZED.swap(true, Ordering::SeqCst) {
        return true;
    }
    let _ = resolve_target_url();
    // Refresh the single-active-chapter gate status at hook start; failures are
    // non-fatal so offline play still works.
    let _ = live_status::refresh();
    shield_guard::init_from_env();
    // Replay policy is installed before the network hooks start redirecting
    // so replay endpoints immediately use the local backend.
    let _ = hooks_replays::install();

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

fn shutdown_hook() {
    INITIALIZED.store(false, Ordering::SeqCst);
    ACTIVE_HOOK_COUNT.store(0, Ordering::SeqCst);
    hooks_replays::shutdown();
    shield_guard::revoke_admin_bypass();
    #[cfg(windows)]
    {
        trainer::win::stop_hotkey_watcher();
        hooks_console::win::stop_console_bridge();
    }
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_Init() -> bool {
    std::panic::catch_unwind(init_hook).unwrap_or(false)
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_Shutdown() {
    let _ = std::panic::catch_unwind(shutdown_hook);
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_GetTargetUrl() -> *const c_char {
    std::panic::catch_unwind(|| resolve_target_url().as_ptr()).unwrap_or(std::ptr::null())
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_VerifyExports() -> u32 {
    21 // Number of ProjectR_Hook_* exported symbols
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_GetActiveCount() -> usize {
    std::panic::catch_unwind(|| ACTIVE_HOOK_COUNT.load(Ordering::Relaxed)).unwrap_or(0)
}

/// Pure admin token check. It never grants a bypass or changes guard state.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI export validates non-null before CStr::from_ptr.
pub extern "C" fn ProjectR_Hook_VerifyAdminSecret(secret_ptr: *const c_char) -> bool {
    std::panic::catch_unwind(|| {
        if secret_ptr.is_null() {
            return false;
        }
        // SAFETY: validated non-null; FFI callers pass a NUL-terminated token.
        let secret = unsafe { CStr::from_ptr(secret_ptr) }.to_string_lossy();
        shield_guard::verify_admin_secret(&secret)
    })
    .unwrap_or(false)
}

/// Grant a 15-minute admin bypass after verifying the token. Kept separate
/// from `ProjectR_Hook_VerifyAdminSecret` so a check has no side effect.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI export validates non-null before CStr::from_ptr.
pub extern "C" fn ProjectR_Hook_AuthorizeAdmin(secret_ptr: *const c_char) -> bool {
    std::panic::catch_unwind(|| {
        if secret_ptr.is_null() {
            return false;
        }
        // SAFETY: validated non-null; FFI callers pass a NUL-terminated token.
        let secret = unsafe { CStr::from_ptr(secret_ptr) }.to_string_lossy();
        shield_guard::authorize_admin_bypass(&secret)
    })
    .unwrap_or(false)
}

/// Clear the in-process admin bypass immediately.
#[no_mangle]
pub extern "C" fn ProjectR_Hook_RevokeAdmin() {
    let _ = std::panic::catch_unwind(shield_guard::revoke_admin_bypass);
}

/// Returns the trainer state JSON. The returned pointer is owned by the
/// calling thread's cache and stays valid until the next call on that thread.
#[no_mangle]
pub extern "C" fn ProjectR_Hook_GetTrainerStateJson() -> *const c_char {
    let json =
        std::panic::catch_unwind(trainer::snapshot_json).unwrap_or_else(|_| "{}".to_string());
    let value = CString::new(json).unwrap_or_else(|_| CString::new("{}").expect("valid JSON"));
    TRAINER_JSON.with(|cell| {
        let mut guard = cell.borrow_mut();
        *guard = value;
        guard.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_ShouldRecordReplays() -> bool {
    std::panic::catch_unwind(hooks_replays::recording_enabled).unwrap_or(false)
}

/// Returns the local replay API base URL. The pointer is owned by the calling
/// thread's cache and stays valid until the next call on that thread.
#[no_mangle]
pub extern "C" fn ProjectR_Hook_GetReplayBaseUrl() -> *const c_char {
    let url = std::panic::catch_unwind(hooks_replays::replay_base_url)
        .unwrap_or_else(|_| "http://127.0.0.1:3551/fortnite/api/game/v2/replays".to_string());
    let value = CString::new(url).unwrap_or_else(|_| CString::new("").expect("empty CString"));
    REPLAY_BASE_URL.with(|cell| {
        let mut guard = cell.borrow_mut();
        *guard = value;
        guard.as_ptr()
    })
}

/// Returns replay hook policy and recording state JSON. Thread-local buffer.
#[no_mangle]
pub extern "C" fn ProjectR_Hook_GetReplayConfigJson() -> *const c_char {
    let json =
        std::panic::catch_unwind(hooks_replays::config_json).unwrap_or_else(|_| "{}".to_string());
    let value = CString::new(json).unwrap_or_else(|_| CString::new("{}").expect("valid JSON"));
    REPLAY_CONFIG_JSON.with(|cell| {
        let mut guard = cell.borrow_mut();
        *guard = value;
        guard.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_RefreshReplayConfig() -> bool {
    std::panic::catch_unwind(|| {
        let _ = hooks_replays::refresh_config();
        true
    })
    .unwrap_or(false)
}

/// Called when the client engine enters `UGameInstance::StartRecordingReplay`.
/// Returns true when recording is allowed; never fails because of anti-cheat,
/// progression mode, or missing MCP profile flags.
#[no_mangle]
pub extern "C" fn ProjectR_Hook_NotifyStartRecordingReplay(
    name: *const c_char,
    friendly: *const c_char,
) -> bool {
    std::panic::catch_unwind(|| {
        let name = hooks_replays::cstr_to_string(name).unwrap_or_default();
        let friendly = hooks_replays::cstr_to_string(friendly).unwrap_or_default();
        hooks_replays::notify_start_recording(&name, &friendly)
    })
    .unwrap_or(false)
}

/// Called when the client engine enters `UGameInstance::StopRecordingReplay`.
/// Flushes the server-side replay recorder when it is loaded.
#[no_mangle]
pub extern "C" fn ProjectR_Hook_NotifyStopRecordingReplay() -> bool {
    std::panic::catch_unwind(hooks_replays::notify_stop_recording).unwrap_or(false)
}

/// Returns the live chapter status JSON (`GET /api/projectr/status`). The
/// returned pointer is owned by the calling thread's cache.
#[no_mangle]
pub extern "C" fn ProjectR_Hook_GetLiveChapterStatusJson() -> *const c_char {
    let json =
        std::panic::catch_unwind(live_status::status_json).unwrap_or_else(|_| "{}".to_string());
    let value = CString::new(json).unwrap_or_else(|_| CString::new("{}").expect("valid JSON"));
    LIVE_STATUS_JSON.with(|cell| {
        let mut guard = cell.borrow_mut();
        *guard = value;
        guard.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn ProjectR_Hook_RefreshLiveChapterStatus() -> bool {
    std::panic::catch_unwind(|| live_status::refresh().is_some()).unwrap_or(false)
}

/// Returns true when the given client build matches the live chapter build.
/// Offline/missing status returns true (never blocks local play).
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn ProjectR_Hook_IsBuildAllowedForLiveChapter(build_ptr: *const c_char) -> bool {
    std::panic::catch_unwind(|| {
        if build_ptr.is_null() {
            return true;
        }
        // SAFETY: validated non-null; FFI callers pass a NUL-terminated build.
        let build = unsafe { CStr::from_ptr(build_ptr) }.to_string_lossy();
        live_status::is_build_allowed_for_live_chapter(&build)
    })
    .unwrap_or(true)
}

/// Forward a verified MCP/backport loadout slot to `ProjectR_GS.dll`
/// (McpLoadoutApplier) for replication across connected players.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn ProjectR_Hook_ApplyMcpLoadoutSlot(
    account_id_ptr: *const c_char,
    slot_ptr: *const c_char,
    template_id_ptr: *const c_char,
) -> bool {
    std::panic::catch_unwind(|| {
        if slot_ptr.is_null() || template_id_ptr.is_null() {
            return false;
        }
        // SAFETY: validated non-null; FFI callers pass NUL-terminated strings.
        let account = if account_id_ptr.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(account_id_ptr) }
                .to_string_lossy()
                .to_string()
        };
        let slot = unsafe { CStr::from_ptr(slot_ptr) }.to_string_lossy();
        let template = unsafe { CStr::from_ptr(template_id_ptr) }.to_string_lossy();
        live_status::apply_mcp_loadout_slot(&account, &slot, &template)
    })
    .unwrap_or(false)
}

/// Register a verified backport template for a build in `ProjectR_GS.dll`.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn ProjectR_Hook_RegisterVerifiedBackport(
    build_ptr: *const c_char,
    template_id_ptr: *const c_char,
) -> bool {
    std::panic::catch_unwind(|| {
        if build_ptr.is_null() || template_id_ptr.is_null() {
            return false;
        }
        // SAFETY: validated non-null; FFI callers pass NUL-terminated strings.
        let build = unsafe { CStr::from_ptr(build_ptr) }.to_string_lossy();
        let template = unsafe { CStr::from_ptr(template_id_ptr) }.to_string_lossy();
        live_status::register_verified_backport(&build, &template)
    })
    .unwrap_or(false)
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
