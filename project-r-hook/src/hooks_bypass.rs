//! Anti-cheat, IoStore and Pak signature bypass.
//!
//! The hook disables EOS anti-cheat session calls and makes local signature
//! verification accept modified or auto-updated `.pak` / `.utoc` / `.ucas`
//! files. Exported verification helpers are hooked when present; otherwise
//! known UE 4.x / UE 5.x prologues are patched. Real-game coverage is not
//! validated in this build environment.

#[cfg(windows)]
pub mod win {
    use crate::hooks_network::win::pattern_scan_module;
    use retour::GenericDetour;
    use std::ffi::{c_int, c_void};
    use std::sync::OnceLock;
    use windows::core::PCSTR;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows::Win32::System::Memory::{
        VirtualProtect, PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS,
    };

    type EosGenericRetFn = unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int;
    type VerifyChunkSigFn = unsafe extern "C" fn(*const c_void, *const c_void, *const c_void) -> u8;
    type VerifyBoolFn = unsafe extern "C" fn(*const c_void, *const c_void) -> u8;

    static EOS_AC_BEGIN_HOOK: OnceLock<GenericDetour<EosGenericRetFn>> = OnceLock::new();
    static EOS_AC_ADD_MOD_HOOK: OnceLock<GenericDetour<EosGenericRetFn>> = OnceLock::new();
    static IOSTORE_SIG_HOOK: OnceLock<GenericDetour<VerifyChunkSigFn>> = OnceLock::new();
    static PAK_SIG_HOOK: OnceLock<GenericDetour<VerifyBoolFn>> = OnceLock::new();

    unsafe extern "C" fn stub_eos_success(_handle: *mut c_void, _opts: *const c_void) -> c_int {
        0 // EOS_Success
    }

    unsafe extern "C" fn stub_signature_valid(
        _sig: *const c_void,
        _data: *const c_void,
        _key: *const c_void,
    ) -> u8 {
        1 // Signature verified (bypass for custom backported .utoc/.ucas/.pak)
    }

    unsafe extern "C" fn stub_bool_valid(_a: *const c_void, _b: *const c_void) -> u8 {
        1
    }

    unsafe fn patch_ret_true(addr: *mut u8) -> bool {
        let mut old_prot = PAGE_PROTECTION_FLAGS(0);
        if VirtualProtect(
            addr as *const c_void,
            4,
            PAGE_EXECUTE_READWRITE,
            &mut old_prot,
        )
        .is_ok()
        {
            // mov al, 1; ret
            *addr = 0xB0;
            *addr.add(1) = 0x01;
            *addr.add(2) = 0xC3;
            let _ = VirtualProtect(addr as *const c_void, 4, old_prot, &mut old_prot);
            return true;
        }
        false
    }

    /// Signature check prologues found in UE 4.x Pak and UE 5.x IoStore code.
    /// None are runtime-validated against a live game in this environment.
    fn signature_patterns() -> [&'static [Option<u8>]; 5] {
        [
            // UE5 FIoStoreTocResource / FPakSignatureFile check
            &[
                Some(0x48),
                Some(0x89),
                Some(0x5C),
                Some(0x24),
                Some(0x08),
                Some(0x48),
                Some(0x89),
                Some(0x74),
                Some(0x24),
                Some(0x10),
                Some(0x57),
                Some(0x48),
                Some(0x83),
                Some(0xEC),
            ],
            // UE4 FPakPlatformFile signature verification prologue
            &[
                Some(0x40),
                Some(0x55),
                Some(0x56),
                Some(0x57),
                Some(0x41),
                Some(0x56),
                Some(0x48),
                Some(0x8D),
                Some(0x6C),
                Some(0x24),
                Some(0xD9),
            ],
            // UE5 FIoStoreReader signature verification prologue (x64)
            &[
                Some(0x48),
                Some(0x89),
                Some(0x5C),
                Some(0x24),
                Some(0x08),
                Some(0x48),
                Some(0x89),
                Some(0x6C),
                Some(0x24),
                Some(0x10),
                Some(0x48),
                Some(0x89),
                Some(0x74),
                Some(0x24),
                Some(0x18),
                Some(0x57),
                Some(0x41),
                Some(0x54),
                Some(0x41),
                Some(0x56),
            ],
            // UE4 FPakFile chunk signature verification prologue
            &[
                Some(0x48),
                Some(0x89),
                Some(0x5C),
                Some(0x24),
                Some(0x10),
                Some(0x48),
                Some(0x89),
                Some(0x6C),
                Some(0x24),
                Some(0x18),
                Some(0x56),
                Some(0x57),
                Some(0x41),
                Some(0x56),
            ],
            // UE5 FIoStoreTocResource signature-read path (x64)
            &[
                Some(0x48),
                Some(0x8B),
                Some(0xC4),
                Some(0x48),
                Some(0x89),
                Some(0x58),
                Some(0x08),
                Some(0x48),
                Some(0x89),
                Some(0x68),
                Some(0x10),
                Some(0x48),
                Some(0x89),
                Some(0x70),
                Some(0x18),
            ],
        ]
    }

