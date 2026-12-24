//! Safe Unreal Engine `.pak` reader (wire versions 1 through 12).
//!
//! Supports the flat index (v1-v9), the path-hash plus full-directory index
//! (v10+), both v8 footer widths, optional AES-256-ECB index/entry encryption,
//! and bounded per-block decompression through [`super::decompress`].

use super::decompress::{decompress_block, BlockError, CompressionMethod, MAX_BLOCK_SIZE};
use super::{
    align_up_16, decrypt_aes256_ecb, read_at, ArchiveError, SafeReader, MAX_INDEX_BYTES,
    MAX_INDEX_ENTRIES,
};
use std::fs::File;
use std::path::{Path, PathBuf};

pub const PAK_MAGIC: u32 = 0x5A6F_12E1;
pub const MAX_BLOCKS_PER_ENTRY: usize = 65_536;
pub const MAX_ENTRY_DECOMPRESS_BYTES: u64 = 8 * 1024 * 1024 * 1024;
pub const MAX_PAK_PREFIX_BYTES: usize = 64 * 1024 * 1024;
const MIN_FOOTER_BYTES: u64 = 44;
const MAX_PROBE_BYTES: usize = 222;

/// Parsed `.pak` footer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakFooter {
    pub version: u32,
    pub encrypted_index: bool,
    pub index_offset: u64,
    pub index_size: u64,
    pub index_hash: [u8; 20],
    pub encryption_key_guid: [u8; 16],
    pub frozen_index: bool,
    /// Fixed-width compression slot names for v8+. Empty for legacy versions.
    pub compression_names: Vec<String>,
}

impl PakFooter {
    /// Map a 1-based entry compression index to a codec.
    pub fn method_for_index(&self, index: u32) -> Result<CompressionMethod, ArchiveError> {
        if index == 0 {
            return Ok(CompressionMethod::None);
        }
        if self.version < 8 {
            return match index {
                1 => Ok(CompressionMethod::Zlib),
                2 => Ok(CompressionMethod::Gzip),
                3 => Ok(CompressionMethod::Oodle),
                other => Err(ArchiveError::UnsupportedCodec {
                    name: format!("legacy pak codec {other}"),
                }),
            };
        }
        let slot_index = index
            .checked_sub(1)
            .ok_or_else(|| ArchiveError::UnsupportedCodec {
                name: format!("pak codec slot {index}"),
            })?;
        let slot_index =
            usize::try_from(slot_index).map_err(|_| ArchiveError::UnsupportedCodec {
                name: format!("pak codec slot {index}"),
            })?;
        let name = self.compression_names.get(slot_index).ok_or_else(|| {
            ArchiveError::UnsupportedCodec {
                name: format!("pak codec slot {index}"),
            }
        })?;
        if name.is_empty() {
            return Ok(CompressionMethod::None);
        }
        CompressionMethod::parse_name(name)
            .ok_or_else(|| ArchiveError::UnsupportedCodec { name: name.clone() })
    }
}

/// One compression block range stored in a `.pak` entry header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PakBlock {
    pub start: u64,
    pub end: u64,
}

/// One file entry listed by a `.pak` index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakEntry {
    pub path: String,
    pub offset: u64,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub compression_index: u32,
    pub compression_block_size: u64,
    pub encrypted: bool,
    pub blocks: Vec<PakBlock>,
    pub encoded: bool,
}

/// Non-fatal corruption found while decoding one directory-index record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakIndexIssue {
    pub block_offset: u64,
    pub detail: String,
}

/// Opened `.pak` archive with bounds-checked entry reads.
#[derive(Debug, Clone)]
pub struct PakArchive {
    path: PathBuf,
    file_len: u64,
    footer: PakFooter,
    v8a: bool,
    entries: Vec<PakEntry>,
    index_key: Option<[u8; 32]>,
    used_index_key: bool,
    issues: Vec<PakIndexIssue>,
}

impl PakArchive {
    pub fn open(path: &Path) -> Result<Self, ArchiveError> {
        Self::open_with_keys(path, &[])
    }

    /// Open a `.pak`, trying the supplied AES-256 keys for an encrypted index.
    pub fn open_with_keys(path: &Path, keys: &[[u8; 32]]) -> Result<Self, ArchiveError> {
        let meta = std::fs::metadata(path).map_err(ArchiveError::io)?;
        let file_len = meta.len();
        if file_len < MIN_FOOTER_BYTES {
            return Err(ArchiveError::truncated(
                "pak footer",
                MIN_FOOTER_BYTES as usize,
                usize::try_from(file_len).unwrap_or(usize::MAX),
            ));
        }
        let mut file = File::open(path).map_err(ArchiveError::io)?;
        let (version, footer_size) = detect_footer(&mut file, file_len)?;
        let v8a = version == 8 && footer_size == 189;
        let footer_bytes = read_at(
            &mut file,
            file_len,
            file_len - footer_size,
            usize::try_from(footer_size)
                .map_err(|_| ArchiveError::invalid("pak footer", "footer size overflow"))?,
            "pak footer",
        )?;
        let footer = parse_footer(&footer_bytes, version, footer_size)?;
        let index_end = footer
            .index_offset
            .checked_add(footer.index_size)
            .ok_or_else(|| ArchiveError::invalid("pak index", "offset overflow"))?;
        if index_end > file_len {
            return Err(ArchiveError::truncated(
                "pak index",
                usize::try_from(footer.index_size).unwrap_or(usize::MAX),
                usize::try_from(file_len.saturating_sub(footer.index_offset)).unwrap_or(usize::MAX),
            ));
        }
        if footer.index_size == 0 {
            return Err(ArchiveError::invalid("pak index", "zero-sized index"));
        }
        if footer.index_size > MAX_INDEX_BYTES {
            return Err(ArchiveError::Bounds {
                field: "pak index size",
                value: footer.index_size,
                limit: MAX_INDEX_BYTES,
            });
        }
        let index_len = usize::try_from(footer.index_size)
            .map_err(|_| ArchiveError::invalid("pak index", "index size overflow"))?;
        let index_bytes = read_at(
            &mut file,
            file_len,
            footer.index_offset,
            index_len,
            "pak index",
        )?;

        if footer.encrypted_index {
            let mut last_error: Option<ArchiveError> = None;
            for key in keys {
                let mut decrypted = index_bytes.clone();
                if decrypt_aes256_ecb(key, &mut decrypted).is_err() {
                    continue;
                }
                match parse_pak_index(&decrypted, &footer, v8a, &mut file, file_len, Some(key)) {
                    Ok((entries, issues)) => {
                        return Ok(Self {
                            path: path.to_path_buf(),
                            file_len,
                            footer,
                            v8a,
                            entries,
                            index_key: Some(*key),
                            used_index_key: true,
                            issues,
                        });
                    }
                    Err(error) => last_error = Some(error),
                }
            }
            if let Some(error) = last_error {
                return Err(error);
            }
            return Err(ArchiveError::Encrypted {
                context: "pak index",
            });
        }

        let (entries, issues) =
            parse_pak_index(&index_bytes, &footer, v8a, &mut file, file_len, None)?;
        Ok(Self {
            path: path.to_path_buf(),
            file_len,
            footer,
            v8a,
            entries,
            index_key: None,
            used_index_key: false,
            issues,
        })
    }

