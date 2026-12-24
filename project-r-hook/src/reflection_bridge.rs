//! Read-only bridge to the reflection status export in `ProjectR_GS.dll`.
//!
//! `ProjectR_Hook.dll` and `ProjectR_GS.dll` are loaded in the same game
//! process. The hook DLL reads the game server's live GUObjectArray / FName /
//! ProcessEvent probe state through this C ABI export.

use std::cell::RefCell;
#[cfg(any(windows, test))]
use std::ffi::CStr;
use std::ffi::{c_char, CString};

thread_local! {
    /// Per-thread status buffer. A pointer returned by `cached_status_pointer`
    /// stays valid until the next call on the same thread replaces it.
    static STATUS_CACHE: RefCell<CString> =
        RefCell::new(CString::new("{}").expect("valid JSON"));
}

pub fn status_json() -> String {
    query_gs_status()
}

fn cached_status_pointer() -> *const c_char {
    let json = query_gs_status();
    let value = CString::new(json).unwrap_or_else(|_| CString::new("{}").expect("valid JSON"));
    STATUS_CACHE.with(|cell| {
        let mut guard = cell.borrow_mut();
        *guard = value;
        guard.as_ptr()
    })
}

/// Returns reflection status JSON. The returned pointer is owned by the
/// calling thread's cache and stays valid until the next call on that thread.
#[no_mangle]
pub extern "C" fn ProjectR_Hook_GetReflectionStatusJson() -> *const c_char {
    cached_status_pointer()
}

#[cfg(windows)]
fn query_gs_status() -> String {
    use windows::core::PCSTR;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    type StatusFn = unsafe extern "C" fn() -> *const c_char;

    unsafe {
        let Ok(module) = GetModuleHandleA(PCSTR(b"ProjectR_GS.dll\0".as_ptr())) else {
            return r#"{"loaded":false,"reason":"ProjectR_GS.dll is not loaded"}"#.to_string();
        };
        let Some(addr) = GetProcAddress(
            module,
            PCSTR(b"ProjectR_GS_ReflectionStatusJson\0".as_ptr()),
        ) else {
            return r#"{"loaded":true,"reflection":null,"reason":"ProjectR_GS.dll has no reflection status export"}"#.to_string();
        };
        let status_fn: StatusFn = std::mem::transmute(addr);
        let ptr = status_fn();
        if ptr.is_null() {
            return r#"{"loaded":true,"reflection":null,"reason":"empty reflection status"}"#
                .to_string();
        }
        let status = CStr::from_ptr(ptr).to_string_lossy();
        if status.trim().is_empty() {
            return r#"{"loaded":true,"reflection":null,"reason":"empty reflection status"}"#
                .to_string();
        }
        format!(r#"{{"loaded":true,"reflection":{}}}"#, status.trim())
    }
}

#[cfg(not(windows))]
fn query_gs_status() -> String {
    r#"{"loaded":false,"reason":"reflection probes are Windows only"}"#.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_json_is_valid_json_on_non_windows() {
        let status = status_json();
        let parsed: serde_json::Value = serde_json::from_str(&status).expect("valid status JSON");
        assert!(parsed.get("loaded").is_some());
        let ptr = cached_status_pointer();
        assert!(!ptr.is_null());
        let text = unsafe { CStr::from_ptr(ptr) }.to_string_lossy();
        assert!(serde_json::from_str::<serde_json::Value>(&text).is_ok());
    }
}
