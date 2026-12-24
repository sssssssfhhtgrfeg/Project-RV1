//! Epic/Unreal traffic redirect and TLS verification bypass.
//!
//! The launcher passes the backend ports through `PROJECTR_BACKEND_HTTP_PORT`
//! and `PROJECTR_BACKEND_XMPP_PORT`. When those variables are absent the hook
//! falls back to `ProjectR.toml` and then to 3551 / 3552.

use project_r_shared::ProjectRConfig;
use std::path::Path;
use std::sync::OnceLock;

pub const DEFAULT_HTTP_PORT: u16 = 3551;
pub const DEFAULT_XMPP_PORT: u16 = 3552;
pub const HTTP_PORT_ENV: &str = "PROJECTR_BACKEND_HTTP_PORT";
pub const XMPP_PORT_ENV: &str = "PROJECTR_BACKEND_XMPP_PORT";

fn configured_port(env_name: &str, pick: impl Fn(&ProjectRConfig) -> u16, fallback: u16) -> u16 {
    if let Ok(raw) = std::env::var(env_name) {
        if let Ok(port) = raw.trim().parse::<u16>() {
            if port != 0 {
                return port;
            }
        }
    }
    let cfg = ProjectRConfig::load_or_default(Path::new("ProjectR.toml"));
    let port = pick(&cfg);
    if port != 0 {
        port
    } else {
        fallback
    }
}

pub fn backend_http_port() -> u16 {
    static PORT: OnceLock<u16> = OnceLock::new();
    *PORT.get_or_init(|| {
        configured_port(
            HTTP_PORT_ENV,
            |c| c.network.http_eos_port,
            DEFAULT_HTTP_PORT,
        )
    })
}

pub fn backend_xmpp_port() -> u16 {
    static PORT: OnceLock<u16> = OnceLock::new();
    *PORT.get_or_init(|| {
        configured_port(XMPP_PORT_ENV, |c| c.network.xmpp_ws_port, DEFAULT_XMPP_PORT)
    })
}

/// True for hosts that must be sent to the local offline backend:
/// `*.ol.epicgames.com`, `*.epicgames.dev`, `*.akamaized.net`, plus the legacy
/// Epic / Unreal / Easy Anti-Cheat hosts already supported.
pub fn is_redirect_host(host: &str) -> bool {
    let lower = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let lower = lower.split(':').next().unwrap_or(lower.as_str());
    if lower.is_empty() {
        return false;
    }
    if lower.contains("easyanticheat") {
        return true;
    }
    if lower.contains("replay")
        && (lower.contains("fortnite") || lower.contains("epicgames") || lower.contains("akamai"))
    {
        return true;
    }
    const DOMAINS: [&str; 6] = [
        "ol.epicgames.com",
        "epicgames.dev",
        "akamaized.net",
        "epicgames.com",
        "unrealengine.com",
        "epicgames.net",
    ];
    DOMAINS
        .iter()
        .any(|domain| lower == *domain || lower.ends_with(&format!(".{domain}")))
}

fn host_for(url: &str) -> Option<(String, bool)> {
    // Returns (host, has_explicit_scheme).
    let (rest, explicit) = match url.split_once("://") {
        Some((_, rest)) => (rest, true),
        None => (url, false),
    };
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    if authority.is_empty() {
        return None;
    }
    let host = authority.split(':').next().unwrap_or(authority);
    if host.is_empty() {
        return None;
    }
    Some((host.to_ascii_lowercase(), explicit))
}

/// Rewrite an Epic URL to the local backend with explicit port numbers.
/// Returns `None` for unrelated hosts.
pub fn rewrite_epic_url_with_ports(url: &str, http_port: u16, xmpp_port: u16) -> Option<String> {
    let trimmed = url.trim();
    let (host, _explicit) = host_for(trimmed)?;
    if !is_redirect_host(&host) {
        return None;
    }
    let rest = match trimmed.split_once("://") {
        Some((_, rest)) => rest,
        None => trimmed,
    };
    let after_authority = match rest.find(['/', '?', '#']) {
        Some(idx) => &rest[idx..],
        None => "",
    };
    let mut path_and_query = after_authority.to_string();
    if path_and_query.starts_with('?') || path_and_query.starts_with('#') {
        path_and_query.insert(0, '/');
    }
    let lower = trimmed.to_ascii_lowercase();
    let is_xmpp =
        lower.starts_with("ws://") || lower.starts_with("wss://") || host.contains("xmpp");
    if is_xmpp {
        let port = if xmpp_port == 0 {
            DEFAULT_XMPP_PORT
        } else {
            xmpp_port
        };
        Some(format!("ws://127.0.0.1:{port}{path_and_query}"))
    } else {
        let port = if http_port == 0 {
            DEFAULT_HTTP_PORT
        } else {
            http_port
        };
        Some(format!("http://127.0.0.1:{port}{path_and_query}"))
    }
}