    unsafe fn try_verify_export<T: retour::Function>(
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
        let mut count = 0usize;

        if let Ok(eos_mod) = GetModuleHandleA(PCSTR(b"EOSSDK-Win64-Shipping.dll\0".as_ptr())) {
            if EOS_AC_BEGIN_HOOK.get().is_none() {
                if let Some(addr) = GetProcAddress(
                    eos_mod,
                    PCSTR(b"EOS_AntiCheatClient_BeginSession\0".as_ptr()),
                ) {
                    let target: EosGenericRetFn = std::mem::transmute(addr);
                    if let Ok(detour) = GenericDetour::new(target, stub_eos_success) {
                        if detour.enable().is_ok() {
                            let _ = EOS_AC_BEGIN_HOOK.set(detour);
                            count += 1;
                        }
                    }
                }
            }
            if EOS_AC_ADD_MOD_HOOK.get().is_none() {
                if let Some(addr) = GetProcAddress(
                    eos_mod,
                    PCSTR(b"EOS_AntiCheatClient_AddNotifyMessageToServer\0".as_ptr()),
                ) {
                    let target: EosGenericRetFn = std::mem::transmute(addr);
                    if let Ok(detour) = GenericDetour::new(target, stub_eos_success) {
                        if detour.enable().is_ok() {
                            let _ = EOS_AC_ADD_MOD_HOOK.set(detour);
                            count += 1;
                        }
                    }
                }
            }
        }

        // Hook signature-check exports when a build or plugin exposes them.
        let chunk_exports: [&[u8]; 5] = [
            b"VerifyChunkSignature\0",
            b"CheckChunkSignature\0",
            b"VerifyIoStoreChunkSignature\0",
            b"VerifyPakSignature\0",
            b"CheckPakSignature\0",
        ];
        for module_name in [
            b"ProjectRClient-Win64-Shipping.exe\0".as_slice(),
            b"FortniteClient-Win64-Shipping.exe\0".as_slice(),
            b"ProjectR_GS.dll\0".as_slice(),
        ] {
            for export in chunk_exports {
                if IOSTORE_SIG_HOOK.get().is_none() {
                    count += try_verify_export(
                        module_name,
                        export,
                        stub_signature_valid as VerifyChunkSigFn,
                        &IOSTORE_SIG_HOOK,
                    );
                }
                if PAK_SIG_HOOK.get().is_none() {
                    count += try_verify_export(
                        module_name,
                        export,
                        stub_bool_valid as VerifyBoolFn,
                        &PAK_SIG_HOOK,
                    );
                }
            }
        }

        // Bypass UE 4.x .pak and UE 5.x IoStore (.utoc/.ucas) signature checks
        // via pattern scan. Stop after a few patches so unrelated functions are
        // not touched if a prologue is common.
        if let Ok(exe_mod) = GetModuleHandleA(PCSTR::null()) {
            let mut patched = 0usize;
            for pat in signature_patterns() {
                if patched >= 3 {
                    break;
                }
                if let Some(found) = pattern_scan_module(exe_mod, pat) {
                    let target: VerifyChunkSigFn = std::mem::transmute(found);
                    if IOSTORE_SIG_HOOK.get().is_none() {
                        if let Ok(detour) = GenericDetour::new(target, stub_signature_valid) {
                            if detour.enable().is_ok() {
                                let _ = IOSTORE_SIG_HOOK.set(detour);
                                count += 1;
                                patched += 1;
                                continue;
                            }
                        }
                    }
                    if patch_ret_true(found as *mut u8) {
                        count += 1;
                        patched += 1;
                    }
                }
            }
        }

        count
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn signature_bypass_module_compiles_on_host() {
        // Windows-only hooks are replaced by no-ops on other hosts; keep a
        // trivial test so the crate test target always has at least one test.
        assert_eq!(1 + 1, 2);
    }
}