    pub fn footer(&self) -> &PakFooter {
        &self.footer
    }

    pub fn entries(&self) -> &[PakEntry] {
        &self.entries
    }

    pub fn issues(&self) -> &[PakIndexIssue] {
        &self.issues
    }

    /// True when the index needed one of the supplied AES keys.
    pub fn used_index_key(&self) -> bool {
        self.used_index_key
    }

    fn entry_key(&self, keys: &[[u8; 32]]) -> Result<[u8; 32], ArchiveError> {
        if let Some(key) = self.index_key {
            return Ok(key);
        }
        keys.first().copied().ok_or(ArchiveError::Encrypted {
            context: "pak entry",
        })
    }

    /// Decompress up to `max_bytes` of one entry without panicking on corrupt
    /// headers or blocks.
    pub fn read_entry_prefix(
        &self,
        entry: &PakEntry,
        keys: &[[u8; 32]],
        max_bytes: usize,
    ) -> Result<Vec<u8>, ArchiveError> {
        if max_bytes > MAX_PAK_PREFIX_BYTES {
            return Err(ArchiveError::Bounds {
                field: "pak prefix bytes",
                value: max_bytes as u64,
                limit: MAX_PAK_PREFIX_BYTES as u64,
            });
        }
        if entry.uncompressed_size > MAX_ENTRY_DECOMPRESS_BYTES {
            return Err(ArchiveError::Bounds {
                field: "pak uncompressed size",
                value: entry.uncompressed_size,
                limit: MAX_ENTRY_DECOMPRESS_BYTES,
            });
        }
        if entry.compressed_size > MAX_ENTRY_DECOMPRESS_BYTES {
            return Err(ArchiveError::Bounds {
                field: "pak compressed size",
                value: entry.compressed_size,
                limit: MAX_ENTRY_DECOMPRESS_BYTES,
            });
        }
        let mut file = File::open(&self.path).map_err(ArchiveError::io)?;
        let header = read_inline_header_from_file(
            &mut file,
            self.file_len,
            entry.offset,
            self.footer.version,
            self.v8a,
        )?;
        if header.uncompressed_size != entry.uncompressed_size
            || header.compressed_size != entry.compressed_size
            || header.compression_index != entry.compression_index
            || header.encrypted != entry.encrypted
        {
            return Err(ArchiveError::invalid(
                "pak entry header",
                "in-data header does not match the index record",
            ));
        }
        let method = self.footer.method_for_index(header.compression_index)?;
        let data_start = entry
            .offset
            .checked_add(header.header_size)
            .ok_or_else(|| ArchiveError::invalid("pak entry", "data offset overflow"))?;
        if data_start > self.file_len {
            return Err(ArchiveError::truncated(
                "pak entry data",
                0,
                usize::try_from(self.file_len.saturating_sub(entry.offset)).unwrap_or(usize::MAX),
            ));
        }
        if entry.uncompressed_size == 0 {
            return Ok(Vec::new());
        }
        let target_prefix_u64 = entry.uncompressed_size.min(max_bytes as u64);
        let target_prefix = usize::try_from(target_prefix_u64)
            .map_err(|_| ArchiveError::invalid("pak entry", "prefix size overflow"))?;
        let mut out: Vec<u8> = Vec::new();
        out.try_reserve_exact(target_prefix)
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: target_prefix,
            })?;

        if method == CompressionMethod::None {
            if entry.compressed_size < target_prefix_u64 {
                return Err(ArchiveError::Truncated {
                    context: "pak stored entry",
                    needed: target_prefix,
                    available: usize::try_from(entry.compressed_size).unwrap_or(usize::MAX),
                });
            }
            if header.encrypted {
                let key = self.entry_key(keys)?;
                let aligned = align_up_16(target_prefix_u64)
                    .ok_or_else(|| ArchiveError::invalid("pak stored entry", "size overflow"))?;
                if aligned > MAX_BLOCK_SIZE {
                    return Err(ArchiveError::Bounds {
                        field: "pak stored block",
                        value: aligned,
                        limit: MAX_BLOCK_SIZE,
                    });
                }
                let aligned_len = usize::try_from(aligned)
                    .map_err(|_| ArchiveError::invalid("pak stored entry", "size overflow"))?;
                let mut raw = read_at(
                    &mut file,
                    self.file_len,
                    data_start,
                    aligned_len,
                    "pak encrypted stored block",
                )?;
                decrypt_aes256_ecb(&key, &mut raw).map_err(|_| ArchiveError::Encrypted {
                    context: "pak stored entry",
                })?;
                raw.truncate(target_prefix);
                return Ok(raw);
            }
            return read_at(
                &mut file,
                self.file_len,
                data_start,
                target_prefix,
                "pak stored block",
            );
        }

        if header.blocks.is_empty() {
            return Err(ArchiveError::invalid(
                "pak compressed entry",
                "compressed entry has no compression blocks",
            ));
        }
        if header.block_size == 0 {
            return Err(ArchiveError::invalid(
                "pak compressed entry",
                "zero compression block size",
            ));
        }
        let mut produced: u64 = 0;
        for block in &header.blocks {
            if out.len() >= target_prefix {
                break;
            }
            let remaining = entry
                .uncompressed_size
                .checked_sub(produced)
                .ok_or_else(|| {
                    ArchiveError::invalid("pak compressed entry", "uncompressed cursor overflow")
                })?;
            if remaining == 0 {
                break;
            }
            let expected_u64 = header.block_size.min(remaining);
            if expected_u64 == 0 {
                return Err(ArchiveError::invalid(
                    "pak compressed entry",
                    "zero expected block size",
                ));
            }
            let expected = usize::try_from(expected_u64)
                .map_err(|_| ArchiveError::invalid("pak block", "expected size overflow"))?;
            let block_len_u64 = block.end.checked_sub(block.start).ok_or_else(|| {
                ArchiveError::invalid("pak block", "block end is before block start")
            })?;
            let abs_offset = if self.footer.version >= 5 {
                entry
                    .offset
                    .checked_add(block.start)
                    .ok_or_else(|| ArchiveError::invalid("pak block", "block offset overflow"))?
            } else {
                block.start
            };
            if block_len_u64 == 0 {
                return Err(ArchiveError::Block {
                    block_offset: abs_offset,
                    error: BlockError::Truncated {
                        expected,
                        actual: 0,
                    },
                });
            }
            if block_len_u64 > MAX_BLOCK_SIZE || expected_u64 > MAX_BLOCK_SIZE {
                return Err(ArchiveError::Block {
                    block_offset: abs_offset,
                    error: BlockError::TooLarge {
                        requested: block_len_u64.max(expected_u64),
                        limit: MAX_BLOCK_SIZE,
                    },
                });
            }
            let block_len = usize::try_from(block_len_u64)
                .map_err(|_| ArchiveError::invalid("pak block", "block length overflow"))?;
            let mut block_bytes = if header.encrypted {
                let key = self.entry_key(keys)?;
                let aligned = align_up_16(block_len_u64)
                    .ok_or_else(|| ArchiveError::invalid("pak block", "size overflow"))?;
                if aligned > MAX_BLOCK_SIZE {
                    return Err(ArchiveError::Block {
                        block_offset: abs_offset,
                        error: BlockError::TooLarge {
                            requested: aligned,
                            limit: MAX_BLOCK_SIZE,
                        },
                    });
                }
                let aligned_len = usize::try_from(aligned)
                    .map_err(|_| ArchiveError::invalid("pak block", "size overflow"))?;
                let mut raw = read_at(
                    &mut file,
                    self.file_len,
                    abs_offset,
                    aligned_len,
                    "pak encrypted block",
                )?;
                decrypt_aes256_ecb(&key, &mut raw).map_err(|_| ArchiveError::Encrypted {
                    context: "pak entry block",
                })?;
                raw.truncate(block_len);
                raw
            } else {
                read_at(&mut file, self.file_len, abs_offset, block_len, "pak block")?
            };
            let decoded =
                decompress_block(method, &block_bytes, expected_u64).map_err(|error| {
                    ArchiveError::Block {
                        block_offset: abs_offset,
                        error,
                    }
                })?;
            block_bytes.clear();
            let remaining_prefix = target_prefix.saturating_sub(out.len());
            let take = decoded.len().min(remaining_prefix);
            let piece = decoded
                .get(..take)
                .ok_or_else(|| ArchiveError::invalid("pak block", "decoded prefix left bounds"))?;
            out.extend_from_slice(piece);
            let decoded_len = u64::try_from(decoded.len())
                .map_err(|_| ArchiveError::invalid("pak block", "decoded length overflow"))?;
            produced = produced
                .checked_add(decoded_len)
                .ok_or_else(|| ArchiveError::invalid("pak block", "decoded total overflow"))?;
        }
        if out.len() < target_prefix {
            return Err(ArchiveError::Truncated {
                context: "pak entry blocks",
                needed: target_prefix,
                available: out.len(),
            });
        }
        Ok(out)
    }
}

