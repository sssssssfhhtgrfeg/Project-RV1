//! Bounded block decompression for `.pak`, `.utoc` and `.ucas` payloads.
//!
//! Pure Rust is the primary path on every target (x86_64 AMD/Intel, aarch64,
//! Windows, Linux, macOS, Android, iOS and consoles). Native desktop Oodle is
//! optional acceleration only: the library must sit in the build's binary
//! folder, every length is checked first, and any failure falls back to the
//! pure-Rust decoder.

use std::fmt;
use std::io::Read;
use std::path::Path;

/// Hard cap for one allocated decompression block (256 MiB).
pub const MAX_BLOCK_SIZE: u64 = 256 * 1024 * 1024;
pub(crate) const MAX_BLOCK_SIZE_USIZE: usize = 256 * 1024 * 1024;

/// Compression methods used by Unreal Engine containers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompressionMethod {
    None,
    Zlib,
    Gzip,
    Lz4,
    Oodle,
}

impl CompressionMethod {
    /// Parse a fixed-width container codec name. Unknown names return `None`
    /// so the scanner can log and skip that single entry.
    pub fn parse_name(name: &str) -> Option<Self> {
        let trimmed = name.trim_matches('\0').trim();
        if trimmed.is_empty() {
            return None;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower == "none" || lower == "uncompressed" {
            return Some(Self::None);
        }
        if lower == "zlib" || lower == "zlibcompressed" {
            return Some(Self::Zlib);
        }
        if lower == "gzip" || lower == "gzipcompressed" {
            return Some(Self::Gzip);
        }
        if lower == "lz4" || lower == "lz4compressed" || lower == "lz4hc" {
            return Some(Self::Lz4);
        }
        if lower == "oodle"
            || lower == "oodlecompressed"
            || lower == "kraken"
            || lower == "mermaid"
            || lower == "selkie"
            || lower == "leviathan"
            || lower == "hydra"
        {
            return Some(Self::Oodle);
        }
        None
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Zlib => "Zlib",
            Self::Gzip => "Gzip",
            Self::Lz4 => "LZ4",
            Self::Oodle => "Oodle",
        }
    }
}

/// Typed block decompression error. No error path panics or allocates without
/// a cap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockError {
    TooLarge {
        requested: u64,
        limit: u64,
    },
    SizeMismatch {
        expected: usize,
        actual: usize,
    },
    Truncated {
        expected: usize,
        actual: usize,
    },
    AllocationFailed {
        requested: usize,
    },
    InvalidInput {
        detail: String,
    },
    Codec {
        method: &'static str,
        detail: String,
    },
}

impl fmt::Display for BlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { requested, limit } => {
                write!(f, "block size {requested} exceeds limit {limit}")
            }
            Self::SizeMismatch { expected, actual } => {
                write!(f, "decoded size {actual} does not match expected {expected}")
            }
            Self::Truncated { expected, actual } => {
                write!(f, "truncated stream: decoded {actual} of {expected} bytes")
            }
            Self::AllocationFailed { requested } => {
                write!(f, "cannot allocate {requested} bytes for output")
            }
            Self::InvalidInput { detail } => write!(f, "invalid block input: {detail}"),
            Self::Codec { method, detail } => write!(f, "{method} decompression failed: {detail}"),
        }
    }
}

impl std::error::Error for BlockError {}

/// Decompress one bounded block with the requested codec.
///
/// `expected_uncompressed_len` is a `u64` because archive headers can claim
/// `u64::MAX`. Values above [`MAX_BLOCK_SIZE`] fail before any allocation.
pub fn decompress_block(
    method: CompressionMethod,
    src: &[u8],
    expected_uncompressed_len: u64,
) -> Result<Vec<u8>, BlockError> {
    decompress_block_with_library_dir(method, src, expected_uncompressed_len, None)
}

