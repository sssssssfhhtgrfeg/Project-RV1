//! Memory-safe Unreal Engine archive readers and asset scanning.
//!
//! The parsers in this module use explicit little-endian readers, bounded
//! allocations and checked arithmetic. Blocks are decoded through
//! [`decompress::decompress_block`]: a pure-Rust Oodle decoder is the primary
//! path on every platform, with optional native `OodleLZ_Decompress`
//! acceleration only when a valid desktop library exists next to the binary.
//! Corrupt entries return errors and are skipped by the scanner, which logs a
//! structured warning with the archive name and block offset.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

pub mod decompress;
pub mod iostore;
pub mod pak;
pub mod path_hash;
pub mod scan;
pub mod zen;

pub use decompress::{decompress_block, BlockError, CompressionMethod, MAX_BLOCK_SIZE};
pub use iostore::{IostoreArchive, IostoreTocHeader};
pub use pak::{PakArchive, PakEntry, PakFooter, PakPathHashIndex, PAK_MAGIC};
pub use path_hash::{
    candidate_paths_from_ids, city_hash64, city_hash64_with_seed, city_hash_path,
    city_hash_path_with_seed, collect_candidate_paths, fnv1a_64, legacy_fnv64,
    matches_iostore_chunk_id, normalized_pak_relative_path, pak_path_hash,
    pak_path_hash_candidates, ue_hash_string, ue_hash_string_with_seed, FORTNITE_VIRTUAL_PREFIXES,
    MAX_CANDIDATE_PATHS,
};
pub use scan::{scan_archive_path, ArchiveScanOptions, ArchiveScanResult};
pub use zen::{parse_zen_package_header, ZenNameBatch, ZenPackageHeader};

use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Maximum FString or name length accepted by the bounded readers.
pub const MAX_FSTRING_BYTES: usize = 1024 * 1024;
/// Maximum count accepted for index arrays before allocation.
pub const MAX_INDEX_ENTRIES: usize = 1_000_000;
/// Maximum count accepted for compression block tables before allocation.
pub const MAX_COMPRESSION_BLOCKS: usize = 16_000_000;
/// Maximum on-disk index or TOC size loaded into memory for parsing.
pub const MAX_INDEX_BYTES: u64 = 256 * 1024 * 1024;

/// Error returned by the safe archive parsers and decompression pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveError {
    Io(String),
    Truncated {
        context: &'static str,
        needed: usize,
        available: usize,
    },
    InvalidMagic {
        context: &'static str,
    },
    UnsupportedVersion {
        context: &'static str,
        version: u32,
    },
    Bounds {
        field: &'static str,
        value: u64,
        limit: u64,
    },
    InvalidData {
        context: &'static str,
        detail: String,
    },
    AllocationFailed {
        requested: usize,
    },
    Encrypted {
        context: &'static str,
    },
    UnsupportedCodec {
        name: String,
    },
    Block {
        block_offset: u64,
        error: BlockError,
    },
    Decompress(BlockError),
}

impl ArchiveError {
    pub(crate) fn invalid(context: &'static str, detail: impl Into<String>) -> Self {
        Self::InvalidData {
            context,
            detail: detail.into(),
        }
    }

    pub(crate) fn io(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }

    pub(crate) fn truncated(context: &'static str, needed: usize, available: usize) -> Self {
        Self::Truncated {
            context,
            needed,
            available,
        }
    }
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) => write!(f, "I/O error: {message}"),
            Self::Truncated {
                context,
                needed,
                available,
            } => write!(
                f,
                "truncated {context}: need {needed} bytes, {available} available"
            ),
            Self::InvalidMagic { context } => write!(f, "invalid magic in {context}"),
            Self::UnsupportedVersion { context, version } => {
                write!(f, "unsupported {context} version {version}")
            }
            Self::Bounds {
                field,
                value,
                limit,
            } => write!(f, "{field} value {value} exceeds limit {limit}"),
            Self::InvalidData { context, detail } => write!(f, "invalid {context}: {detail}"),
            Self::AllocationFailed { requested } => {
                write!(f, "cannot allocate {requested} bytes")
            }
            Self::Encrypted { context } => write!(f, "{context} is encrypted and no key matched"),
            Self::UnsupportedCodec { name } => write!(f, "unsupported compression codec: {name}"),
            Self::Block {
                block_offset,
                error,
            } => write!(
                f,
                "decompression failed at block offset {block_offset}: {error}"
            ),
            Self::Decompress(error) => write!(f, "decompression failed: {error}"),
        }
    }
}

impl std::error::Error for ArchiveError {}

impl From<BlockError> for ArchiveError {
    fn from(error: BlockError) -> Self {
        Self::Decompress(error)
    }
}

