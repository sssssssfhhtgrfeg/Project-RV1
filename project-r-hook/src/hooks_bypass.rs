#[cfg(windows)]
pub mod win {
    use crate::hooks_network::win::pattern_scan_module;
    use retour::GenericDetour;
    use std::ffi::{c_int, c_void};
    use std::sync::OnceLock;
    use windows::core::PCSTR;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows::Win32::System::Memory::{VirtualProtect, PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS};

    type EosGenericRetFn = unsafe extern "C" fn(*mut c_void, *const c_void) -> c_int;
    type VerifyChunkSigFn = unsafe extern "C" fn(*const c_void, *const c_void, *const c_void) -> u8;

    static EOS_AC_BEGIN_HOOK: OnceLock<GenericDetour<EosGenericRetFn>> = OnceLock::new();
    static EOS_AC_ADD_MOD_HOOK: OnceLock<GenericDetour<EosGenericRetFn>> = OnceLock::new();
    static IOSTORE_SIG_HOOK: OnceLock<GenericDetour<VerifyChunkSigFn>> = OnceLock::new();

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

    unsafe fn patch_ret_true(addr: *mut u8) -> bool {
        let mut old_prot = PAGE_PROTECTION_FLAGS(0);
        if VirtualProtect(addr as *const c_void, 4, PAGE_EXECUTE_READWRITE, &mut old_prot).is_ok() {
            // mov al, 1; ret
            *addr = 0xB0;
            *addr.add(1) = 0x01;
            *addr.add(2) = 0xC3;
            let _ = VirtualProtect(addr as *const c_void, 4, old_prot, &mut old_prot);
            return true;
        }
        false
    }

    pub unsafe fn install() -> usize {
        let mut count = 0usize;

        if let Ok(eos_mod) = GetModuleHandleA(PCSTR(b"EOSSDK-Win64-Shipping.dll\0".as_ptr())) {
            if let Some(addr) =
                GetProcAddress(eos_mod, PCSTR(b"EOS_AntiCheatClient_BeginSession\0".as_ptr()))
            {
                let target: EosGenericRetFn = std::mem::transmute(addr);
                if let Ok(detour) = GenericDetour::new(target, stub_eos_success) {
                    if detour.enable().is_ok() {
                        let _ = EOS_AC_BEGIN_HOOK.set(detour);
                        count += 1;
                    }
                }
            }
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

        // Generic AOB IoStore/.pak signature patching is opt-in only to avoid false-positive prologue hooks.
        let allow_aob_fallback = std::env::var("PROJECTR_ENABLE_AOB_SIG_FALLBACK")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if allow_aob_fallback {
            if let Ok(exe_mod) = GetModuleHandleA(PCSTR::null()) {
                let sig_patterns: [&[Option<u8>]; 2] = [
                    // UE5 FIoStoreTocResource / FPakSignatureFile check
                    &[
                        Some(0x48), Some(0x89), Some(0x5C), Some(0x24), Some(0x08),
                        Some(0x48), Some(0x89), Some(0x74), Some(0x24), Some(0x10),
                        Some(0x57), Some(0x48), Some(0x83), Some(0xEC),
                    ],
                    // UE4 FPakPlatformFile signature verification prologue
                    &[
                        Some(0x40), Some(0x55), Some(0x56), Some(0x57),
                        Some(0x41), Some(0x56), Some(0x48), Some(0x8D),
                        Some(0x6C), Some(0x24), Some(0xD9),
                    ],
                ];

                for pat in sig_patterns {
                    if let Some(found) = pattern_scan_module(exe_mod, pat) {
                        let target: VerifyChunkSigFn = std::mem::transmute(found);
                        if let Ok(detour) = GenericDetour::new(target, stub_signature_valid) {
                            if detour.enable().is_ok() {
                                let _ = IOSTORE_SIG_HOOK.set(detour);
                                count += 1;
                                break;
                            }
                        } else if patch_ret_true(found as *mut u8) {
                            count += 1;
                            break;
                        }
                    }
                }
            }
        }

        count
    }
}
