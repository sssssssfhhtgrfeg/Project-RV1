pub fn rewrite_mutex_name(name: &str) -> String {
    if name.starts_with("ProjectR_") {
        name.to_string()
    } else if let Some(rest) = name.strip_prefix("Global\\") {
        format!("Global\\ProjectR_{rest}")
    } else if let Some(rest) = name.strip_prefix("Local\\") {
        format!("Local\\ProjectR_{rest}")
    } else {
        format!("ProjectR_{name}")
    }
}

pub fn active_saved_folder_name() -> String {
    std::env::var("PROJECTR_SAVED_DIR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Saved_ProjectR_v31".to_string())
}

pub fn redirect_saved_path(path: &str) -> Option<String> {
    let folder = active_saved_folder_name();
    let lower = path.to_ascii_lowercase();
    if lower.contains("saved_projectr_") {
        return None;
    }
    if let Some(idx) = lower.find("fortnitegame\\saved") {
        let prefix = &path[..idx];
        let suffix = &path[idx + "fortnitegame\\saved".len()..];
        return Some(format!("{prefix}FortniteGame\\{folder}{suffix}"));
    }
    if let Some(idx) = lower.find("fortnitegame/saved") {
        let prefix = &path[..idx];
        let suffix = &path[idx + "fortnitegame/saved".len()..];
        return Some(format!("{prefix}FortniteGame/{folder}{suffix}"));
    }
    None
}

#[cfg(windows)]
pub mod win {
    use super::{redirect_saved_path, rewrite_mutex_name};
    use retour::GenericDetour;
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use windows::core::{PCSTR, PCWSTR};
    use windows::Win32::Foundation::{BOOL, HANDLE};
    use windows::Win32::Security::SECURITY_ATTRIBUTES;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    type CreateMutexWFn =
        unsafe extern "system" fn(*const SECURITY_ATTRIBUTES, BOOL, PCWSTR) -> HANDLE;
    type CreateMutexExWFn =
        unsafe extern "system" fn(*const SECURITY_ATTRIBUTES, PCWSTR, u32, u32) -> HANDLE;
    type OpenMutexWFn = unsafe extern "system" fn(u32, BOOL, PCWSTR) -> HANDLE;
    type CreateFileWFn = unsafe extern "system" fn(
        PCWSTR,
        u32,
        u32,
        *const SECURITY_ATTRIBUTES,
        u32,
        u32,
        HANDLE,
    ) -> HANDLE;

    static CREATE_MUTEX_W_HOOK: OnceLock<GenericDetour<CreateMutexWFn>> = OnceLock::new();
    static CREATE_MUTEX_EX_W_HOOK: OnceLock<GenericDetour<CreateMutexExWFn>> = OnceLock::new();
    static OPEN_MUTEX_W_HOOK: OnceLock<GenericDetour<OpenMutexWFn>> = OnceLock::new();
    static CREATE_FILE_W_HOOK: OnceLock<GenericDetour<CreateFileWFn>> = OnceLock::new();

    unsafe fn pcwstr_to_string(ptr: PCWSTR) -> Option<String> {
        if ptr.0.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *ptr.0.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr.0, len);
        Some(String::from_utf16_lossy(slice))
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe extern "system" fn hooked_create_mutex_w(
        attrs: *const SECURITY_ATTRIBUTES,
        initial_owner: BOOL,
        name: PCWSTR,
    ) -> HANDLE {
        let Some(detour) = CREATE_MUTEX_W_HOOK.get() else {
            return HANDLE(std::ptr::null_mut());
        };
        if let Some(orig) = pcwstr_to_string(name) {
            let prefixed = to_wide_null(&rewrite_mutex_name(&orig));
            return detour.call(attrs, initial_owner, PCWSTR(prefixed.as_ptr()));
        }
        detour.call(attrs, initial_owner, name)
    }