/// Checked, explicit little-endian reader for untrusted archive bytes.
#[derive(Debug, Clone)]
pub struct SafeReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> SafeReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    pub fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], ArchiveError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| Self::bounds("slice length", len as u64, self.remaining() as u64))?;
        let slice = self
            .data
            .get(self.pos..end)
            .ok_or_else(|| ArchiveError::truncated("bytes", len, self.remaining()))?;
        self.pos = end;
        Ok(slice)
    }

    fn bounds(field: &'static str, value: u64, limit: u64) -> ArchiveError {
        ArchiveError::Bounds {
            field,
            value,
            limit,
        }
    }

    pub fn skip(&mut self, len: usize) -> Result<(), ArchiveError> {
        self.read_bytes(len).map(|_| ())
    }

    pub fn read_array<const N: usize>(
        &mut self,
        context: &'static str,
    ) -> Result<[u8; N], ArchiveError> {
        let available = self.remaining();
        let bytes = self
            .read_bytes(N)
            .map_err(|_| ArchiveError::truncated(context, N, available))?;
        let mut out = [0u8; N];
        out.copy_from_slice(bytes);
        Ok(out)
    }

    pub fn read_u8(&mut self, context: &'static str) -> Result<u8, ArchiveError> {
        self.read_array::<1>(context).map(|[byte]| byte)
    }

    pub fn read_bool(&mut self, context: &'static str) -> Result<bool, ArchiveError> {
        match self.read_u8(context)? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(ArchiveError::invalid(context, format!("bad bool {other}"))),
        }
    }

    pub fn read_u16_le(&mut self, context: &'static str) -> Result<u16, ArchiveError> {
        self.read_array::<2>(context).map(u16::from_le_bytes)
    }

    pub fn read_u32_le(&mut self, context: &'static str) -> Result<u32, ArchiveError> {
        self.read_array::<4>(context).map(u32::from_le_bytes)
    }

    pub fn read_i32_le(&mut self, context: &'static str) -> Result<i32, ArchiveError> {
        self.read_array::<4>(context).map(i32::from_le_bytes)
    }

    pub fn read_u64_le(&mut self, context: &'static str) -> Result<u64, ArchiveError> {
        self.read_array::<8>(context).map(u64::from_le_bytes)
    }

    pub fn read_i64_le(&mut self, context: &'static str) -> Result<i64, ArchiveError> {
        self.read_array::<8>(context).map(i64::from_le_bytes)
    }

    pub fn read_u24_le(&mut self, context: &'static str) -> Result<u32, ArchiveError> {
        let [low, mid, high] = self.read_array::<3>(context)?;
        Ok(u32::from(low) | (u32::from(mid) << 8) | (u32::from(high) << 16))
    }

    pub fn read_u40_le(&mut self, context: &'static str) -> Result<u64, ArchiveError> {
        let bytes = self.read_array::<5>(context)?;
        let mut value = 0u64;
        for (shift, byte) in bytes.iter().enumerate() {
            value |= u64::from(*byte) << (shift * 8);
        }
        Ok(value)
    }

    pub fn read_u40_be(&mut self, context: &'static str) -> Result<u64, ArchiveError> {
        let bytes = self.read_array::<5>(context)?;
        let mut value = 0u64;
        for byte in bytes {
            value = (value << 8) | u64::from(byte);
        }
        Ok(value)
    }

    /// Read an Unreal `FString`: length 0 is an empty string, positive length
    /// is UTF-8 with a NUL, negative length is the count of UTF-16LE code units
    /// including the NUL.
    pub fn read_fstring(&mut self, context: &'static str) -> Result<String, ArchiveError> {
        let len = self.read_i32_le(context)?;
        if len == 0 {
            return Ok(String::new());
        }
        if len > 0 {
            let bytes_len = usize::try_from(len)
                .map_err(|_| ArchiveError::invalid(context, "FString length overflow"))?;
            if bytes_len > MAX_FSTRING_BYTES {
                return Err(ArchiveError::Bounds {
                    field: "FString bytes",
                    value: bytes_len as u64,
                    limit: MAX_FSTRING_BYTES as u64,
                });
            }
            let raw = self.read_bytes(bytes_len)?;
            let trimmed = raw.strip_suffix(&[0]).unwrap_or(raw);
            Ok(String::from_utf8_lossy(trimmed).into_owned())
        } else {
            let units = len.unsigned_abs();
            let units_len = usize::try_from(units)
                .map_err(|_| ArchiveError::invalid(context, "FString length overflow"))?;
            let bytes_len = units_len
                .checked_mul(2)
                .ok_or_else(|| ArchiveError::invalid(context, "FString length overflow"))?;
            if bytes_len > MAX_FSTRING_BYTES {
                return Err(ArchiveError::Bounds {
                    field: "FString bytes",
                    value: bytes_len as u64,
                    limit: MAX_FSTRING_BYTES as u64,
                });
            }
            let mut utf16: Vec<u16> = Vec::new();
            utf16
                .try_reserve_exact(units_len)
                .map_err(|_| ArchiveError::AllocationFailed {
                    requested: bytes_len,
                })?;
            for _ in 0..units_len {
                utf16.push(self.read_u16_le(context)?);
            }
            while utf16.last() == Some(&0) {
                utf16.pop();
            }
            String::from_utf16(&utf16)
                .map_err(|_| ArchiveError::invalid(context, "invalid UTF-16 FString"))
        }
    }
}

