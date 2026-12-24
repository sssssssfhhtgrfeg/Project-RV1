//! Bounded archive scanner for `.pak`, `.utoc` and `.ucas` containers.
//!
//! The scanner reads entry/chunk prefixes, decodes Zen package headers and
//! FName maps when present, extracts item IDs and printable strings, and skips
//! individual corrupt entries or blocks with a structured `tracing::warn!`
//! that carries the archive name and block offset.

use super::iostore::{IostoreArchive, MAX_CHUNK_PREFIX_BYTES};
use super::pak::{PakArchive, MAX_PAK_PREFIX_BYTES};
use super::zen::parse_zen_package_header;
use super::ArchiveError;
use std::path::{Path, PathBuf};

pub const MAX_SCAN_PREFIX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_SCAN_TOTAL_BYTES: usize = 512 * 1024 * 1024;
pub const MAX_SCAN_ITEMS: usize = 2_000_000;
pub const MAX_SCAN_WORK_UNITS: usize = 1_000_000;
pub const MIN_STRING_LEN: usize = 6;
pub const MAX_STRING_LEN: usize = 256;
pub const MAX_ZEN_NAMES_PER_CHUNK: usize = 4096;

const ITEM_ID_PREFIXES: [&str; 24] = [
    "CID_",
    "WID_",
    "AthenaCharacter",
    "AthenaPickaxe",
    "AthenaDance",
    "AthenaGlider",
    "AthenaBackpack",
    "AthenaSkyDiveContrail",
    "AthenaItemWrap",
    "AthenaMusicPack",
    "AthenaLoadingScreen",
    "AthenaSpray",
    "AthenaEmoji",
    "AthenaToy",
    "AthenaPetCarrier",
    "AthenaBanner",
    "HomebaseBanner",
    "FortWeapon",
    "FortAmmo",
    "FortResource",
    "FortTrap",
    "Recipe:",
    "/Game/Items/",
    "/Game/Athena/Items/",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArchiveContainer {
    #[default]
    Pak,
    Iostore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveItemKind {
    ItemId,
    String,
    Package,
    NameMap,
}

impl ArchiveItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ItemId => "item_id",
            Self::String => "string",
            Self::Package => "package",
            Self::NameMap => "name_map",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedItem {
    pub entry: String,
    pub kind: ArchiveItemKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveIssue {
    pub archive: PathBuf,
    pub entry: Option<String>,
    pub block_offset: Option<u64>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveScanOptions {
    pub chunk_prefix_bytes: usize,
    pub max_chunks: usize,
    pub max_entries: usize,
    pub max_total_bytes: usize,
    pub max_strings: usize,
    pub include_strings: bool,
    pub include_item_ids: bool,
    pub parse_zen: bool,
    /// Extra candidate paths or asset IDs used to resolve stripped path-hash
    /// `.pak` entries when no full directory index is present.
    pub extra_candidates: Vec<String>,
}

impl Default for ArchiveScanOptions {
    fn default() -> Self {
        Self {
            chunk_prefix_bytes: 4 * 1024 * 1024,
            max_chunks: 100_000,
            max_entries: 100_000,
            max_total_bytes: 256 * 1024 * 1024,
            max_strings: 500_000,
            include_strings: true,
            include_item_ids: true,
            parse_zen: true,
            extra_candidates: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ArchiveScanResult {
    pub archive: PathBuf,
    pub container: ArchiveContainer,
    pub chunks_scanned: usize,
    pub entries_scanned: usize,
    pub bytes_read: u64,
    pub skipped_entries: usize,
    /// Path-hash index entries that no candidate path could resolve.
    pub unmapped_hashed_entries: usize,
    pub items: Vec<ScannedItem>,
    pub issues: Vec<ArchiveIssue>,
    pub truncated: bool,
}

/// Scan one archive path. `.utoc` and `.ucas` are handled through the IoStore
/// reader; `.pak` uses the flat and path-hash readers.
pub fn scan_archive_path(
    path: &Path,
    keys: &[[u8; 32]],
    options: &ArchiveScanOptions,
) -> Result<ArchiveScanResult, ArchiveError> {
    validate_options(options)?;
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "pak" => scan_pak(path, keys, options),
        "utoc" => scan_utoc(path, keys, options),
        "ucas" => {
            let utoc = path.with_extension("utoc");
            if !utoc.is_file() {
                return Err(ArchiveError::invalid(
                    "archive scan",
                    "ucas has no matching utoc file",
                ));
            }
            scan_utoc(&utoc, keys, options)
        }
        _ => Err(ArchiveError::invalid(
            "archive scan",
            format!("unsupported archive extension .{extension}"),
        )),
    }
}

fn validate_options(options: &ArchiveScanOptions) -> Result<(), ArchiveError> {
    let prefix_limit = MAX_SCAN_PREFIX_BYTES
        .min(MAX_PAK_PREFIX_BYTES)
        .min(MAX_CHUNK_PREFIX_BYTES);
    if options.chunk_prefix_bytes > prefix_limit {
        return Err(ArchiveError::Bounds {
            field: "scan prefix bytes",
            value: options.chunk_prefix_bytes as u64,
            limit: prefix_limit as u64,
        });
    }
    if options.max_total_bytes > MAX_SCAN_TOTAL_BYTES {
        return Err(ArchiveError::Bounds {
            field: "scan total bytes",
            value: options.max_total_bytes as u64,
            limit: MAX_SCAN_TOTAL_BYTES as u64,
        });
    }
    if options.max_strings > MAX_SCAN_ITEMS {
        return Err(ArchiveError::Bounds {
            field: "scan max strings",
            value: options.max_strings as u64,
            limit: MAX_SCAN_ITEMS as u64,
        });
    }
    if options.max_chunks > MAX_SCAN_WORK_UNITS {
        return Err(ArchiveError::Bounds {
            field: "scan max chunks",
            value: options.max_chunks as u64,
            limit: MAX_SCAN_WORK_UNITS as u64,
        });
    }
    if options.max_entries > MAX_SCAN_WORK_UNITS {
        return Err(ArchiveError::Bounds {
            field: "scan max entries",
            value: options.max_entries as u64,
            limit: MAX_SCAN_WORK_UNITS as u64,
        });
    }
    Ok(())
}

fn archive_name(path: &Path) -> String {
    path.file_name()
        .and_then(|value| value.to_str())
        .map(|value| value.to_string())
        .unwrap_or_else(|| path.display().to_string())
}

fn remaining_budget(options: &ArchiveScanOptions, bytes_read: u64) -> usize {
    let total = u64::try_from(options.max_total_bytes).unwrap_or(u64::MAX);
    let remaining = total.saturating_sub(bytes_read);
    let capped = remaining.min(options.chunk_prefix_bytes as u64);
    usize::try_from(capped).unwrap_or(usize::MAX)
}

fn scan_pak(
    path: &Path,
    keys: &[[u8; 32]],
    options: &ArchiveScanOptions,
) -> Result<ArchiveScanResult, ArchiveError> {
    let archive = PakArchive::open_with_keys_and_seeds(path, keys, &options.extra_candidates)?;
    let archive_label = archive_name(path);
    let mut result = ArchiveScanResult {
        archive: path.to_path_buf(),
        container: ArchiveContainer::Pak,
        unmapped_hashed_entries: archive.unmapped_hashed_entries(),
        ..ArchiveScanResult::default()
    };
    for issue in archive.issues() {
        let block_offset = issue.block_offset;
        tracing::warn!(
            archive = %archive_label,
            block_offset = block_offset,
            error = %issue.detail,
            "skipping unreadable pak directory entry"
        );
        result.issues.push(ArchiveIssue {
            archive: path.to_path_buf(),
            entry: None,
            block_offset: Some(block_offset),
            message: issue.detail.clone(),
        });
        result.skipped_entries = result.skipped_entries.saturating_add(1);
    }
    for entry in archive.entries() {
        if result.entries_scanned >= options.max_entries
            || result.chunks_scanned >= options.max_chunks
        {
            result.truncated = true;
            break;
        }
        let budget = remaining_budget(options, result.bytes_read);
        if budget == 0 {
            result.truncated = true;
            break;
        }
        result.entries_scanned = result.entries_scanned.saturating_add(1);
        match archive.read_entry_prefix(entry, keys, budget) {
            Ok(prefix) => {
                result.chunks_scanned = result.chunks_scanned.saturating_add(1);
                result.bytes_read = result
                    .bytes_read
                    .saturating_add(u64::try_from(prefix.len()).unwrap_or(u64::MAX));
                scan_decoded_bytes(&prefix, &entry.path, options, &mut result);
            }
            Err(error) => {
                let block_offset = block_error_offset(&error);
                tracing::warn!(
                    archive = %archive_label,
                    block_offset = block_offset.unwrap_or(0),
                    entry = %entry.path,
                    error = %error,
                    "skipping corrupt archive entry"
                );
                result.issues.push(ArchiveIssue {
                    archive: path.to_path_buf(),
                    entry: Some(entry.path.clone()),
                    block_offset,
                    message: error.to_string(),
                });
                result.skipped_entries = result.skipped_entries.saturating_add(1);
            }
        }
    }
    Ok(result)
}

fn scan_utoc(
    path: &Path,
    keys: &[[u8; 32]],
    options: &ArchiveScanOptions,
) -> Result<ArchiveScanResult, ArchiveError> {
    let archive = IostoreArchive::open(path)?;
    let archive_label = archive_name(path);
    let mut result = ArchiveScanResult {
        archive: path.to_path_buf(),
        container: ArchiveContainer::Iostore,
        ..ArchiveScanResult::default()
    };
    let chunk_count = archive.chunks_len();
    for chunk_index in 0..chunk_count {
        if result.entries_scanned >= options.max_entries
            || result.chunks_scanned >= options.max_chunks
        {
            result.truncated = true;
            break;
        }
        let budget = remaining_budget(options, result.bytes_read);
        if budget == 0 {
            result.truncated = true;
            break;
        }
        result.entries_scanned = result.entries_scanned.saturating_add(1);
        let label = format!("chunk#{chunk_index}");
        match archive.read_chunk(chunk_index, keys, budget) {
            Ok(prefix) => {
                result.chunks_scanned = result.chunks_scanned.saturating_add(1);
                result.bytes_read = result
                    .bytes_read
                    .saturating_add(u64::try_from(prefix.len()).unwrap_or(u64::MAX));
                scan_decoded_bytes(&prefix, &label, options, &mut result);
            }
            Err(error) => {
                let block_offset = block_error_offset(&error);
                tracing::warn!(
                    archive = %archive_label,
                    block_offset = block_offset.unwrap_or(0),
                    chunk = chunk_index,
                    error = %error,
                    "skipping corrupt archive chunk"
                );
                result.issues.push(ArchiveIssue {
                    archive: path.to_path_buf(),
                    entry: Some(label),
                    block_offset,
                    message: error.to_string(),
                });
                result.skipped_entries = result.skipped_entries.saturating_add(1);
            }
        }
    }
    Ok(result)
}

fn block_error_offset(error: &ArchiveError) -> Option<u64> {
    match error {
        ArchiveError::Block { block_offset, .. } => Some(*block_offset),
        _ => None,
    }
}

fn scan_decoded_bytes(
    bytes: &[u8],
    entry_label: &str,
    options: &ArchiveScanOptions,
    result: &mut ArchiveScanResult,
) {
    if options.parse_zen {
        if let Ok(header) = parse_zen_package_header(bytes) {
            push_item(
                result,
                options,
                entry_label,
                ArchiveItemKind::Package,
                &header.package_name,
            );
            for name in header.names().iter().take(MAX_ZEN_NAMES_PER_CHUNK) {
                if result.items.len() >= options.max_strings {
                    break;
                }
                if is_item_id(name) {
                    if options.include_item_ids {
                        push_item(result, options, entry_label, ArchiveItemKind::ItemId, name);
                    }
                } else if options.include_strings {
                    push_item(result, options, entry_label, ArchiveItemKind::NameMap, name);
                }
            }
        }
    }
    if options.include_strings || options.include_item_ids {
        collect_ascii_runs(bytes, entry_label, options, result);
        collect_utf16_runs(bytes, entry_label, options, result);
    }
}

fn push_item(
    result: &mut ArchiveScanResult,
    options: &ArchiveScanOptions,
    entry: &str,
    kind: ArchiveItemKind,
    text: &str,
) {
    if result.items.len() >= options.max_strings {
        result.truncated = true;
        return;
    }
    result.items.push(ScannedItem {
        entry: entry.to_string(),
        kind,
        text: text.to_string(),
    });
}

fn is_item_id(text: &str) -> bool {
    ITEM_ID_PREFIXES
        .iter()
        .any(|prefix| text.starts_with(prefix))
}

fn collect_ascii_runs(
    bytes: &[u8],
    entry_label: &str,
    options: &ArchiveScanOptions,
    result: &mut ArchiveScanResult,
) {
    let mut start: Option<usize> = None;
    for (index, byte) in bytes.iter().copied().enumerate() {
        if (0x20..=0x7e).contains(&byte) {
            if start.is_none() {
                start = Some(index);
            }
        } else if let Some(run_start) = start.take() {
            push_ascii_run(bytes, run_start, index, entry_label, options, result);
        }
    }
    if let Some(run_start) = start {
        push_ascii_run(bytes, run_start, bytes.len(), entry_label, options, result);
    }
}

fn push_ascii_run(
    bytes: &[u8],
    start: usize,
    end: usize,
    entry_label: &str,
    options: &ArchiveScanOptions,
    result: &mut ArchiveScanResult,
) {
    let len = end.saturating_sub(start);
    if len < MIN_STRING_LEN {
        return;
    }
    let capped_end = end.min(start.saturating_add(MAX_STRING_LEN));
    let Some(slice) = bytes.get(start..capped_end) else {
        return;
    };
    let Ok(text) = std::str::from_utf8(slice) else {
        return;
    };
    let text = text.trim();
    if text.len() < MIN_STRING_LEN {
        return;
    }
    if is_item_id(text) {
        if options.include_item_ids {
            push_item(result, options, entry_label, ArchiveItemKind::ItemId, text);
        }
    } else if options.include_strings {
        push_item(result, options, entry_label, ArchiveItemKind::String, text);
    }
}

fn collect_utf16_runs(
    bytes: &[u8],
    entry_label: &str,
    options: &ArchiveScanOptions,
    result: &mut ArchiveScanResult,
) {
    let mut run: Vec<u8> = Vec::new();
    for unit in bytes.as_chunks::<2>().0 {
        let [low, high] = *unit;
        if high == 0 && (0x20..=0x7e).contains(&low) {
            if run.len() < MAX_STRING_LEN && run.try_reserve(1).is_ok() {
                run.push(low);
            }
        } else {
            flush_utf16_run(&run, entry_label, options, result);
            run.clear();
        }
    }
    flush_utf16_run(&run, entry_label, options, result);
}

fn flush_utf16_run(
    run: &[u8],
    entry_label: &str,
    options: &ArchiveScanOptions,
    result: &mut ArchiveScanResult,
) {
    if run.len() < MIN_STRING_LEN {
        return;
    }
    let Ok(text) = std::str::from_utf8(run) else {
        return;
    };
    let text = text.trim();
    if text.len() < MIN_STRING_LEN {
        return;
    }
    if is_item_id(text) {
        if options.include_item_ids {
            push_item(result, options, entry_label, ArchiveItemKind::ItemId, text);
        }
    } else if options.include_strings {
        push_item(result, options, entry_label, ArchiveItemKind::String, text);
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
    use crate::archive::pak::PAK_MAGIC;
    use std::io::Write;

    fn put_u32(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn put_u64(out: &mut Vec<u8>, value: u64) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn put_fstring(out: &mut Vec<u8>, value: &str) {
        let bytes = value.as_bytes();
        put_u32(out, (bytes.len() + 1) as u32);
        out.extend_from_slice(bytes);
        out.push(0);
    }

    fn put_slot(out: &mut Vec<u8>, name: &str) {
        let mut slot = [0u8; 32];
        let bytes = name.as_bytes();
        let len = bytes.len().min(31);
        slot[..len].copy_from_slice(&bytes[..len]);
        out.extend_from_slice(&slot);
    }

    fn inline_header(
        compressed_size: u64,
        uncompressed_size: u64,
        compression_index: u32,
        blocks: &[(u64, u64)],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        put_u64(&mut out, 0);
        put_u64(&mut out, compressed_size);
        put_u64(&mut out, uncompressed_size);
        put_u32(&mut out, compression_index);
        out.extend_from_slice(&[0u8; 20]);
        if compression_index != 0 {
            put_u32(&mut out, blocks.len() as u32);
            for (start, end) in blocks {
                put_u64(&mut out, *start);
                put_u64(&mut out, *end);
            }
        }
        out.push(0);
        put_u32(&mut out, 262_144);
        out
    }

    fn build_scan_pak() -> (Vec<u8>, usize) {
        let mut data = Vec::new();
        let mut records = Vec::new();
        let bad_payload = b"this zlib block will be corrupted".to_vec();
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&bad_payload).unwrap();
        let stored_bad = encoder.finish().unwrap();
        let bad_offset = data.len() as u64;
        let bad_header = inline_header(
            stored_bad.len() as u64,
            bad_payload.len() as u64,
            1,
            &[(73, 73 + stored_bad.len() as u64)],
        );
        data.extend_from_slice(&bad_header);
        let corrupt_at = data.len();
        data.extend_from_slice(&stored_bad);
        records.push(("bad.uasset".to_string(), bad_offset, bad_header));

        let good_payload = b"CID_123_TestHero WID_456_TestRifle".to_vec();
        let good_offset = data.len() as u64;
        let good_header =
            inline_header(good_payload.len() as u64, good_payload.len() as u64, 0, &[]);
        data.extend_from_slice(&good_header);
        data.extend_from_slice(&good_payload);
        records.push(("good.uasset".to_string(), good_offset, good_header));

        let index_offset = data.len() as u64;
        let mut index = Vec::new();
        put_fstring(&mut index, "../../../");
        put_u32(&mut index, records.len() as u32);
        for (name, offset, header) in &records {
            put_fstring(&mut index, name);
            let mut entry = header.clone();
            entry[0..8].copy_from_slice(&offset.to_le_bytes());
            index.extend_from_slice(&entry);
        }
        let index_size = index.len() as u64;
        let mut pak = data;
        pak.extend_from_slice(&index);
        pak.extend_from_slice(&[0u8; 16]);
        pak.push(0);
        put_u32(&mut pak, PAK_MAGIC);
        put_u32(&mut pak, 8);
        put_u64(&mut pak, index_offset);
        put_u64(&mut pak, index_size);
        pak.extend_from_slice(&[0u8; 20]);
        put_slot(&mut pak, "Zlib");
        put_slot(&mut pak, "Oodle");
        put_slot(&mut pak, "");
        put_slot(&mut pak, "");
        put_slot(&mut pak, "");
        pak[corrupt_at] ^= 0xff;
        (pak, corrupt_at)
    }

    #[test]
    fn scan_pak_skips_corrupt_entry_and_continues() {
        let dir = std::env::temp_dir().join(format!("projectr_scan_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pakchunk0-WindowsClient.pak");
        let (pak, corrupt_at) = build_scan_pak();
        std::fs::write(&path, &pak).unwrap();
        let result = scan_archive_path(&path, &[], &ArchiveScanOptions::default()).unwrap();
        assert_eq!(result.container, ArchiveContainer::Pak);
        assert_eq!(result.entries_scanned, 2);
        assert_eq!(result.chunks_scanned, 1);
        assert_eq!(result.skipped_entries, 1);
        assert_eq!(result.issues.len(), 1);
        assert_eq!(result.issues[0].block_offset, Some(corrupt_at as u64));
        assert!(result.issues[0].message.contains("block offset"));
        assert!(result
            .items
            .iter()
            .any(|item| item.kind == ArchiveItemKind::ItemId
                && item.text.contains("CID_123_TestHero")));

        let limited = ArchiveScanOptions {
            max_entries: 1,
            ..ArchiveScanOptions::default()
        };
        let result = scan_archive_path(&path, &[], &limited).unwrap();
        assert_eq!(result.entries_scanned, 1);
        assert!(result.truncated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn put_u40_be(out: &mut Vec<u8>, value: u64) {
        for shift in [32u32, 24, 16, 8, 0] {
            out.push(((value >> shift) & 0xff) as u8);
        }
    }

    fn put_u40_le(out: &mut Vec<u8>, value: u64) {
        for shift in [0u32, 8, 16, 24, 32] {
            out.push(((value >> shift) & 0xff) as u8);
        }
    }

    fn put_u24_le(out: &mut Vec<u8>, value: u32) {
        out.push((value & 0xff) as u8);
        out.push(((value >> 8) & 0xff) as u8);
        out.push(((value >> 16) & 0xff) as u8);
    }

    fn build_scan_utoc(chunks: &[(u64, u64)], blocks: &[(u64, u32, u32, u8)]) -> Vec<u8> {
        let mut toc = Vec::new();
        toc.extend_from_slice(b"-==--==--==--==-");
        toc.push(4);
        toc.push(0);
        toc.extend_from_slice(&0u16.to_le_bytes());
        toc.extend_from_slice(&144u32.to_le_bytes());
        toc.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
        toc.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
        toc.extend_from_slice(&12u32.to_le_bytes());
        toc.extend_from_slice(&1u32.to_le_bytes()); // one method name
        toc.extend_from_slice(&32u32.to_le_bytes());
        toc.extend_from_slice(&64u32.to_le_bytes()); // compression block size
        toc.extend_from_slice(&0u32.to_le_bytes());
        toc.extend_from_slice(&1u32.to_le_bytes());
        toc.extend_from_slice(&1u64.to_le_bytes());
        toc.extend_from_slice(&[0u8; 16]);
        toc.push(1); // compressed flag (not encrypted)
        toc.push(0);
        toc.extend_from_slice(&0u16.to_le_bytes());
        toc.extend_from_slice(&1u32.to_le_bytes()); // one perfect hash seed
        toc.extend_from_slice(&u64::MAX.to_le_bytes());
        toc.extend_from_slice(&0u32.to_le_bytes());
        toc.extend_from_slice(&0u32.to_le_bytes());
        toc.extend_from_slice(&[0u8; 40]);
        for index in 0..chunks.len() {
            toc.extend_from_slice(&(0xABCDu64 + index as u64).to_le_bytes());
            toc.extend_from_slice(&(index as u16).to_be_bytes());
            toc.push(0);
            toc.push(1);
        }
        for (offset, length) in chunks {
            put_u40_be(&mut toc, *offset);
            put_u40_be(&mut toc, *length);
        }
        toc.extend_from_slice(&0i32.to_le_bytes()); // perfect hash seed
        for (offset, compressed, uncompressed, method_index) in blocks {
            put_u40_le(&mut toc, *offset);
            put_u24_le(&mut toc, *compressed);
            put_u24_le(&mut toc, *uncompressed);
            toc.push(*method_index);
        }
        put_slot(&mut toc, "Zlib");
        toc
    }

    #[test]
    fn scan_utoc_skips_corrupt_chunk_and_reads_next_chunk() {
        let dir = std::env::temp_dir().join(format!("projectr_scanio_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = b"corrupt zlib payload".to_vec();
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&first).unwrap();
        let mut compressed = encoder.finish().unwrap();
        compressed[0] ^= 0xff;
        let second = b"CID_777_IoStoreHero".to_vec();
        let mut ucas = compressed.clone();
        ucas.extend_from_slice(&second);
        let chunks = [(0u64, first.len() as u64), (64u64, second.len() as u64)];
        let blocks = [
            (0u64, compressed.len() as u32, first.len() as u32, 1u8),
            (
                compressed.len() as u64,
                second.len() as u32,
                second.len() as u32,
                0u8,
            ),
        ];
        let toc = build_scan_utoc(&chunks, &blocks);
        let utoc_path = dir.join("pakchunk1-WindowsClient.utoc");
        std::fs::write(&utoc_path, toc).unwrap();
        std::fs::write(dir.join("pakchunk1-WindowsClient.ucas"), ucas).unwrap();
        let result = scan_archive_path(&utoc_path, &[], &ArchiveScanOptions::default()).unwrap();
        assert_eq!(result.container, ArchiveContainer::Iostore);
        assert_eq!(result.entries_scanned, 2);
        assert_eq!(result.chunks_scanned, 1);
        assert_eq!(result.skipped_entries, 1);
        assert_eq!(result.issues.len(), 1);
        assert_eq!(result.issues[0].block_offset, Some(0));
        assert!(
            result
                .items
                .iter()
                .any(|item| item.kind == ArchiveItemKind::ItemId
                    && item.text == "CID_777_IoStoreHero")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
