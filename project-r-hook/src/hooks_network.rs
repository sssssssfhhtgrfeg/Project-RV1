fn configured_host() -> String {
    std::env::var("PROJECTR_HOST")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "127.0.0.1".to_string())
}

fn configured_port(env_key: &str, default: u16) -> u16 {
    std::env::var(env_key)
        .ok()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&p| p > 0)
        .unwrap_or(default)
}

pub fn rewrite_epic_url(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    let is_epic_host = lower.contains("epicgames.com")
        || lower.contains("epicgames.dev")
        || lower.contains("unrealengine.com")
        || lower.contains("ol.epicgames.com")
        || lower.contains("easyanticheat");

    if !is_epic_host {
        return None;
    }

    let host = configured_host();
    let http_port = configured_port("PROJECTR_HTTP_PORT", 3551);
    let xmpp_port = configured_port("PROJECTR_XMPP_PORT", 3552);

    if lower.starts_with("wss://") || lower.starts_with("ws://") || lower.contains("xmpp") {
        if let Some(scheme_idx) = url.find("://") {
            let rest = &url[scheme_idx + 3..];
            let path = rest.find('/').map(|i| &rest[i..]).unwrap_or("");
            return Some(format!("ws://{host}:{xmpp_port}{path}"));
        }
        return Some(format!("ws://{host}:{xmpp_port}"));
    }

    if let Some(scheme_idx) = url.find("://") {
        let rest = &url[scheme_idx + 3..];
        let path = rest.find('/').map(|i| &rest[i..]).unwrap_or("");
        return Some(format!("http://{host}:{http_port}{path}"));
    }

    Some(format!("http://{host}:{http_port}"))
}

#[cfg(windows)]
pub mod win {
    use super::rewrite_epic_url;
    use retour::GenericDetour;
    use std::collections::VecDeque;
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::sync::{Mutex, OnceLock};
    use windows::core::{PCSTR, PCWSTR};
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::Diagnostics::Debug::IMAGE_NT_HEADERS64;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    const CURLOPT_URL: c_int = 10002;
    const CURLOPT_SSL_VERIFYPEER: c_int = 64;
    const CURLOPT_SSL_VERIFYHOST: c_int = 81;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;

    type CurlEasySetoptFn = unsafe extern "C" fn(*mut c_void, c_int, *const c_void) -> c_int;
    type SslCtxSetVerifyFn = unsafe extern "C" fn(*mut c_void, c_int, *const c_void);
    type WinHttpConnectFn =
        unsafe extern "system" fn(*mut c_void, PCWSTR, u16, u32) -> *mut c_void;
    type WinHttpOpenRequestFn = unsafe extern "system" fn(
        *mut c_void,
        PCWSTR,
        PCWSTR,
        PCWSTR,
        PCWSTR,
        *const PCWSTR,
        u32,
    ) -> *mut c_void;

    static CURL_SETOPT_HOOK: OnceLock<GenericDetour<CurlEasySetoptFn>> = OnceLock::new();
    static SSL_VERIFY_HOOK: OnceLock<GenericDetour<SslCtxSetVerifyFn>> = OnceLock::new();
    static WINHTTP_CONNECT_HOOK: OnceLock<GenericDetour<WinHttpConnectFn>> = OnceLock::new();
    static WINHTTP_REQ_HOOK: OnceLock<GenericDetour<WinHttpOpenRequestFn>> = OnceLock::new();
    static REWRITTEN_URLS: OnceLock<Mutex<VecDeque<CString>>> = OnceLock::new();
    static REDIRECTED_CONNS: OnceLock<Mutex<Vec<usize>>> = OnceLock::new();

    fn track_redirected_conn(handle: *mut c_void) {
        if handle.is_null() {
            return;
        }
        let store = REDIRECTED_CONNS.get_or_init(|| Mutex::new(Vec::new()));
        if let Ok(mut guard) = store.lock() {
            let addr = handle as usize;
            if !guard.contains(&addr) {
                if guard.len() >= 128 {
                    guard.remove(0);
                }
                guard.push(addr);
            }
        }
    }

    fn is_redirected_conn(handle: *mut c_void) -> bool {
        if handle.is_null() {
            return false;
        }
        REDIRECTED_CONNS
            .get()
            .and_then(|s| s.lock().ok())
            .map(|guard| guard.contains(&(handle as usize)))
            .unwrap_or(false)
    }