fn detect_footer(file: &mut File, file_len: u64) -> Result<(u32, u64), ArchiveError> {
    // Order matters: larger/newer layouts first. Magic and version checks reject
    // a wrong candidate before any slot validation runs.
    let candidates: [(u64, usize, &[u32]); 6] = [
        (222, 17, &[9]),
        (221, 17, &[8, 10, 11, 12]),
        (189, 17, &[8]),
        (61, 17, &[7]),
        (45, 1, &[4, 5, 6]),
        (44, 0, &[1, 2, 3]),
    ];
    let mut probe_buf = [0u8; MAX_PROBE_BYTES];
    let probe_len = usize::try_from(file_len.min(MAX_PROBE_BYTES as u64))
        .map_err(|_| ArchiveError::invalid("pak footer probe", "length overflow"))?;
    let probe_start = file_len - probe_len as u64;
    {
        use std::io::{Read, Seek, SeekFrom};
        file.seek(SeekFrom::Start(probe_start))
            .map_err(ArchiveError::io)?;
        file.read_exact(
            probe_buf
                .get_mut(..probe_len)
                .ok_or_else(|| ArchiveError::invalid("pak footer probe", "buffer bounds"))?,
        )
        .map_err(ArchiveError::io)?;
    }
    for (size, magic_offset, versions) in candidates {
        if file_len < size {
            continue;
        }
        let start_in_probe = (file_len - size) - probe_start;
        let start_usize = usize::try_from(start_in_probe)
            .map_err(|_| ArchiveError::invalid("pak footer probe", "offset overflow"))?;
        let footer = probe_buf
            .get(start_usize..)
            .ok_or_else(|| ArchiveError::invalid("pak footer probe", "footer bounds"))?;
        let mut reader = SafeReader::new(footer);
        reader.skip(magic_offset)?;
        let magic = reader.read_u32_le("pak footer magic")?;
        if magic != PAK_MAGIC {
            continue;
        }
        let version = reader.read_u32_le("pak footer version")?;
        if !versions.contains(&version) {
            continue;
        }
        if size == 189 || size == 221 || size == 222 {
            let slot_count = if size == 189 { 4 } else { 5 };
            let slots_start = if size == 222 { 62 } else { 61 };
            if !compression_slots_valid(footer, slots_start, slot_count) {
                continue;
            }
        }
        return Ok((version, size));
    }
    Err(ArchiveError::InvalidMagic {
        context: "pak footer",
    })
}