    unsafe extern "system" fn hooked_create_mutex_ex_w(
        attrs: *const SECURITY_ATTRIBUTES,
        name: PCWSTR,
        flags: u32,
        desired_access: u32,
    ) -> HANDLE {
        let Some(detour) = CREATE_MUTEX_EX_W_HOOK.get() else {
            return HANDLE(std::ptr::null_mut());
        };
        if let Some(orig) = pcwstr_to_string(name) {
            let prefixed = to_wide_null(&rewrite_mutex_name(&orig));
            return detour.call(attrs, PCWSTR(prefixed.as_ptr()), flags, desired_access);
        }
        detour.call(attrs, name, flags, desired_access)
    }

    unsafe extern "system" fn hooked_open_mutex_w(
        desired_access: u32,
        inherit_handle: BOOL,
        name: PCWSTR,
    ) -> HANDLE {
        let Some(detour) = OPEN_MUTEX_W_HOOK.get() else {
            return HANDLE(std::ptr::null_mut());
        };
        if let Some(orig) = pcwstr_to_string(name) {
            let prefixed = to_wide_null(&rewrite_mutex_name(&orig));
            return detour.call(desired_access, inherit_handle, PCWSTR(prefixed.as_ptr()));
        }
        detour.call(desired_access, inherit_handle, name)
    }

    unsafe extern "system" fn hooked_create_file_w(
        file_name: PCWSTR,
        desired_access: u32,
        share_mode: u32,
        security_attrs: *const SECURITY_ATTRIBUTES,
        creation_disposition: u32,
        flags_and_attrs: u32,
        template_file: HANDLE,
    ) -> HANDLE {
        let Some(detour) = CREATE_FILE_W_HOOK.get() else {
            return HANDLE(std::ptr::null_mut());
        };
        if let Some(orig) = pcwstr_to_string(file_name) {
            if let Some(redirected) = redirect_saved_path(&orig) {
                let wide = to_wide_null(&redirected);
                return detour.call(
                    PCWSTR(wide.as_ptr()),
                    desired_access,
                    share_mode,
                    security_attrs,
                    creation_disposition,
                    flags_and_attrs,
                    template_file,
                );
            }
        }
        detour.call(
            file_name,
            desired_access,
            share_mode,
            security_attrs,
            creation_disposition,
            flags_and_attrs,
            template_file,
        )
    }

    pub unsafe fn install() -> usize {
        let mut installed = 0usize;
        let Ok(kernel32) = GetModuleHandleA(PCSTR(b"kernel32.dll\0".as_ptr())) else {
            return 0;
        };

        if let Some(addr) = GetProcAddress(kernel32, PCSTR(b"CreateMutexW\0".as_ptr())) {
            let target: CreateMutexWFn = std::mem::transmute(addr);
            if let Ok(detour) = GenericDetour::new(target, hooked_create_mutex_w) {
                if detour.enable().is_ok() {
                    let _ = CREATE_MUTEX_W_HOOK.set(detour);
                    installed += 1;
                }
            }
        }
        if let Some(addr) = GetProcAddress(kernel32, PCSTR(b"CreateMutexExW\0".as_ptr())) {
            let target: CreateMutexExWFn = std::mem::transmute(addr);
            if let Ok(detour) = GenericDetour::new(target, hooked_create_mutex_ex_w) {
                if detour.enable().is_ok() {
                    let _ = CREATE_MUTEX_EX_W_HOOK.set(detour);
                    installed += 1;
                }
            }
        }
        if let Some(addr) = GetProcAddress(kernel32, PCSTR(b"OpenMutexW\0".as_ptr())) {
            let target: OpenMutexWFn = std::mem::transmute(addr);
            if let Ok(detour) = GenericDetour::new(target, hooked_open_mutex_w) {
                if detour.enable().is_ok() {
                    let _ = OPEN_MUTEX_W_HOOK.set(detour);
                    installed += 1;
                }
            }
        }
        if let Some(addr) = GetProcAddress(kernel32, PCSTR(b"CreateFileW\0".as_ptr())) {
            let target: CreateFileWFn = std::mem::transmute(addr);
            if let Ok(detour) = GenericDetour::new(target, hooked_create_file_w) {
                if detour.enable().is_ok() {
                    let _ = CREATE_FILE_W_HOOK.set(detour);
                    installed += 1;
                }
            }
        }

        let _ = std::ptr::null::<c_void>();
        installed
    }
}