/// Rewrite an Epic URL using the configured local backend ports.
pub fn rewrite_epic_url(url: &str) -> Option<String> {
    rewrite_epic_url_with_ports(url, backend_http_port(), backend_xmpp_port())
}

/// Rewrite any backend URL: replay streamer endpoints go to the configured
/// local replay base when recording is enabled, and other Epic hosts use the
/// regular local backend redirect.
pub fn rewrite_backend_url(url: &str) -> Option<String> {
    crate::hooks_replays::rewrite_for_hook(url).or_else(|| rewrite_epic_url(url))
}

/// Port used for a WinHTTP server name after redirect.
pub fn backend_port_for_host(host: &str, http_port: u16, xmpp_port: u16) -> u16 {
    let lower = host.to_ascii_lowercase();
    if lower.contains("xmpp") {
        if xmpp_port == 0 {
            DEFAULT_XMPP_PORT
        } else {
            xmpp_port
        }
    } else if http_port == 0 {
        DEFAULT_HTTP_PORT
    } else {
        http_port
    }
}

#[cfg(windows)]
pub mod win {
    use super::{
        backend_http_port, backend_port_for_host, backend_xmpp_port, rewrite_backend_url,
    };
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
    // CURLOPT_HTTP_VERSION (84) with CURL_HTTP_VERSION_1_1 (2). Legacy Epic
    // endpoints and Project R's local HTTP bridge are HTTP/1.1 only, so the
    // hook forbids libcurl from negotiating HTTP/2 or HTTP/3.
    const CURLOPT_HTTP_VERSION: c_int = 84;
    const CURL_HTTP_VERSION_1_1: usize = 2;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;

    type CurlEasySetoptFn = unsafe extern "C" fn(*mut c_void, c_int, *const c_void) -> c_int;
    type SslCtxSetVerifyFn = unsafe extern "C" fn(*mut c_void, c_int, *const c_void);
    type WinHttpConnectFn = unsafe extern "system" fn(*mut c_void, PCWSTR, u16, u32) -> *mut c_void;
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
        let fallback = format!("http://127.0.0.1:{}", backend_http_port());
        let store = REWRITTEN_URLS.get_or_init(|| Mutex::new(VecDeque::with_capacity(64)));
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