fn compression_slots_valid(footer: &[u8], start: usize, count: usize) -> bool {
    let Some(end) = start.checked_add(count.saturating_mul(32)) else {
        return false;
    };
    let Some(slots) = footer.get(start..end) else {
        return false;
    };
    for slot in slots.as_chunks::<32>().0 {
        let Some(nul) = slot.iter().position(|byte| *byte == 0) else {
            return false;
        };
        let Some(name) = slot.get(..nul) else {
            return false;
        };
        if !name
            .iter()
            .all(|byte| byte.is_ascii_graphic() || *byte == b' ')
        {
            return false;
        }
        let Some(tail) = slot.get(nul..) else {
            return false;
        };
        if !tail.iter().all(|byte| *byte == 0) {
            return false;
        }
    }
    true
}

fn decode_slot(raw: &[u8; 32]) -> String {
    let end = raw.iter().position(|byte| *byte == 0).unwrap_or(raw.len());
    raw.get(..end)
        .map(|name| String::from_utf8_lossy(name).trim().to_string())
        .unwrap_or_default()
}

fn parse_footer(buf: &[u8], version: u32, footer_size: u64) -> Result<PakFooter, ArchiveError> {
    let mut reader = SafeReader::new(buf);
    let encryption_key_guid = if version >= 7 {
        reader.read_array::<16>("pak encryption key guid")?
    } else {
        [0u8; 16]
    };
    let encrypted_index = if version >= 4 {
        reader.read_bool("pak encrypted index flag")?
    } else {
        false
    };
    let magic = reader.read_u32_le("pak footer magic")?;
    if magic != PAK_MAGIC {
        return Err(ArchiveError::InvalidMagic {
            context: "pak footer",
        });
    }
    let version_field = reader.read_u32_le("pak footer version")?;
    if version_field != version {
        return Err(ArchiveError::invalid(
            "pak footer",
            format!("version mismatch {version_field} != {version}"),
        ));
    }
    let index_offset = reader.read_u64_le("pak index offset")?;
    let index_size = reader.read_u64_le("pak index size")?;
    let index_hash = reader.read_array::<20>("pak index hash")?;
    let frozen_index = if version == 9 {
        reader.read_bool("pak frozen index flag")?
    } else {
        false
    };
    let mut compression_names = Vec::new();
    if version >= 8 {
        let slots = if footer_size == 189 { 4 } else { 5 };
        compression_names
            .try_reserve_exact(slots)
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: slots * 32,
            })?;
        for _ in 0..slots {
            let raw = reader.read_array::<32>("pak compression slot")?;
            compression_names.push(decode_slot(&raw));
        }
    }
    Ok(PakFooter {
        version,
        encrypted_index,
        index_offset,
        index_size,
        index_hash,
        encryption_key_guid,
        frozen_index,
        compression_names,
    })
}

fn parse_pak_index(
    index: &[u8],
    footer: &PakFooter,
    v8a: bool,
    file: &mut File,
    file_len: u64,
    index_key: Option<&[u8; 32]>,
) -> Result<(Vec<PakEntry>, Vec<PakIndexIssue>), ArchiveError> {
    let mut reader = SafeReader::new(index);
    let mount = reader.read_fstring("pak mount point")?;
    if footer.version >= 10 {
        parse_path_hash_index(&mut reader, &mount, footer, v8a, file, file_len, index_key)
    } else {
        let count = reader.read_u32_le("pak entry count")?;
        let count_usize = cap_count(count, MAX_INDEX_ENTRIES, "pak entry count")?;
        let mut entries = Vec::new();
        entries
            .try_reserve_exact(count_usize)
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: count_usize.saturating_mul(std::mem::size_of::<PakEntry>()),
            })?;
        for _ in 0..count_usize {
            let name = reader.read_fstring("pak entry name")?;
            let mut entry = parse_inline_entry(&mut reader, footer.version, v8a)?;
            entry.path = join_pak_path(&mount, "", &name);
            entries.push(entry);
        }
        Ok((entries, Vec::new()))
    }
}