    fn stash_cstring(s: String) -> *const c_char {
        let store = REWRITTEN_URLS.get_or_init(|| Mutex::new(VecDeque::with_capacity(64)));
        let fallback = format!(
            "http://{}:{}",
            super::configured_host(),
            super::configured_port("PROJECTR_HTTP_PORT", 3551)
        );
        let cstr = CString::new(s).unwrap_or_else(|_| CString::new(fallback).unwrap());
        let ptr = cstr.as_ptr();
        if let Ok(mut guard) = store.lock() {
            if guard.len() >= 128 {
                guard.pop_front();
            }
            guard.push_back(cstr);
        }
        ptr
    }

    pub unsafe fn pattern_scan_module(module: HMODULE, pattern: &[Option<u8>]) -> Option<*const u8> {
        let base = module.0 as *const u8;
        if base.is_null() {
            return None;
        }
        let dos_lfanew = *(base.add(0x3C) as *const i32);
        let nt_headers = &*(base.add(dos_lfanew as usize) as *const IMAGE_NT_HEADERS64);
        let size_of_image = nt_headers.OptionalHeader.SizeOfImage as usize;
        let haystack = std::slice::from_raw_parts(base, size_of_image);

        if pattern.is_empty() || haystack.len() < pattern.len() {
            return None;
        }
        for i in 0..=(haystack.len() - pattern.len()) {
            let mut matched = true;
            for (j, byte_opt) in pattern.iter().enumerate() {
                if let Some(expected) = byte_opt {
                    if haystack[i + j] != *expected {
                        matched = false;
                        break;
                    }
                }
            }
            if matched {
                return Some(base.add(i));
            }
        }
        None
    }

    unsafe extern "C" fn hooked_curl_easy_setopt(
        curl: *mut c_void,
        option: c_int,
        param: *const c_void,
    ) -> c_int {
        let Some(detour) = CURL_SETOPT_HOOK.get() else {
            return 0;
        };

        match option {
            CURLOPT_SSL_VERIFYPEER | CURLOPT_SSL_VERIFYHOST => {
                detour.call(curl, option, std::ptr::null())
            }
            CURLOPT_URL if !param.is_null() => {
                let raw = CStr::from_ptr(param as *const c_char).to_string_lossy();
                if let Some(rewritten) = rewrite_epic_url(&raw) {
                    let ptr = stash_cstring(rewritten);
                    return detour.call(curl, option, ptr as *const c_void);
                }
                detour.call(curl, option, param)
            }
            _ => detour.call(curl, option, param),
        }
    }

    unsafe extern "C" fn hooked_ssl_ctx_set_verify(
        ctx: *mut c_void,
        _mode: c_int,
        _callback: *const c_void,
    ) {
        if let Some(detour) = SSL_VERIFY_HOOK.get() {
            detour.call(ctx, 0, std::ptr::null());
        }
    }

    unsafe extern "system" fn hooked_winhttp_connect(
        hsession: *mut c_void,
        server_name: PCWSTR,
        server_port: u16,
        reserved: u32,
    ) -> *mut c_void {
        let Some(detour) = WINHTTP_CONNECT_HOOK.get() else {
            return std::ptr::null_mut();
        };
        if !server_name.0.is_null() {
            let mut len = 0usize;
            while *server_name.0.add(len) != 0 {
                len += 1;
            }
            let host = String::from_utf16_lossy(std::slice::from_raw_parts(server_name.0, len))
                .to_ascii_lowercase();
            if host.contains("epicgames") || host.contains("unrealengine") {
                let target_host = super::configured_host();
                let target_port = super::configured_port("PROJECTR_HTTP_PORT", 3551);
                let loopback: Vec<u16> = target_host
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let conn = detour.call(hsession, PCWSTR(loopback.as_ptr()), target_port, reserved);
                track_redirected_conn(conn);
                return conn;
            }
        }
        detour.call(hsession, server_name, server_port, reserved)
    }