/// Allocate a zeroed buffer with a fallible reservation instead of `vec!`.
pub(crate) fn alloc_zeroed(len: usize) -> Result<Vec<u8>, ArchiveError> {
    let mut out: Vec<u8> = Vec::new();
    out.try_reserve_exact(len)
        .map_err(|_| ArchiveError::AllocationFailed { requested: len })?;
    out.resize(len, 0);
    Ok(out)
}

/// Read a file into a bounded, fallibly allocated buffer.
pub(crate) fn read_file_bounded(
    path: &Path,
    limit: u64,
    field: &'static str,
) -> Result<Vec<u8>, ArchiveError> {
    let meta = std::fs::metadata(path).map_err(ArchiveError::io)?;
    let len = meta.len();
    if len > limit {
        return Err(ArchiveError::Bounds {
            field,
            value: len,
            limit,
        });
    }
    let len_usize =
        usize::try_from(len).map_err(|_| ArchiveError::invalid(field, "file size overflow"))?;
    let mut out = alloc_zeroed(len_usize)?;
    let mut file = File::open(path).map_err(ArchiveError::io)?;
    file.read_exact(&mut out).map_err(|error| {
        if error.kind() == std::io::ErrorKind::UnexpectedEof {
            ArchiveError::truncated(field, len_usize, 0)
        } else {
            ArchiveError::io(error)
        }
    })?;
    Ok(out)
}

/// Read exactly `len` bytes at `offset` from an open file after bounds checks.
pub(crate) fn read_at(
    file: &mut File,
    file_len: u64,
    offset: u64,
    len: usize,
    context: &'static str,
) -> Result<Vec<u8>, ArchiveError> {
    let len_u64 =
        u64::try_from(len).map_err(|_| ArchiveError::invalid(context, "length overflow"))?;
    let end = offset
        .checked_add(len_u64)
        .ok_or_else(|| ArchiveError::invalid(context, "offset overflow"))?;
    if end > file_len {
        return Err(ArchiveError::truncated(
            context,
            len,
            usize::try_from(file_len.saturating_sub(offset)).unwrap_or(usize::MAX),
        ));
    }
    let mut out = alloc_zeroed(len)?;
    file.seek(SeekFrom::Start(offset))
        .map_err(ArchiveError::io)?;
    file.read_exact(&mut out).map_err(ArchiveError::io)?;
    Ok(out)
}

/// Decrypt AES-256-ECB blocks in place. The caller must validate the key and
/// the 16-byte alignment of the region.
pub(crate) fn decrypt_aes256_ecb(key: &[u8; 32], data: &mut [u8]) -> Result<(), ArchiveError> {
    use aes::cipher::{BlockDecrypt, KeyInit};
    if !data.len().is_multiple_of(16) {
        return Err(ArchiveError::invalid(
            "AES-256-ECB",
            "encrypted length is not a multiple of 16",
        ));
    }
    let cipher = aes::Aes256::new_from_slice(key)
        .map_err(|_| ArchiveError::invalid("AES-256-ECB", "invalid key length"))?;
    for chunk in data.as_chunks_mut::<16>().0 {
        let mut block = aes::Block::default();
        block.copy_from_slice(chunk);
        cipher.decrypt_block(&mut block);
        chunk.copy_from_slice(&block);
    }
    Ok(())
}

/// Round an encrypted byte length up to the 16-byte AES block size.
pub(crate) fn align_up_16(len: u64) -> Option<u64> {
    len.checked_add(15).map(|value| value & !15)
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

    #[test]
    fn read_fstring_accepts_empty_and_utf16_strings() {
        let empty_bytes = 0u32.to_le_bytes();
        let mut empty_reader = SafeReader::new(&empty_bytes);
        assert_eq!(empty_reader.read_fstring("empty fstring").unwrap(), "");

        let mut wide = Vec::new();
        wide.extend_from_slice(&(-3i32).to_le_bytes());
        for unit in [u16::from(b'H'), u16::from(b'i'), 0] {
            wide.extend_from_slice(&unit.to_le_bytes());
        }
        let mut wide_reader = SafeReader::new(&wide);
        assert_eq!(wide_reader.read_fstring("wide fstring").unwrap(), "Hi");
        assert!(wide_reader.read_fstring("truncated fstring").is_err());
    }
}