fn parse_inline_entry(
    reader: &mut SafeReader<'_>,
    version: u32,
    v8a: bool,
) -> Result<PakEntry, ArchiveError> {
    let offset = reader.read_u64_le("pak entry offset")?;
    let compressed_size = reader.read_u64_le("pak entry compressed size")?;
    let uncompressed_size = reader.read_u64_le("pak entry uncompressed size")?;
    let compression_index = if version == 8 && v8a {
        u32::from(reader.read_u8("pak entry compression")?)
    } else {
        reader.read_u32_le("pak entry compression")?
    };
    if version == 1 {
        reader.skip(8)?; // timestamp
    }
    reader.skip(20)?; // SHA-1
    let mut blocks = Vec::new();
    if version >= 3 && compression_index != 0 {
        let count = reader.read_u32_le("pak block count")?;
        let count_usize = cap_count(count, MAX_BLOCKS_PER_ENTRY, "pak block count")?;
        blocks
            .try_reserve_exact(count_usize)
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: count_usize.saturating_mul(16),
            })?;
        for _ in 0..count_usize {
            let start = reader.read_u64_le("pak block start")?;
            let end = reader.read_u64_le("pak block end")?;
            validate_block_range(start, end)?;
            blocks.push(PakBlock { start, end });
        }
    }
    let encrypted = if version >= 3 {
        reader.read_u8("pak entry flags")? & 1 != 0
    } else {
        false
    };
    let compression_block_size = if version >= 3 {
        u64::from(reader.read_u32_le("pak block size")?)
    } else {
        uncompressed_size
    };
    if uncompressed_size > MAX_ENTRY_DECOMPRESS_BYTES {
        return Err(ArchiveError::Bounds {
            field: "pak uncompressed size",
            value: uncompressed_size,
            limit: MAX_ENTRY_DECOMPRESS_BYTES,
        });
    }
    if compressed_size > MAX_ENTRY_DECOMPRESS_BYTES {
        return Err(ArchiveError::Bounds {
            field: "pak compressed size",
            value: compressed_size,
            limit: MAX_ENTRY_DECOMPRESS_BYTES,
        });
    }
    Ok(PakEntry {
        path: String::new(),
        offset,
        compressed_size,
        uncompressed_size,
        compression_index,
        compression_block_size,
        encrypted,
        blocks,
        encoded: false,
    })
}

fn parse_path_hash_index(
    reader: &mut SafeReader<'_>,
    mount: &str,
    footer: &PakFooter,
    v8a: bool,
    file: &mut File,
    file_len: u64,
    index_key: Option<&[u8; 32]>,
) -> Result<(Vec<PakEntry>, Vec<PakIndexIssue>), ArchiveError> {
    let file_count = reader.read_u32_le("pak file count")?;
    let file_count_usize = cap_count(file_count, MAX_INDEX_ENTRIES, "pak file count")?;
    let _path_hash_seed = reader.read_u64_le("pak path hash seed")?;
    let has_path_hash_index = reader.read_u32_le("pak path hash index flag")?;
    if has_path_hash_index != 0 {
        let _offset = reader.read_u64_le("pak path hash index offset")?;
        let _size = reader.read_u64_le("pak path hash index size")?;
        reader.skip(20)?;
    }
    let has_full_directory_index = reader.read_u32_le("pak full directory index flag")?;
    let directory_index = if has_full_directory_index != 0 {
        let offset = reader.read_u64_le("pak directory index offset")?;
        let size = reader.read_u64_le("pak directory index size")?;
        reader.skip(20)?;
        Some((offset, size))
    } else {
        None
    };
    let encoded_size = reader.read_u32_le("pak encoded entries size")?;
    let encoded_size_usize = cap_count(
        encoded_size,
        MAX_INDEX_ENTRIES * 64,
        "pak encoded entries size",
    )?;
    let encoded_blob = reader.read_bytes(encoded_size_usize)?;
    let non_encoded_count = reader.read_u32_le("pak non-encoded entry count")?;
    let non_encoded_count_usize = cap_count(
        non_encoded_count,
        MAX_INDEX_ENTRIES,
        "pak non-encoded entry count",
    )?;
    let mut non_encoded = Vec::new();
    non_encoded
        .try_reserve_exact(non_encoded_count_usize)
        .map_err(|_| ArchiveError::AllocationFailed {
            requested: non_encoded_count_usize.saturating_mul(std::mem::size_of::<PakEntry>()),
        })?;
    for _ in 0..non_encoded_count_usize {
        non_encoded.push(parse_inline_entry(reader, footer.version, v8a)?);
    }
    let Some((directory_offset, directory_size)) = directory_index else {
        return Ok((Vec::new(), Vec::new()));
    };
    if directory_size == 0 || directory_size > MAX_INDEX_BYTES {
        return Err(ArchiveError::Bounds {
            field: "pak directory index size",
            value: directory_size,
            limit: MAX_INDEX_BYTES,
        });
    }
    let directory_len = usize::try_from(directory_size)
        .map_err(|_| ArchiveError::invalid("pak directory index", "size overflow"))?;
    let mut directory_bytes = read_at(
        file,
        file_len,
        directory_offset,
        directory_len,
        "pak full directory index",
    )?;
    if footer.encrypted_index {
        let key = index_key.ok_or(ArchiveError::Encrypted {
            context: "pak full directory index",
        })?;
        decrypt_aes256_ecb(key, &mut directory_bytes).map_err(|_| ArchiveError::Encrypted {
            context: "pak full directory index",
        })?;
    }
    let mut directory_reader = SafeReader::new(&directory_bytes);
    let directory_count = directory_reader.read_u32_le("pak directory count")?;
    let directory_count_usize =
        cap_count(directory_count, MAX_INDEX_ENTRIES, "pak directory count")?;
    let mut entries = Vec::new();
    entries
        .try_reserve_exact(file_count_usize.min(MAX_INDEX_ENTRIES))
        .map_err(|_| ArchiveError::AllocationFailed {
            requested: file_count_usize.saturating_mul(std::mem::size_of::<PakEntry>()),
        })?;
    let mut issues = Vec::new();
    for _ in 0..directory_count_usize {
        let directory_name = directory_reader.read_fstring("pak directory name")?;
        let entries_in_directory = directory_reader.read_u32_le("pak directory file count")?;
        let entries_in_directory_usize = cap_count(
            entries_in_directory,
            MAX_INDEX_ENTRIES,
            "pak directory file count",
        )?;
        for _ in 0..entries_in_directory_usize {
            let file_name = directory_reader.read_fstring("pak file name")?;
            let location = directory_reader.read_i32_le("pak file location")?;
            if location == i32::MIN {
                continue;
            }
            let path = join_pak_path(mount, &directory_name, &file_name);
            if location >= 0 {
                let encoded_offset = usize::try_from(location)
                    .map_err(|_| ArchiveError::invalid("pak file location", "negative value"))?;
                let Some(blob) = encoded_blob.get(encoded_offset..) else {
                    issues.push(PakIndexIssue {
                        block_offset: encoded_offset as u64,
                        detail: "encoded pak entry offset is out of bounds".to_string(),
                    });
                    continue;
                };
                match parse_encoded_entry(blob) {
                    Ok(mut entry) => {
                        entry.path = path;
                        push_capped_entry(&mut entries, entry)?;
                    }
                    Err(error) => issues.push(PakIndexIssue {
                        block_offset: encoded_offset as u64,
                        detail: error.to_string(),
                    }),
                }
            } else {
                let index = location
                    .unsigned_abs()
                    .checked_sub(1)
                    .and_then(|value| usize::try_from(value).ok());
                match index.and_then(|value| non_encoded.get(value)) {
                    Some(entry) => {
                        let mut entry = entry.clone();
                        entry.path = path;
                        push_capped_entry(&mut entries, entry)?;
                    }
                    None => issues.push(PakIndexIssue {
                        block_offset: 0,
                        detail: format!("invalid non-encoded pak entry reference {location}"),
                    }),
                }
            }
        }
    }
    Ok((entries, issues))
}