    unsafe extern "system" fn hooked_winhttp_open_request(
        hconnect: *mut c_void,
        verb: PCWSTR,
        object_name: PCWSTR,
        version: PCWSTR,
        referrer: PCWSTR,
        accept_types: *const PCWSTR,
        flags: u32,
    ) -> *mut c_void {
        if let Some(detour) = WINHTTP_REQ_HOOK.get() {
            let cleaned_flags = if is_redirected_conn(hconnect) {
                flags & !WINHTTP_FLAG_SECURE
            } else {
                flags
            };
            return detour.call(
                hconnect,
                verb,
                object_name,
                version,
                referrer,
                accept_types,
                cleaned_flags,
            );
        }
        std::ptr::null_mut()
    }

    pub unsafe fn install() -> usize {
        let mut installed = 0usize;

        if let Ok(winhttp) = GetModuleHandleA(PCSTR(b"winhttp.dll\0".as_ptr())) {
            if let Some(addr) = GetProcAddress(winhttp, PCSTR(b"WinHttpConnect\0".as_ptr())) {
                let target: WinHttpConnectFn = std::mem::transmute(addr);
                if let Ok(detour) = GenericDetour::new(target, hooked_winhttp_connect) {
                    if detour.enable().is_ok() {
                        let _ = WINHTTP_CONNECT_HOOK.set(detour);
                        installed += 1;
                    }
                }
            }
            if let Some(addr) = GetProcAddress(winhttp, PCSTR(b"WinHttpOpenRequest\0".as_ptr())) {
                let target: WinHttpOpenRequestFn = std::mem::transmute(addr);
                if let Ok(detour) = GenericDetour::new(target, hooked_winhttp_open_request) {
                    if detour.enable().is_ok() {
                        let _ = WINHTTP_REQ_HOOK.set(detour);
                        installed += 1;
                    }
                }
            }
        }

        // Pattern-scan or export-resolve libcurl / OpenSSL inside main executable or loaded DLLs.
        for mod_name in [
            b"libcurl.dll\0".as_slice(),
            b"libssl-3-x64.dll\0".as_slice(),
            b"libssl-1_1-x64.dll\0".as_slice(),
        ] {
            if let Ok(hmod) = GetModuleHandleA(PCSTR(mod_name.as_ptr())) {
                if let Some(addr) = GetProcAddress(hmod, PCSTR(b"curl_easy_setopt\0".as_ptr())) {
                    let target: CurlEasySetoptFn = std::mem::transmute(addr);
                    if let Ok(detour) = GenericDetour::new(target, hooked_curl_easy_setopt) {
                        if detour.enable().is_ok() {
                            let _ = CURL_SETOPT_HOOK.set(detour);
                            installed += 1;
                        }
                    }
                }
                if let Some(addr) = GetProcAddress(hmod, PCSTR(b"SSL_CTX_set_verify\0".as_ptr())) {
                    let target: SslCtxSetVerifyFn = std::mem::transmute(addr);
                    if let Ok(detour) = GenericDetour::new(target, hooked_ssl_ctx_set_verify) {
                        if detour.enable().is_ok() {
                            let _ = SSL_VERIFY_HOOK.set(detour);
                            installed += 1;
                        }
                    }
                }
            }
        }

        // Fallback AOB pattern scan in main game module for statically linked Curl_easy_setopt (UE 5.4 x64 prologue).
        if CURL_SETOPT_HOOK.get().is_none() {
            if let Ok(exe_mod) = GetModuleHandleA(PCSTR::null()) {
                // Signature for Curl_easy_setopt: 89 54 24 10 4C 89 44 24 18 4C 89 4C 24 20 48 83 EC 28
                let curl_sig: [Option<u8>; 18] = [
                    Some(0x89), Some(0x54), Some(0x24), Some(0x10),
                    Some(0x4C), Some(0x89), Some(0x44), Some(0x24), Some(0x18),
                    Some(0x4C), Some(0x89), Some(0x4C), Some(0x24), Some(0x20),
                    Some(0x48), Some(0x83), Some(0xEC), Some(0x28),
                ];
                if let Some(found) = pattern_scan_module(exe_mod, &curl_sig) {
                    let target: CurlEasySetoptFn = std::mem::transmute(found);
                    if let Ok(detour) = GenericDetour::new(target, hooked_curl_easy_setopt) {
                        if detour.enable().is_ok() {
                            let _ = CURL_SETOPT_HOOK.set(detour);
                            installed += 1;
                        }
                    }
                }
            }
        }

        installed
    }
}