/// Same as [`decompress_block`], with an explicit native-library search folder.
/// The scanner calls [`decompress_block`]; tests use this to simulate a missing
/// or invalid native library without changing the process environment.
pub fn decompress_block_with_library_dir(
    method: CompressionMethod,
    src: &[u8],
    expected_uncompressed_len: u64,
    native_dir: Option<&Path>,
) -> Result<Vec<u8>, BlockError> {
    if expected_uncompressed_len > MAX_BLOCK_SIZE {
        return Err(BlockError::TooLarge {
            requested: expected_uncompressed_len,
            limit: MAX_BLOCK_SIZE,
        });
    }
    if src.len() as u64 > MAX_BLOCK_SIZE {
        return Err(BlockError::TooLarge {
            requested: src.len() as u64,
            limit: MAX_BLOCK_SIZE,
        });
    }
    let expected = usize::try_from(expected_uncompressed_len).map_err(|_| BlockError::TooLarge {
        requested: expected_uncompressed_len,
        limit: MAX_BLOCK_SIZE,
    })?;
    if expected == 0 {
        if src.is_empty() {
            return Ok(Vec::new());
        }
        return Err(BlockError::InvalidInput {
            detail: "non-empty compressed block claims zero uncompressed size".to_string(),
        });
    }
    if expected > MAX_BLOCK_SIZE_USIZE {
        return Err(BlockError::TooLarge {
            requested: expected as u64,
            limit: MAX_BLOCK_SIZE,
        });
    }
    match method {
        CompressionMethod::None => decode_stored(src, expected),
        CompressionMethod::Zlib => {
            let mut decoder = flate2::read::ZlibDecoder::new(src);
            decode_reader(&mut decoder, expected, "Zlib")
        }
        CompressionMethod::Gzip => {
            let mut decoder = flate2::read::GzDecoder::new(src);
            decode_reader(&mut decoder, expected, "Gzip")
        }
        CompressionMethod::Lz4 => decode_lz4(src, expected),
        CompressionMethod::Oodle => decode_oodle(src, expected, native_dir),
    }
}

fn alloc_output(len: usize) -> Result<Vec<u8>, BlockError> {
    if len > MAX_BLOCK_SIZE_USIZE {
        return Err(BlockError::TooLarge {
            requested: len as u64,
            limit: MAX_BLOCK_SIZE,
        });
    }
    let mut out: Vec<u8> = Vec::new();
    out.try_reserve_exact(len)
        .map_err(|_| BlockError::AllocationFailed { requested: len })?;
    out.resize(len, 0);
    Ok(out)
}

fn decode_stored(src: &[u8], expected: usize) -> Result<Vec<u8>, BlockError> {
    if src.len() != expected {
        return Err(BlockError::SizeMismatch {
            expected,
            actual: src.len(),
        });
    }
    let mut out = alloc_output(expected)?;
    out.copy_from_slice(src);
    Ok(out)
}