fn push_capped_entry(entries: &mut Vec<PakEntry>, entry: PakEntry) -> Result<(), ArchiveError> {
    let limit = u64::try_from(MAX_INDEX_ENTRIES).unwrap_or(u64::MAX);
    let next_count = u64::try_from(entries.len())
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    if next_count > limit {
        return Err(ArchiveError::Bounds {
            field: "pak directory entry count",
            value: next_count,
            limit,
        });
    }
    entries.push(entry);
    Ok(())
}

fn parse_encoded_entry(blob: &[u8]) -> Result<PakEntry, ArchiveError> {
    let mut reader = SafeReader::new(blob);
    let bits = reader.read_u32_le("encoded pak entry bitfield")?;
    let compression_index = (bits >> 23) & 0x3f;
    let encrypted = (bits & (1 << 22)) != 0;
    let block_count_u32 = (bits >> 6) & 0xffff;
    let block_count = cap_count(
        block_count_u32,
        MAX_BLOCKS_PER_ENTRY,
        "encoded pak block count",
    )?;
    let block_size_code = bits & 0x3f;
    let compression_block_size = if block_size_code == 0x3f {
        u64::from(reader.read_u32_le("encoded pak block size")?)
    } else {
        u64::from(block_size_code) << 11
    };
    let offset = if bits & (1 << 31) != 0 {
        u64::from(reader.read_u32_le("encoded pak offset")?)
    } else {
        reader.read_u64_le("encoded pak offset")?
    };
    let uncompressed_size = if bits & (1 << 30) != 0 {
        u64::from(reader.read_u32_le("encoded pak uncompressed size")?)
    } else {
        reader.read_u64_le("encoded pak uncompressed size")?
    };
    let compressed_size = if compression_index != 0 {
        if bits & (1 << 29) != 0 {
            u64::from(reader.read_u32_le("encoded pak compressed size")?)
        } else {
            reader.read_u64_le("encoded pak compressed size")?
        }
    } else {
        uncompressed_size
    };
    if uncompressed_size > MAX_ENTRY_DECOMPRESS_BYTES {
        return Err(ArchiveError::Bounds {
            field: "encoded pak uncompressed size",
            value: uncompressed_size,
            limit: MAX_ENTRY_DECOMPRESS_BYTES,
        });
    }
    if compressed_size > MAX_ENTRY_DECOMPRESS_BYTES {
        return Err(ArchiveError::Bounds {
            field: "encoded pak compressed size",
            value: compressed_size,
            limit: MAX_ENTRY_DECOMPRESS_BYTES,
        });
    }
    if compression_index != 0 && block_count == 0 && uncompressed_size > 0 {
        return Err(ArchiveError::invalid(
            "encoded pak entry",
            "compressed entry has no blocks",
        ));
    }
    if compression_index != 0 && block_count > 0 && compression_block_size > MAX_BLOCK_SIZE {
        return Err(ArchiveError::Bounds {
            field: "encoded pak block size",
            value: compression_block_size,
            limit: MAX_BLOCK_SIZE,
        });
    }
    let block_table_bytes = u64::try_from(block_count)
        .ok()
        .and_then(|count| count.checked_mul(16))
        .ok_or_else(|| ArchiveError::invalid("encoded pak entry", "block table overflow"))?;
    let record_size = 53u64
        .checked_add(if compression_index != 0 {
            4u64.checked_add(block_table_bytes)
                .ok_or_else(|| ArchiveError::invalid("encoded pak entry", "record size overflow"))?
        } else {
            0
        })
        .ok_or_else(|| ArchiveError::invalid("encoded pak entry", "record size overflow"))?;
    let mut blocks = Vec::new();
    if block_count > 0 {
        if block_count == 1 && !encrypted {
            let end = record_size
                .checked_add(compressed_size)
                .ok_or_else(|| ArchiveError::invalid("encoded pak entry", "block overflow"))?;
            validate_block_range(record_size, end)?;
            blocks.push(PakBlock {
                start: record_size,
                end,
            });
        } else {
            blocks
                .try_reserve_exact(block_count)
                .map_err(|_| ArchiveError::AllocationFailed {
                    requested: block_count.saturating_mul(16),
                })?;
            let mut cursor = record_size;
            for _ in 0..block_count {
                let size = u64::from(reader.read_u32_le("encoded pak block size")?);
                let end = cursor
                    .checked_add(size)
                    .ok_or_else(|| ArchiveError::invalid("encoded pak entry", "block overflow"))?;
                validate_block_range(cursor, end)?;
                blocks.push(PakBlock { start: cursor, end });
                let advance = if encrypted {
                    align_up_16(size).ok_or_else(|| {
                        ArchiveError::invalid("encoded pak entry", "block overflow")
                    })?
                } else {
                    size
                };
                cursor = cursor
                    .checked_add(advance)
                    .ok_or_else(|| ArchiveError::invalid("encoded pak entry", "cursor overflow"))?;
            }
        }
    }
    Ok(PakEntry {
        path: String::new(),
        offset,
        compressed_size,
        uncompressed_size,
        compression_index,
        compression_block_size,
        encrypted,
        blocks,
        encoded: true,
    })
}