    fn wide_to_string(ptr: PCWSTR) -> String {
        if ptr.0.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        unsafe {
            while *ptr.0.add(len) != 0 && len < 4096 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(ptr.0, len))
        }
    }

    pub unsafe fn pattern_scan_module(
        module: HMODULE,
        pattern: &[Option<u8>],
    ) -> Option<*const u8> {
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
            // libcurl reads these options as C `long` values from varargs. A
            // null third argument is the integer 0 on the C ABI, which turns
            // peer and host verification off for the redirected local calls.
            CURLOPT_SSL_VERIFYPEER | CURLOPT_SSL_VERIFYHOST => {
                detour.call(curl, option, std::ptr::null())
            }
            CURLOPT_HTTP_VERSION => {
                detour.call(curl, option, CURL_HTTP_VERSION_1_1 as *const c_void)
            }
            CURLOPT_URL if !param.is_null() => {
                let raw = CStr::from_ptr(param as *const c_char).to_string_lossy();
                if let Some(rewritten) = rewrite_backend_url(&raw) {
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
        let host = wide_to_string(server_name).to_ascii_lowercase();
        if super::is_redirect_host(&host) {
            let mut target_host = "127.0.0.1".to_string();
            let mut port = backend_port_for_host(&host, backend_http_port(), backend_xmpp_port());
            if host.contains("replay") && crate::hooks_replays::recording_enabled() {
                let (replay_host, replay_port) = crate::hooks_replays::base_connection_target();
                if !replay_host.is_empty() {
                    target_host = replay_host;
                    port = replay_port;
                }
            }
            let wide_target: Vec<u16> = target_host
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let conn = detour.call(hsession, PCWSTR(wide_target.as_ptr()), port, reserved);
            track_redirected_conn(conn);
            return conn;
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
            let obj = wide_to_string(object_name);
            // Some callers pass an absolute URL in the object name. Replay
            // streamer URLs go to the configured local replay base; other
            // Epic hosts use the normal local redirect.
            if obj.starts_with("http://") || obj.starts_with("https://") {
                if let Some(rewritten) = rewrite_backend_url(&obj) {
                    if let Some(path) = rewritten
                        .split_once("://")
                        .and_then(|(_, r)| r.split_once('/'))
                        .map(|(_, p)| format!("/{p}"))
                    {
                        let wide: Vec<u16> =
                            path.encode_utf16().chain(std::iter::once(0)).collect();
                        let cleaned_flags = flags & !WINHTTP_FLAG_SECURE;
                        return detour.call(
                            hconnect,
                            verb,
                            PCWSTR(wide.as_ptr()),
                            version,
                            referrer,
                            accept_types,
                            cleaned_flags,
                        );
                    }
                }
            }
            // Relative streamer paths such as `/replay/...` or
            // `/fortnite/api/game/v2/replays/...` are mapped onto the local
            // replay endpoint path while keeping the redirected connection.
            if obj.starts_with('/') {
                if let Some(rewritten) = crate::hooks_replays::rewrite_for_hook(&obj) {
                    if let Some(path) = rewritten
                        .split_once("://")
                        .and_then(|(_, r)| r.split_once('/'))
                        .map(|(_, p)| format!("/{p}"))
                        .or_else(|| rewritten.starts_with('/').then_some(rewritten.clone()))
                    {
                        let wide: Vec<u16> =
                            path.encode_utf16().chain(std::iter::once(0)).collect();
                        return detour.call(
                            hconnect,
                            verb,
                            PCWSTR(wide.as_ptr()),
                            version,
                            referrer,
                            accept_types,
                            flags & !WINHTTP_FLAG_SECURE,
                        );
                    }
                }
            }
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

    unsafe fn try_detour_export<T: retour::Function>(
        module_name: &[u8],
        export_name: &[u8],
        hook_fn: T,
        slot: &'static OnceLock<GenericDetour<T>>,
    ) -> usize {
        if slot.get().is_some() {
            return 0;
        }
        let Ok(hmod) = GetModuleHandleA(PCSTR(module_name.as_ptr())) else {
            return 0;
        };
        let Some(addr) = GetProcAddress(hmod, PCSTR(export_name.as_ptr())) else {
            return 0;
        };
        let target = T::from_ptr(addr as *const ());
        if let Ok(detour) = GenericDetour::new(target, hook_fn) {
            if detour.enable().is_ok() {
                let _ = slot.set(detour);
                return 1;
            }
        }
        0
    }

    pub unsafe fn install() -> usize {
        let mut installed = 0usize;

        // WinHTTP: WinHttpConnect rewrites Epic hosts to loopback and
        // WinHttpOpenRequest strips the secure flag for redirected handles.
        if let Ok(winhttp) = GetModuleHandleA(PCSTR(b"winhttp.dll\0".as_ptr())) {
            if WINHTTP_CONNECT_HOOK.get().is_none() {
                if let Some(addr) = GetProcAddress(winhttp, PCSTR(b"WinHttpConnect\0".as_ptr())) {
                    let target: WinHttpConnectFn = std::mem::transmute(addr);
                    if let Ok(detour) = GenericDetour::new(target, hooked_winhttp_connect) {
                        if detour.enable().is_ok() {
                            let _ = WINHTTP_CONNECT_HOOK.set(detour);
                            installed += 1;
                        }
                    }
                }
            }
            if WINHTTP_REQ_HOOK.get().is_none() {
                if let Some(addr) = GetProcAddress(winhttp, PCSTR(b"WinHttpOpenRequest\0".as_ptr()))
                {
                    let target: WinHttpOpenRequestFn = std::mem::transmute(addr);
                    if let Ok(detour) = GenericDetour::new(target, hooked_winhttp_open_request) {
                        if detour.enable().is_ok() {
                            let _ = WINHTTP_REQ_HOOK.set(detour);
                            installed += 1;
                        }
                    }
                }
            }
        }

        // Export-resolve libcurl and OpenSSL from loaded modules. Resolve each
        // export independently because curl and SSL live in different DLLs.
        for mod_name in [
            b"libcurl.dll\0".as_slice(),
            b"libcurl-x64.dll\0".as_slice(),
            b"curl.dll\0".as_slice(),
        ] {
            installed += try_detour_export(
                mod_name,
                b"curl_easy_setopt\0",
                hooked_curl_easy_setopt as CurlEasySetoptFn,
                &CURL_SETOPT_HOOK,
            );
            installed += try_detour_export(
                mod_name,
                b"SSL_CTX_set_verify\0",
                hooked_ssl_ctx_set_verify as SslCtxSetVerifyFn,
                &SSL_VERIFY_HOOK,
            );
        }
        for mod_name in [
            b"libssl-3-x64.dll\0".as_slice(),
            b"libssl-3.dll\0".as_slice(),
            b"libssl-1_1-x64.dll\0".as_slice(),
            b"libssl-1_1.dll\0".as_slice(),
            b"libcrypto-3-x64.dll\0".as_slice(),
        ] {
            installed += try_detour_export(
                mod_name,
                b"SSL_CTX_set_verify\0",
                hooked_ssl_ctx_set_verify as SslCtxSetVerifyFn,
                &SSL_VERIFY_HOOK,
            );
        }

        // Fallback AOB pattern scan in the main game module for statically
        // linked curl_easy_setopt (UE 5.4 x64 prologue).
        if CURL_SETOPT_HOOK.get().is_none() {
            if let Ok(exe_mod) = GetModuleHandleA(PCSTR::null()) {
                let curl_sig: [Option<u8>; 18] = [
                    Some(0x89),
                    Some(0x54),
                    Some(0x24),
                    Some(0x10),
                    Some(0x4C),
                    Some(0x89),
                    Some(0x44),
                    Some(0x24),
                    Some(0x18),
                    Some(0x4C),
                    Some(0x89),
                    Some(0x4C),
                    Some(0x24),
                    Some(0x20),
                    Some(0x48),
                    Some(0x83),
                    Some(0xEC),
                    Some(0x28),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_ol_epicgames_dev_and_akamai_hosts() {
        assert_eq!(
            rewrite_epic_url_with_ports(
                "https://ol.epicgames.com/fortnite/api/storefront/v2/catalog?x=1",
                4001,
                4002
            )
            .as_deref(),
            Some("http://127.0.0.1:4001/fortnite/api/storefront/v2/catalog?x=1")
        );
        assert_eq!(
            rewrite_epic_url_with_ports(
                "https://api.epicgames.dev/account/v1/accounts",
                4001,
                4002
            )
            .as_deref(),
            Some("http://127.0.0.1:4001/account/v1/accounts")
        );
        assert_eq!(
            rewrite_epic_url_with_ports(
                "https://download.akamaized.net/path/file?token=abc",
                4001,
                4002
            )
            .as_deref(),
            Some("http://127.0.0.1:4001/path/file?token=abc")
        );
        assert_eq!(
            rewrite_epic_url_with_ports("https://ol.epicgames.com", 4001, 4002).as_deref(),
            Some("http://127.0.0.1:4001")
        );
        assert_eq!(
            rewrite_epic_url_with_ports("https://ol.epicgames.com?x=1", 4001, 4002).as_deref(),
            Some("http://127.0.0.1:4001/?x=1")
        );
    }

    #[test]
    fn redirects_xmpp_to_websocket_port() {
        assert_eq!(
            rewrite_epic_url_with_ports("wss://xmpp.ol.epicgames.com:443/xmpp", 4001, 4002)
                .as_deref(),
            Some("ws://127.0.0.1:4002/xmpp")
        );
        assert_eq!(
            rewrite_epic_url_with_ports("wss://ol.epicgames.com/xmpp?token=t", 4001, 4002)
                .as_deref(),
            Some("ws://127.0.0.1:4002/xmpp?token=t")
        );
    }

    #[test]
    fn leaves_unrelated_hosts_alone() {
        assert!(rewrite_epic_url_with_ports("https://example.com/api", 4001, 4002).is_none());
        assert!(
            rewrite_epic_url_with_ports("https://evil-epicgames.com/api", 4001, 4002).is_none()
        );
        assert!(rewrite_epic_url_with_ports("https://cdn.example.net/file", 4001, 4002).is_none());
        assert!(rewrite_epic_url_with_ports("not a url", 4001, 4002).is_none());
    }

    #[test]
    fn host_matching_is_exact_or_subdomain() {
        assert!(is_redirect_host("ol.epicgames.com"));
        assert!(is_redirect_host("x.ol.epicgames.com"));
        assert!(is_redirect_host("fortnite.akamaized.net"));
        assert!(is_redirect_host("api.epicgames.dev"));
        assert!(is_redirect_host("epicgames.dev:443"));
        assert!(!is_redirect_host("akamaized.net.evil.example"));
        assert!(!is_redirect_host("example.com"));
    }

    #[test]
    fn port_selection_prefers_xmpp_for_xmpp_hosts() {
        assert_eq!(
            backend_port_for_host("xmpp.ol.epicgames.com", 4001, 4002),
            4002
        );
        assert_eq!(backend_port_for_host("ol.epicgames.com", 4001, 4002), 4001);
        assert_eq!(
            backend_port_for_host("ol.epicgames.com", 0, 0),
            DEFAULT_HTTP_PORT
        );
    }
}