fn decode_reader<R: Read>(
    reader: &mut R,
    expected: usize,
    method: &'static str,
) -> Result<Vec<u8>, BlockError> {
    let mut out = alloc_output(expected)?;
    let mut filled = 0usize;
    while filled < expected {
        let remaining = out.get_mut(filled..).ok_or(BlockError::InvalidInput {
            detail: "output cursor left bounds".to_string(),
        })?;
        match reader.read(remaining) {
            Ok(0) => {
                return Err(BlockError::Truncated {
                    expected,
                    actual: filled,
                });
            }
            Ok(read) => {
                filled = filled.checked_add(read).ok_or(BlockError::InvalidInput {
                    detail: "decoded length overflow".to_string(),
                })?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => {
                return Err(BlockError::Codec {
                    method,
                    detail: error.to_string(),
                });
            }
        }
    }
    let mut probe = [0u8; 1];
    match reader.read(&mut probe) {
        Ok(0) => Ok(out),
        Ok(_) => Err(BlockError::SizeMismatch {
            expected,
            actual: expected.saturating_add(1),
        }),
        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => Ok(out),
        Err(error) => Err(BlockError::Codec {
            method,
            detail: error.to_string(),
        }),
    }
}

fn decode_lz4(src: &[u8], expected: usize) -> Result<Vec<u8>, BlockError> {
    let mut out = alloc_output(expected)?;
    let decoded = lz4_flex::block::decompress_into(src, &mut out).map_err(|error| {
        BlockError::Codec {
            method: "LZ4",
            detail: error.to_string(),
        }
    })?;
    if decoded != expected {
        return Err(BlockError::SizeMismatch {
            expected,
            actual: decoded,
        });
    }
    Ok(out)
}

fn decode_oodle(
    src: &[u8],
    expected: usize,
    native_dir: Option<&Path>,
) -> Result<Vec<u8>, BlockError> {
    if let Some(out) = native::try_decompress(src, expected, native_dir) {
        return Ok(out);
    }
    // Pure-Rust Kraken/Mermaid/Selkie/Leviathan decoder. `oozextract` is safe
    // by default (the optional SIMD feature that uses intrinsics stays off).
    // The guard turns any internal panic into a clean entry-level error.
    let mut out = alloc_output(expected)?;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut extractor = oozextract::Extractor::new();
        extractor.read_from_slice(src, &mut out)
    }));
    match result {
        Ok(Ok(written)) if written == expected => Ok(out),
        Ok(Ok(written)) => Err(BlockError::SizeMismatch {
            expected,
            actual: written,
        }),
        Ok(Err(error)) => Err(BlockError::Codec {
            method: "Oodle",
            detail: error.to_string(),
        }),
        Err(_) => Err(BlockError::Codec {
            method: "Oodle",
            detail: "pure-Rust Oodle decoder panicked".to_string(),
        }),
    }
}