struct InlineHeader {
    compressed_size: u64,
    uncompressed_size: u64,
    compression_index: u32,
    encrypted: bool,
    block_size: u64,
    blocks: Vec<PakBlock>,
    header_size: u64,
}

fn read_inline_header_from_file(
    file: &mut File,
    file_len: u64,
    offset: u64,
    version: u32,
    v8a: bool,
) -> Result<InlineHeader, ArchiveError> {
    let compression_width = if version == 8 && v8a { 1u64 } else { 4u64 };
    let base_len = 24u64
        .checked_add(compression_width)
        .and_then(|value| value.checked_add(if version == 1 { 8 } else { 0 }))
        .and_then(|value| value.checked_add(20))
        .ok_or_else(|| ArchiveError::invalid("pak entry header", "size overflow"))?;
    let base_len_usize = usize::try_from(base_len)
        .map_err(|_| ArchiveError::invalid("pak entry header", "size overflow"))?;
    let base = read_at(file, file_len, offset, base_len_usize, "pak entry header")?;
    let mut reader = SafeReader::new(&base);
    let _offset_field = reader.read_u64_le("pak entry header offset")?;
    let compressed_size = reader.read_u64_le("pak entry header compressed size")?;
    let uncompressed_size = reader.read_u64_le("pak entry header uncompressed size")?;
    let compression_index = if version == 8 && v8a {
        u32::from(reader.read_u8("pak entry header compression")?)
    } else {
        reader.read_u32_le("pak entry header compression")?
    };
    if version == 1 {
        reader.skip(8)?;
    }
    reader.skip(20)?;
    let mut header_size = base_len;
    let mut blocks = Vec::new();
    if version >= 3 && compression_index != 0 {
        let count_at = offset
            .checked_add(header_size)
            .ok_or_else(|| ArchiveError::invalid("pak entry header", "offset overflow"))?;
        let count_bytes = read_at(file, file_len, count_at, 4, "pak entry block count")?;
        let mut count_reader = SafeReader::new(&count_bytes);
        let count = count_reader.read_u32_le("pak entry block count")?;
        let count_usize = cap_count(count, MAX_BLOCKS_PER_ENTRY, "pak entry block count")?;
        let blocks_at = count_at
            .checked_add(4)
            .ok_or_else(|| ArchiveError::invalid("pak entry header", "offset overflow"))?;
        let blocks_len = count_usize
            .checked_mul(16)
            .ok_or_else(|| ArchiveError::invalid("pak entry header", "block table overflow"))?;
        let blocks_bytes = read_at(file, file_len, blocks_at, blocks_len, "pak entry blocks")?;
        let mut blocks_reader = SafeReader::new(&blocks_bytes);
        blocks
            .try_reserve_exact(count_usize)
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: blocks_len,
            })?;
        for _ in 0..count_usize {
            let start = blocks_reader.read_u64_le("pak entry block start")?;
            let end = blocks_reader.read_u64_le("pak entry block end")?;
            validate_block_range(start, end)?;
            blocks.push(PakBlock { start, end });
        }
        header_size = header_size
            .checked_add(4)
            .and_then(|value| value.checked_add(blocks_len as u64))
            .ok_or_else(|| ArchiveError::invalid("pak entry header", "size overflow"))?;
    }
    let (encrypted, block_size) = if version >= 3 {
        let tail_at = offset
            .checked_add(header_size)
            .ok_or_else(|| ArchiveError::invalid("pak entry header", "offset overflow"))?;
        let tail = read_at(file, file_len, tail_at, 5, "pak entry flags")?;
        let mut tail_reader = SafeReader::new(&tail);
        let flags = tail_reader.read_u8("pak entry flags")?;
        let block_size = u64::from(tail_reader.read_u32_le("pak entry block size")?);
        header_size = header_size
            .checked_add(5)
            .ok_or_else(|| ArchiveError::invalid("pak entry header", "size overflow"))?;
        (flags & 1 != 0, block_size)
    } else {
        (false, uncompressed_size)
    };
    Ok(InlineHeader {
        compressed_size,
        uncompressed_size,
        compression_index,
        encrypted,
        block_size,
        blocks,
        header_size,
    })
}

fn validate_block_range(start: u64, end: u64) -> Result<(), ArchiveError> {
    if end < start {
        return Err(ArchiveError::invalid(
            "pak block",
            "block end is before block start",
        ));
    }
    let len = end - start;
    if len > MAX_BLOCK_SIZE {
        return Err(ArchiveError::Block {
            block_offset: start,
            error: BlockError::TooLarge {
                requested: len,
                limit: MAX_BLOCK_SIZE,
            },
        });
    }
    Ok(())
}

fn cap_count(value: u32, limit: usize, field: &'static str) -> Result<usize, ArchiveError> {
    let value_u64 = u64::from(value);
    let limit_u64 = u64::try_from(limit).unwrap_or(u64::MAX);
    if value_u64 > limit_u64 {
        return Err(ArchiveError::Bounds {
            field,
            value: value_u64,
            limit: limit_u64,
        });
    }
    usize::try_from(value_u64).map_err(|_| ArchiveError::Bounds {
        field,
        value: value_u64,
        limit: limit_u64,
    })
}

fn join_pak_path(mount: &str, directory: &str, file: &str) -> String {
    let mut path = String::new();
    let mount_clean = mount.trim_matches(['/', '\\']);
    if !mount_clean.is_empty() {
        path.push_str(mount_clean);
        path.push('/');
    }
    let dir_clean = directory.trim_matches(['/', '\\']);
    if !dir_clean.is_empty() {
        path.push_str(dir_clean);
        if !dir_clean.ends_with('/') {
            path.push('/');
        }
    }
    path.push_str(file.trim_matches(['/', '\\']));
    path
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
        block_size: u32,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        put_u64(&mut out, 0); // in-data copy offset field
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
        out.push(0); // flags
        put_u32(&mut out, block_size);
        out
    }

    fn build_flat_pak(entries: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
        let mut data = Vec::new();
        let mut index_records = Vec::new();
        for (name, payload, method) in entries {
            let record_offset = data.len() as u64;
            let (stored, compression_index) = match method {
                CompressionMethod::None => (payload.to_vec(), 0u32),
                CompressionMethod::Zlib => {
                    let mut encoder =
                        flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                    encoder.write_all(payload).unwrap();
                    (encoder.finish().unwrap(), 1u32)
                }
                CompressionMethod::Oodle => (payload.to_vec(), 2u32),
                _ => (payload.to_vec(), 0u32),
            };
            let header_size = if compression_index != 0 { 73u64 } else { 53u64 };
            let blocks = if compression_index != 0 {
                vec![(header_size, header_size + stored.len() as u64)]
            } else {
                Vec::new()
            };
            let header = inline_header(
                stored.len() as u64,
                payload.len() as u64,
                compression_index,
                &blocks,
                262_144,
            );
            data.extend_from_slice(&header);
            data.extend_from_slice(&stored);
            index_records.push((name.to_string(), record_offset, header));
        }
        let index_offset = data.len() as u64;
        let mut index = Vec::new();
        put_fstring(&mut index, "../../../");
        put_u32(&mut index, index_records.len() as u32);
        for (name, record_offset, header) in &index_records {
            put_fstring(&mut index, name);
            let mut entry_header = header.clone();
            entry_header[0..8].copy_from_slice(&record_offset.to_le_bytes());
            index.extend_from_slice(&entry_header);
        }
        let index_size = index.len() as u64;
        let mut pak = data;
        pak.extend_from_slice(&index);
        pak.extend_from_slice(&[0u8; 16]); // guid
        pak.push(0); // encrypted index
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
        pak
    }

    #[test]
    fn reads_zlib_flat_pak_entry_and_prefix() {
        let dir = std::env::temp_dir().join(format!("projectr_pak_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pakchunk0-WindowsClient.pak");
        let payload = b"CID_123_TestHero WID_TestRifle ".repeat(30);
        let pak = build_flat_pak(&[(
            "../../../FortniteGame/Content/Items/CID_123_TestHero.uasset",
            &payload,
            CompressionMethod::Zlib,
        )]);
        std::fs::write(&path, pak).unwrap();
        let archive = PakArchive::open(&path).unwrap();
        assert_eq!(archive.footer().version, 8);
        assert_eq!(archive.entries().len(), 1);
        let entry = archive.entries().first().unwrap();
        assert!(entry.path.contains("CID_123_TestHero"));
        let full = archive.read_entry_prefix(entry, &[], 1024 * 1024).unwrap();
        assert_eq!(full, payload);
        let prefix = archive.read_entry_prefix(entry, &[], 16).unwrap();
        assert_eq!(prefix, payload[..16]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_pak_block_returns_block_offset_error() {
        let dir = std::env::temp_dir().join(format!("projectr_pakbad_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("corrupt.pak");
        let mut pak = build_flat_pak(&[(
            "bad.uasset",
            b"hello world hello world",
            CompressionMethod::Zlib,
        )]);
        // Corrupt the first payload byte after the in-data header.
        let header_size = 53 + 4 + 16;
        pak[header_size] ^= 0xff;
        std::fs::write(&path, pak).unwrap();
        let archive = PakArchive::open(&path).unwrap();
        let entry = archive.entries().first().unwrap();
        let error = archive.read_entry_prefix(entry, &[], 1024).unwrap_err();
        assert!(matches!(error, ArchiveError::Block { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn huge_pak_entry_size_is_rejected() {
        let limit_error = ArchiveError::Bounds {
            field: "pak uncompressed size",
            value: u64::MAX,
            limit: MAX_ENTRY_DECOMPRESS_BYTES,
        };
        assert!(limit_error.to_string().contains("exceeds limit"));
        let mut index = Vec::new();
        put_fstring(&mut index, "../../../");
        put_u32(&mut index, 1);
        put_fstring(&mut index, "huge.uasset");
        put_u64(&mut index, 0);
        put_u64(&mut index, 1);
        put_u64(&mut index, u64::MAX);
        put_u32(&mut index, 0);
        index.extend_from_slice(&[0u8; 20]);
        index.push(0);
        put_u32(&mut index, 0);
        let footer = PakFooter {
            version: 8,
            encrypted_index: false,
            index_offset: 0,
            index_size: index.len() as u64,
            index_hash: [0u8; 20],
            encryption_key_guid: [0u8; 16],
            frozen_index: false,
            compression_names: vec!["Zlib".to_string()],
        };
        let dir = std::env::temp_dir().join(format!("projectr_pakhuge_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut file = File::create(dir.join("dummy")).unwrap();
        let error = parse_pak_index(&index, &footer, false, &mut file, 0, None).unwrap_err();
        assert!(matches!(error, ArchiveError::Bounds { .. }));
        let mut blob = Vec::new();
        let bits: u32 = (1 << 31) | (1 << 30) | (1 << 29) | (1 << 23) | (1 << 6) | 32;
        put_u32(&mut blob, bits);
        put_u32(&mut blob, 100); // offset
        put_u32(&mut blob, 100); // uncompressed size
        put_u32(&mut blob, 50); // compressed size
        let parsed = parse_encoded_entry(&blob).unwrap();
        assert_eq!(parsed.offset, 100);
        assert_eq!(parsed.uncompressed_size, 100);
        assert_eq!(parsed.compressed_size, 50);
        assert_eq!(parsed.compression_index, 1);
        assert_eq!(
            parsed.blocks,
            vec![PakBlock {
                start: 73,
                end: 123
            }]
        );
        let mut huge_blob = blob.clone();
        huge_blob[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        huge_blob[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        huge_blob[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            parse_encoded_entry(&huge_blob),
            Err(ArchiveError::Block { .. })
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