#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
mod native {
    use super::MAX_BLOCK_SIZE_USIZE;
    use libloading::Library;
    use std::collections::BTreeMap;
    use std::ffi::c_void;
    use std::os::raw::c_int;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, OnceLock};

    type OodleDecompressFn = unsafe extern "C" fn(
        comp_buf: *const c_void,
        comp_buf_size: isize,
        raw_buf: *mut c_void,
        raw_len: isize,
        fuzz_safe: c_int,
        check_crc: c_int,
        verbosity: c_int,
        dec_buf_base: *mut c_void,
        dec_buf_size: isize,
        fp_callback: *mut c_void,
        callback_user_data: *mut c_void,
        decoder_memory: *mut c_void,
        decoder_memory_size: isize,
        thread_phase: c_int,
    ) -> isize;

    struct LoadedOodle {
        _library: Library,
        decompress: OodleDecompressFn,
    }

    // The function pointer and the loaded library handle are used only behind
    // the cache mutex and the FFI guard in `try_decompress`.
    unsafe impl Send for LoadedOodle {}
    unsafe impl Sync for LoadedOodle {}

    fn cache() -> &'static Mutex<BTreeMap<PathBuf, Option<Arc<LoadedOodle>>>> {
        static CACHE: OnceLock<Mutex<BTreeMap<PathBuf, Option<Arc<LoadedOodle>>>>> = OnceLock::new();
        CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
    }

    fn default_library_dir() -> Option<PathBuf> {
        if let Ok(raw) = std::env::var("PROJECTR_OODLE_LIB_DIR") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
        let exe = std::env::current_exe().ok()?;
        let parent = exe.parent()?;
        Some(parent.to_path_buf())
    }

    fn candidate_paths(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        #[cfg(target_os = "windows")]
        {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if name.starts_with("oo2core_") && name.ends_with("_win64.dll") {
                        let path = entry.path();
                        if path.is_file() {
                            out.push(path);
                        }
                    }
                }
                out.sort();
                out.truncate(8);
            }
        }
        #[cfg(target_os = "linux")]
        {
            let path = dir.join("liboo2corelinux64.so");
            if path.is_file() {
                out.push(path);
            }
        }
        #[cfg(target_os = "macos")]
        {
            let path = dir.join("liboo2coremac64.dylib");
            if path.is_file() {
                out.push(path);
            }
        }
        out
    }

    fn load_from_dir(dir: &Path) -> Option<Arc<LoadedOodle>> {
        for path in candidate_paths(dir) {
            let Ok(library) = (unsafe { Library::new(&path) }) else {
                continue;
            };
            let symbol = unsafe { library.get::<OodleDecompressFn>(b"OodleLZ_Decompress\0") };
            let Ok(symbol) = symbol else {
                continue;
            };
            let decompress = *symbol;
            return Some(Arc::new(LoadedOodle {
                _library: library,
                decompress,
            }));
        }
        None
    }

    fn load(dir: &Path) -> Option<Arc<LoadedOodle>> {
        let mut guard = cache()
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(cached) = guard.get(dir) {
            return cached.clone();
        }
        let loaded = load_from_dir(dir);
        guard.insert(dir.to_path_buf(), loaded.clone());
        loaded
    }

    pub(super) fn try_decompress(
        src: &[u8],
        expected: usize,
        explicit_dir: Option<&Path>,
    ) -> Option<Vec<u8>> {
        if src.is_empty() || expected == 0 {
            return None;
        }
        if src.len() > MAX_BLOCK_SIZE_USIZE || expected > MAX_BLOCK_SIZE_USIZE {
            return None;
        }
        // Both lengths must fit in `isize` and in `c_int` before FFI.
        if src.len() > c_int::MAX as usize || expected > c_int::MAX as usize {
            return None;
        }
        if src.len() > isize::MAX as usize || expected > isize::MAX as usize {
            return None;
        }
        let dir = explicit_dir
            .map(Path::to_path_buf)
            .or_else(default_library_dir)?;
        let loaded = load(&dir)?;
        let src_len = isize::try_from(src.len()).ok()?;
        let dst_len = isize::try_from(expected).ok()?;
        let mut out: Vec<u8> = Vec::new();
        out.try_reserve_exact(expected).ok()?;
        out.resize(expected, 0);
        let src_ptr = src.as_ptr();
        let dst_ptr = out.as_mut_ptr();
        if src_ptr.is_null() || dst_ptr.is_null() {
            return None;
        }
        // Oodle fuzz-safe=1, check-crc=0, verbosity=0, thread-phase=All(3).
        let result = catch_unwind(AssertUnwindSafe(|| unsafe {
            (loaded.decompress)(
                src_ptr.cast::<c_void>(),
                src_len,
                dst_ptr.cast::<c_void>(),
                dst_len,
                1,
                0,
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                3,
            )
        }));
        match result {
            Ok(returned) if returned >= 0 && usize::try_from(returned).ok() == Some(expected) => {
                Some(out)
            }
            Ok(_) | Err(_) => None,
        }
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
mod native {
    use std::path::Path;

    pub(super) fn try_decompress(
        _src: &[u8],
        _expected: usize,
        _explicit_dir: Option<&Path>,
    ) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod tests {
    use super::*;
    use std::io::Write;

    fn kraken_fixture() -> &'static [u8] {
        include_bytes!("../../tests/fixtures/oodle_kraken_single_symbol.ooz")
    }

    fn mermaid_fixture() -> &'static [u8] {
        include_bytes!("../../tests/fixtures/oodle_mermaid_xml_block.ooz")
    }

    fn mermaid_expected() -> &'static [u8] {
        include_bytes!("../../tests/fixtures/oodle_mermaid_xml_block.expected")
    }

    #[test]
    fn empty_and_truncated_blocks_return_errors_without_panicking() {
        for method in [
            CompressionMethod::None,
            CompressionMethod::Zlib,
            CompressionMethod::Gzip,
            CompressionMethod::Lz4,
            CompressionMethod::Oodle,
        ] {
            assert_eq!(decompress_block(method, &[], 0).unwrap(), Vec::<u8>::new());
            let err = decompress_block(method, &[0x78], 64).unwrap_err();
            assert!(matches!(
                err,
                BlockError::InvalidInput { .. }
                    | BlockError::Truncated { .. }
                    | BlockError::Codec { .. }
                    | BlockError::SizeMismatch { .. }
            ));
        }
        assert!(matches!(
            decompress_block(CompressionMethod::Zlib, &[0x78, 0x9c], 128),
            Err(BlockError::Truncated { .. } | BlockError::Codec { .. })
        ));
        assert!(matches!(
            decompress_block(CompressionMethod::None, &[1, 2, 3], 4),
            Err(BlockError::SizeMismatch { .. })
        ));
    }

    #[test]
    fn huge_uncompressed_size_is_rejected_before_allocation() {
        for method in [
            CompressionMethod::None,
            CompressionMethod::Zlib,
            CompressionMethod::Gzip,
            CompressionMethod::Lz4,
            CompressionMethod::Oodle,
        ] {
            assert!(matches!(
                decompress_block(method, &[0u8; 16], u64::MAX),
                Err(BlockError::TooLarge { .. })
            ));
            assert!(matches!(
                decompress_block(method, &[0u8; 16], MAX_BLOCK_SIZE + 1),
                Err(BlockError::TooLarge { .. })
            ));
        }
    }

    #[test]
    fn zlib_and_gzip_roundtrip() {
        let payload = b"Project R safe archive block payload, repeated. ".repeat(40);
        let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        zlib.write_all(&payload).unwrap();
        let zlib_bytes = zlib.finish().unwrap();
        let decoded = decompress_block(
            CompressionMethod::Zlib,
            &zlib_bytes,
            payload.len() as u64,
        )
        .unwrap();
        assert_eq!(decoded, payload);

        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(&payload).unwrap();
        let gzip_bytes = gzip.finish().unwrap();
        let decoded =
            decompress_block(CompressionMethod::Gzip, &gzip_bytes, payload.len() as u64).unwrap();
        assert_eq!(decoded, payload);

        let truncated = zlib_bytes.get(..zlib_bytes.len() / 2).unwrap();
        assert!(decompress_block(
            CompressionMethod::Zlib,
            truncated,
            payload.len() as u64
        )
        .is_err());
    }

    #[test]
    fn lz4_roundtrip() {
        let payload = b"Project R LZ4 block payload".repeat(20);
        let compressed = lz4_flex::block::compress(&payload);
        let decoded =
            decompress_block(CompressionMethod::Lz4, &compressed, payload.len() as u64).unwrap();
        assert_eq!(decoded, payload);
        let bad = compressed.get(..3).unwrap();
        assert!(decompress_block(CompressionMethod::Lz4, bad, payload.len() as u64).is_err());
    }

    #[test]
    fn oodle_kraken_and_mermaid_fixtures_decode_pure_rust() {
        let no_native = std::env::temp_dir().join(format!(
            "projectr_no_native_{}",
            uuid::Uuid::new_v4()
        ));
        let kraken = decompress_block_with_library_dir(
            CompressionMethod::Oodle,
            kraken_fixture(),
            100,
            Some(&no_native),
        )
        .unwrap();
        assert_eq!(kraken, vec![b'A'; 100]);

        let expected = mermaid_expected();
        let mermaid = decompress_block_with_library_dir(
            CompressionMethod::Oodle,
            mermaid_fixture(),
            expected.len() as u64,
            Some(&no_native),
        )
        .unwrap();
        assert_eq!(mermaid, expected);
    }

    #[test]
    fn missing_or_invalid_native_library_falls_back_to_pure_oodle() {
        let dir = std::env::temp_dir().join(format!(
            "projectr_bad_oodle_dll_{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let fake_name = if cfg!(target_os = "windows") {
            "oo2core_9_win64.dll"
        } else if cfg!(target_os = "macos") {
            "liboo2coremac64.dylib"
        } else {
            "liboo2corelinux64.so"
        };
        std::fs::write(dir.join(fake_name), b"not a valid shared library").unwrap();
        let decoded = decompress_block_with_library_dir(
            CompressionMethod::Oodle,
            kraken_fixture(),
            100,
            Some(&dir),
        )
        .unwrap();
        assert_eq!(decoded, vec![b'A'; 100]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
