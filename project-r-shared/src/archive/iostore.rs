//! Safe Unreal Engine IoStore reader for `.utoc` and `.ucas` containers.
//!
//! Covers TOC versions 1 through 10 (Fortnite builds through v44.10+), with
//! explicit little-endian readers, checked big-endian 40-bit offset/length
//! fields, bounded allocation, per-chunk prefix reads and AES-256-ECB block
//! decryption when keys are supplied.

use super::decompress::{decompress_block, BlockError, CompressionMethod, MAX_BLOCK_SIZE};
use super::{
    align_up_16, decrypt_aes256_ecb, read_at, read_file_bounded, ArchiveError, SafeReader,
    MAX_COMPRESSION_BLOCKS, MAX_INDEX_BYTES, MAX_INDEX_ENTRIES,
};
use std::fs::File;
use std::path::{Path, PathBuf};

pub const TOC_MAGIC: &[u8; 16] = b"-==--==--==--==-";
pub const TOC_HEADER_SIZE: usize = 144;
pub const MAX_CHUNK_PREFIX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_METHOD_NAMES: usize = 256;
pub const MAX_METHOD_NAME_LENGTH: usize = 256;

/// Parsed `FIoStoreTocHeader`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IostoreTocHeader {
    pub version: u8,
    pub header_size: u32,
    pub entry_count: u32,
    pub compressed_block_count: u32,
    pub compressed_block_entry_size: u32,
    pub compression_method_name_count: u32,
    pub compression_method_name_length: u32,
    pub compression_block_size: u32,
    pub directory_index_size: u32,
    pub partition_count: u32,
    pub container_id: u64,
    pub encryption_key_guid: [u8; 16],
    pub container_flags: u8,
    pub encryption_method: u8,
    pub perfect_hash_seeds_count: u32,
    pub partition_size: u64,
    pub chunks_without_perfect_hash_count: u32,
}

impl IostoreTocHeader {
    /// Parse the fixed 144-byte TOC header and run all allocation-cap checks.
    pub fn parse(data: &[u8]) -> Result<Self, ArchiveError> {
        let mut reader = SafeReader::new(data);
        let magic = reader.read_array::<16>("utoc magic")?;
        if &magic != TOC_MAGIC {
            return Err(ArchiveError::InvalidMagic { context: "utoc header" });
        }
        let raw_version = reader.read_u8("utoc version")?;
        let version_u32 = u32::from(raw_version);
        if !(1..=10).contains(&version_u32) {
            return Err(ArchiveError::UnsupportedVersion {
                context: "utoc",
                version: version_u32,
            });
        }
        let _reserved0 = reader.read_u8("utoc reserved0")?;
        let _reserved1 = reader.read_u16_le("utoc reserved1")?;
        let header_size = reader.read_u32_le("utoc header size")?;
        if header_size as usize != TOC_HEADER_SIZE {
            return Err(ArchiveError::invalid(
                "utoc header",
                format!("header size {header_size} is not {TOC_HEADER_SIZE}"),
            ));
        }
        let entry_count = reader.read_u32_le("utoc entry count")?;
        cap_count(entry_count, MAX_INDEX_ENTRIES, "utoc entry count")?;
        let compressed_block_count = reader.read_u32_le("utoc compressed block count")?;
        cap_count(
            compressed_block_count,
            MAX_COMPRESSION_BLOCKS,
            "utoc compressed block count",
        )?;
        let compressed_block_entry_size = reader.read_u32_le("utoc compressed block entry size")?;
        if compressed_block_entry_size != 12 {
            return Err(ArchiveError::invalid(
                "utoc header",
                format!("compressed block entry size {compressed_block_entry_size} is not 12"),
            ));
        }
        let compression_method_name_count =
            reader.read_u32_le("utoc compression method name count")?;
        cap_count(
            compression_method_name_count,
            MAX_METHOD_NAMES,
            "utoc compression method name count",
        )?;
        let compression_method_name_length =
            reader.read_u32_le("utoc compression method name length")?;
        cap_count(
            compression_method_name_length,
            MAX_METHOD_NAME_LENGTH,
            "utoc compression method name length",
        )?;
        if compression_method_name_count > 0 && compression_method_name_length == 0 {
            return Err(ArchiveError::invalid(
                "utoc header",
                "zero compression method name length",
            ));
        }
        let compression_block_size = reader.read_u32_le("utoc compression block size")?;
        if compression_block_size == 0 {
            return Err(ArchiveError::invalid(
                "utoc header",
                "zero compression block size",
            ));
        }
        if u64::from(compression_block_size) > MAX_BLOCK_SIZE {
            return Err(ArchiveError::Bounds {
                field: "utoc compression block size",
                value: u64::from(compression_block_size),
                limit: MAX_BLOCK_SIZE,
            });
        }
        let directory_index_size = reader.read_u32_le("utoc directory index size")?;
        if u64::from(directory_index_size) > MAX_INDEX_BYTES {
            return Err(ArchiveError::Bounds {
                field: "utoc directory index size",
                value: u64::from(directory_index_size),
                limit: MAX_INDEX_BYTES,
            });
        }
        let raw_partition_count = reader.read_u32_le("utoc partition count")?;
        let partition_count = if version_u32 < 3 || raw_partition_count == 0 {
            1
        } else {
            raw_partition_count
        };
        cap_count(partition_count, MAX_INDEX_ENTRIES, "utoc partition count")?;
        let container_id = reader.read_u64_le("utoc container id")?;
        let encryption_key_guid = reader.read_array::<16>("utoc encryption key guid")?;
        let container_flags = reader.read_u8("utoc container flags")?;
        let encryption_method = reader.read_u8("utoc encryption method")?;
        let _reserved4 = reader.read_u16_le("utoc reserved4")?;
        let perfect_hash_seeds_count = reader.read_u32_le("utoc perfect hash seeds count")?;
        cap_count(
            perfect_hash_seeds_count,
            MAX_INDEX_ENTRIES,
            "utoc perfect hash seeds count",
        )?;
        let raw_partition_size = reader.read_u64_le("utoc partition size")?;
        let partition_size = if version_u32 < 3 {
            u64::MAX
        } else {
            if raw_partition_size == 0 {
                return Err(ArchiveError::invalid(
                    "utoc header",
                    "zero partition size",
                ));
            }
            raw_partition_size
        };
        let chunks_without_perfect_hash_count =
            reader.read_u32_le("utoc chunks without perfect hash count")?;
        cap_count(
            chunks_without_perfect_hash_count,
            MAX_INDEX_ENTRIES,
            "utoc chunks without perfect hash count",
        )?;
        let _reserved7 = reader.read_u32_le("utoc reserved7")?;
        let _reserved8 = reader.read_array::<40>("utoc reserved8")?;
        Ok(Self {
            version: raw_version,
            header_size,
            entry_count,
            compressed_block_count,
            compressed_block_entry_size,
            compression_method_name_count,
            compression_method_name_length,
            compression_block_size,
            directory_index_size,
            partition_count,
            container_id,
            encryption_key_guid,
            container_flags,
            encryption_method,
            perfect_hash_seeds_count,
            partition_size,
            chunks_without_perfect_hash_count,
        })
    }

    fn is_encrypted_flag(&self) -> bool {
        self.container_flags & 0x02 != 0
    }

    fn is_signed_flag(&self) -> bool {
        self.container_flags & 0x04 != 0
    }

    fn is_indexed_flag(&self) -> bool {
        self.container_flags & 0x08 != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IostoreChunkId {
    pub id: u64,
    pub index: u16,
    pub chunk_type: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IostoreChunkOffset {
    pub offset: u64,
    pub length: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IostoreCompressedBlock {
    pub offset: u64,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
    pub method_index: u8,
}

/// Opened `.utoc`/`.ucas` pair with bounded chunk reads.
#[derive(Debug, Clone)]
pub struct IostoreArchive {
    utoc_path: PathBuf,
    ucas_path: PathBuf,
    header: IostoreTocHeader,
    chunks: Vec<IostoreChunkId>,
    offsets: Vec<IostoreChunkOffset>,
    blocks: Vec<IostoreCompressedBlock>,
    method_names: Vec<String>,
    methods: Vec<Option<CompressionMethod>>,
}

impl IostoreArchive {
    /// Open a `.utoc` and locate its companion `.ucas` with the same stem.
    pub fn open(utoc_path: &Path) -> Result<Self, ArchiveError> {
        let bytes = read_file_bounded(utoc_path, MAX_INDEX_BYTES, "utoc size")?;
        let mut reader = SafeReader::new(&bytes);
        let header = IostoreTocHeader::parse(
            bytes
                .get(..TOC_HEADER_SIZE)
                .ok_or_else(|| ArchiveError::truncated("utoc header", TOC_HEADER_SIZE, bytes.len()))?,
        )?;
        reader.skip(TOC_HEADER_SIZE)?;
        let entry_count =
            cap_count(header.entry_count, MAX_INDEX_ENTRIES, "utoc entry count")?;
        let block_count = cap_count(
            header.compressed_block_count,
            MAX_COMPRESSION_BLOCKS,
            "utoc compressed block count",
        )?;

        let mut chunks = Vec::new();
        chunks
            .try_reserve_exact(entry_count)
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: entry_count.saturating_mul(12),
            })?;
        for _ in 0..entry_count {
            let id = reader.read_u64_le("utoc chunk id")?;
            let [hi, lo] = reader.read_array::<2>("utoc chunk index")?;
            let index = u16::from_be_bytes([hi, lo]);
            let _padding = reader.read_u8("utoc chunk padding")?;
            let chunk_type = reader.read_u8("utoc chunk type")?;
            chunks.push(IostoreChunkId {
                id,
                index,
                chunk_type,
            });
        }
        let mut offsets = Vec::new();
        offsets
            .try_reserve_exact(entry_count)
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: entry_count.saturating_mul(10),
            })?;
        for _ in 0..entry_count {
            let offset = reader.read_u40_be("utoc chunk offset")?;
            let length = reader.read_u40_be("utoc chunk length")?;
            offsets.push(IostoreChunkOffset { offset, length });
        }

        if header.version >= 4 {
            let seed_count = cap_count(
                header.perfect_hash_seeds_count,
                MAX_INDEX_ENTRIES,
                "utoc perfect hash seed count",
            )?;
            let seed_bytes = seed_count
                .checked_mul(4)
                .ok_or_else(|| ArchiveError::invalid("utoc perfect hash", "size overflow"))?;
            reader.skip(seed_bytes)?;
        } else if header.perfect_hash_seeds_count != 0 {
            return Err(ArchiveError::invalid(
                "utoc perfect hash",
                "seed count set before TOC version 4",
            ));
        }
        if header.version >= 5 {
            let overflow_count = cap_count(
                header.chunks_without_perfect_hash_count,
                MAX_INDEX_ENTRIES,
                "utoc perfect hash overflow count",
            )?;
            let overflow_bytes = overflow_count
                .checked_mul(4)
                .ok_or_else(|| ArchiveError::invalid("utoc perfect hash", "size overflow"))?;
            reader.skip(overflow_bytes)?;
        } else if header.chunks_without_perfect_hash_count != 0 {
            return Err(ArchiveError::invalid(
                "utoc perfect hash",
                "overflow count set before TOC version 5",
            ));
        }

        let mut blocks = Vec::new();
        blocks
            .try_reserve_exact(block_count)
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: block_count.saturating_mul(12),
            })?;
        for _ in 0..block_count {
            let offset = reader.read_u40_le("utoc block offset")?;
            let compressed_size = reader.read_u24_le("utoc block compressed size")?;
            let uncompressed_size = reader.read_u24_le("utoc block uncompressed size")?;
            let method_index = reader.read_u8("utoc block method index")?;
            blocks.push(IostoreCompressedBlock {
                offset,
                compressed_size,
                uncompressed_size,
                method_index,
            });
        }

        // TOC v10 AES-CTR adds one 12-byte IV per compression block and one
        // for the directory index when indexed.
        if header.version >= 10 && header.encryption_method == 2 {
            let iv_count = block_count
                .checked_add(usize::from(header.is_indexed_flag()))
                .ok_or_else(|| ArchiveError::invalid("utoc IVs", "count overflow"))?;
            let iv_bytes = iv_count
                .checked_mul(12)
                .ok_or_else(|| ArchiveError::invalid("utoc IVs", "size overflow"))?;
            reader.skip(iv_bytes)?;
        }

        let method_count = cap_count(
            header.compression_method_name_count,
            MAX_METHOD_NAMES,
            "utoc compression method name count",
        )?;
        let method_len = cap_count(
            header.compression_method_name_length,
            MAX_METHOD_NAME_LENGTH,
            "utoc compression method name length",
        )?;
        let mut method_names = Vec::new();
        let mut methods = Vec::new();
        method_names
            .try_reserve_exact(method_count.saturating_add(1))
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: method_count.saturating_mul(32),
            })?;
        methods
            .try_reserve_exact(method_count.saturating_add(1))
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: method_count.saturating_mul(32),
            })?;
        method_names.push("None".to_string());
        methods.push(Some(CompressionMethod::None));
        for _ in 0..method_count {
            let raw = reader.read_bytes(method_len)?;
            let name = decode_fixed_name(raw);
            let method = if name.is_empty() {
                Some(CompressionMethod::None)
            } else {
                CompressionMethod::parse_name(&name)
            };
            methods.push(method);
            method_names.push(name);
        }

        if header.is_signed_flag() {
            let hash_size = reader.read_i32_le("utoc signature hash size")?;
            if !(0..=1024).contains(&hash_size) {
                return Err(ArchiveError::invalid(
                    "utoc signature",
                    format!("bad signature hash size {hash_size}"),
                ));
            }
            let hash_size_usize = usize::try_from(hash_size)
                .map_err(|_| ArchiveError::invalid("utoc signature", "negative hash size"))?;
            let signatures = hash_size_usize
                .checked_mul(2)
                .and_then(|value| {
                    block_count
                        .checked_mul(20)
                        .and_then(|blocks_part| value.checked_add(blocks_part))
                })
                .ok_or_else(|| ArchiveError::invalid("utoc signature", "size overflow"))?;
            reader.skip(signatures)?;
        }
        if header.is_indexed_flag() && header.version >= 2 && header.directory_index_size > 0 {
            let directory_len = usize::try_from(header.directory_index_size)
                .map_err(|_| ArchiveError::invalid("utoc directory index", "size overflow"))?;
            reader.skip(directory_len)?;
        }

        Ok(Self {
            utoc_path: utoc_path.to_path_buf(),
            ucas_path: utoc_path.with_extension("ucas"),
            header,
            chunks,
            offsets,
            blocks,
            method_names,
            methods,
        })
    }

    pub fn header(&self) -> &IostoreTocHeader {
        &self.header
    }

    pub fn utoc_path(&self) -> &Path {
        &self.utoc_path
    }

    pub fn ucas_path(&self) -> &Path {
        &self.ucas_path
    }

    pub fn chunks(&self) -> &[IostoreChunkId] {
        &self.chunks
    }

    pub fn chunks_len(&self) -> usize {
        self.chunks.len()
    }

    pub fn method_names(&self) -> &[String] {
        &self.method_names
    }

    fn method_for_block(&self, index: u8) -> Result<CompressionMethod, ArchiveError> {
        if index == 0 {
            return Ok(CompressionMethod::None);
        }
        let index_usize = usize::from(index);
        match self.methods.get(index_usize) {
            Some(Some(method)) => Ok(*method),
            Some(None) => {
                let name = self
                    .method_names
                    .get(index_usize)
                    .filter(|name| !name.is_empty())
                    .cloned()
                    .unwrap_or_else(|| format!("utoc method slot {index}"));
                Err(ArchiveError::UnsupportedCodec { name })
            }
            None => Err(ArchiveError::UnsupportedCodec {
                name: format!("utoc method slot {index}"),
            }),
        }
    }

    /// Read up to `max_bytes` from the start of a chunk by chunk index.
    pub fn read_chunk(
        &self,
        chunk_index: usize,
        keys: &[[u8; 32]],
        max_bytes: usize,
    ) -> Result<Vec<u8>, ArchiveError> {
        if max_bytes > MAX_CHUNK_PREFIX_BYTES {
            return Err(ArchiveError::Bounds {
                field: "utoc prefix bytes",
                value: max_bytes as u64,
                limit: MAX_CHUNK_PREFIX_BYTES as u64,
            });
        }
        if self.header.is_encrypted_flag() && self.header.encryption_method == 2 {
            return Err(ArchiveError::Encrypted {
                context: "utoc AES-CTR container",
            });
        }
        let _chunk_id = self
            .chunks
            .get(chunk_index)
            .ok_or_else(|| ArchiveError::invalid("utoc chunk", "chunk index out of bounds"))?;
        let chunk = self
            .offsets
            .get(chunk_index)
            .ok_or_else(|| ArchiveError::invalid("utoc chunk", "offset index out of bounds"))?;
        if chunk.length == 0 {
            return Ok(Vec::new());
        }
        let block_size = u64::from(self.header.compression_block_size);
        let chunk_end = chunk
            .offset
            .checked_add(chunk.length)
            .ok_or_else(|| ArchiveError::invalid("utoc chunk", "chunk range overflow"))?;
        let last_byte = chunk_end
            .checked_sub(1)
            .ok_or_else(|| ArchiveError::invalid("utoc chunk", "empty chunk range"))?;
        let first_block = chunk.offset / block_size;
        let last_block = last_byte / block_size;
        let last_block_usize = usize::try_from(last_block)
            .map_err(|_| ArchiveError::invalid("utoc chunk", "block index overflow"))?;
        if last_block_usize >= self.blocks.len() {
            return Err(ArchiveError::invalid(
                "utoc chunk",
                format!(
                    "chunk needs block {last_block_usize} but the TOC has {} blocks",
                    self.blocks.len()
                ),
            ));
        }
        let target_prefix_u64 = chunk.length.min(max_bytes as u64);
        let target_prefix = usize::try_from(target_prefix_u64)
            .map_err(|_| ArchiveError::invalid("utoc chunk", "prefix size overflow"))?;
        let mut out: Vec<u8> = Vec::new();
        out.try_reserve_exact(target_prefix)
            .map_err(|_| ArchiveError::AllocationFailed {
                requested: target_prefix,
            })?;
        let mut block_index = first_block;
        while block_index <= last_block && out.len() < target_prefix {
            let block_index_usize = usize::try_from(block_index)
                .map_err(|_| ArchiveError::invalid("utoc chunk", "block index overflow"))?;
            let block = self.blocks.get(block_index_usize).ok_or_else(|| {
                ArchiveError::invalid("utoc chunk", "compression block index out of bounds")
            })?;
            let expected_u64 = u64::from(block.uncompressed_size);
            if expected_u64 == 0 {
                return Err(ArchiveError::Block {
                    block_offset: block.offset,
                    error: BlockError::Truncated {
                        expected: 1,
                        actual: 0,
                    },
                });
            }
            if expected_u64 > block_size || expected_u64 > MAX_BLOCK_SIZE {
                return Err(ArchiveError::Block {
                    block_offset: block.offset,
                    error: BlockError::TooLarge {
                        requested: expected_u64,
                        limit: block_size.min(MAX_BLOCK_SIZE),
                    },
                });
            }
            let compressed_u64 = u64::from(block.compressed_size);
            if compressed_u64 > MAX_BLOCK_SIZE {
                return Err(ArchiveError::Block {
                    block_offset: block.offset,
                    error: BlockError::TooLarge {
                        requested: compressed_u64,
                        limit: MAX_BLOCK_SIZE,
                    },
                });
            }
            if compressed_u64 == 0 {
                return Err(ArchiveError::Block {
                    block_offset: block.offset,
                    error: BlockError::Truncated {
                        expected: usize::try_from(expected_u64).unwrap_or(usize::MAX),
                        actual: 0,
                    },
                });
            }
            let method = self.method_for_block(block.method_index)?;
            let partition_size = if self.header.partition_size == 0 {
                u64::MAX
            } else {
                self.header.partition_size
            };
            let partition_index = block.offset / partition_size;
            let within_partition = block.offset % partition_size;
            let partition_path = partition_path(&self.ucas_path, partition_index);
            let mut file = File::open(&partition_path).map_err(ArchiveError::io)?;
            let file_len = file.metadata().map_err(ArchiveError::io)?.len();
            let compressed_len = usize::try_from(compressed_u64)
                .map_err(|_| ArchiveError::invalid("ucas block", "size overflow"))?;
            let decoded = if self.header.is_encrypted_flag() {
                let aligned = align_up_16(compressed_u64)
                    .ok_or_else(|| ArchiveError::invalid("ucas block", "size overflow"))?;
                if aligned > MAX_BLOCK_SIZE {
                    return Err(ArchiveError::Block {
                        block_offset: block.offset,
                        error: BlockError::TooLarge {
                            requested: aligned,
                            limit: MAX_BLOCK_SIZE,
                        },
                    });
                }
                let aligned_len = usize::try_from(aligned)
                    .map_err(|_| ArchiveError::invalid("ucas block", "size overflow"))?;
                let raw = read_at(
                    &mut file,
                    file_len,
                    within_partition,
                    aligned_len,
                    "ucas encrypted block",
                )?;
                if keys.is_empty() {
                    return Err(ArchiveError::Encrypted {
                        context: "ucas block",
                    });
                }
                let mut last_error: Option<BlockError> = None;
                let mut decoded = None;
                for key in keys {
                    let mut candidate = raw.clone();
                    if decrypt_aes256_ecb(key, &mut candidate).is_err() {
                        continue;
                    }
                    candidate.truncate(compressed_len);
                    match decompress_block(method, &candidate, expected_u64) {
                        Ok(bytes) => {
                            decoded = Some(bytes);
                            break;
                        }
                        Err(error) => last_error = Some(error),
                    }
                }
                match (decoded, last_error) {
                    (Some(bytes), _) => bytes,
                    (None, Some(error)) => {
                        return Err(ArchiveError::Block {
                            block_offset: block.offset,
                            error,
                        });
                    }
                    (None, None) => {
                        return Err(ArchiveError::Encrypted {
                            context: "ucas block",
                        });
                    }
                }
            } else {
                let raw = read_at(
                    &mut file,
                    file_len,
                    within_partition,
                    compressed_len,
                    "ucas block",
                )?;
                decompress_block(method, &raw, expected_u64).map_err(|error| ArchiveError::Block {
                    block_offset: block.offset,
                    error,
                })?
            };
            let block_logical_start = block_index
                .checked_mul(block_size)
                .ok_or_else(|| ArchiveError::invalid("utoc chunk", "logical block overflow"))?;
            let block_logical_end = block_logical_start
                .checked_add(expected_u64)
                .ok_or_else(|| ArchiveError::invalid("utoc chunk", "logical block overflow"))?;
            let overlap_start = chunk.offset.max(block_logical_start);
            let overlap_end = chunk_end.min(block_logical_end);
            if overlap_start < overlap_end {
                let local_start = usize::try_from(overlap_start - block_logical_start)
                    .map_err(|_| ArchiveError::invalid("utoc chunk", "local offset overflow"))?;
                let local_end = usize::try_from(overlap_end - block_logical_start)
                    .map_err(|_| ArchiveError::invalid("utoc chunk", "local offset overflow"))?;
                let piece = decoded.get(local_start..local_end).ok_or_else(|| {
                    ArchiveError::invalid("utoc chunk", "decoded block range left bounds")
                })?;
                let remaining_prefix = target_prefix.saturating_sub(out.len());
                let take = piece.len().min(remaining_prefix);
                let prefix = piece.get(..take).ok_or_else(|| {
                    ArchiveError::invalid("utoc chunk", "decoded prefix left bounds")
                })?;
                out.extend_from_slice(prefix);
            }
            block_index = block_index
                .checked_add(1)
                .ok_or_else(|| ArchiveError::invalid("utoc chunk", "block cursor overflow"))?;
        }
        if out.len() < target_prefix {
            return Err(ArchiveError::Truncated {
                context: "ucas chunk blocks",
                needed: target_prefix,
                available: out.len(),
            });
        }
        Ok(out)
    }
}

fn partition_path(base: &Path, index: u64) -> PathBuf {
    if index == 0 {
        return base.to_path_buf();
    }
    let stem = base
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("partition");
    let extension = base
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("ucas");
    base.with_file_name(format!("{stem}_s{index}.{extension}"))
}

fn decode_fixed_name(raw: &[u8]) -> String {
    let end = raw
        .iter()
        .rposition(|byte| *byte != 0)
        .map(|position| position.saturating_add(1))
        .unwrap_or(0);
    raw.get(..end)
        .map(|name| String::from_utf8_lossy(name).trim().to_string())
        .unwrap_or_default()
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

    fn put_u24_le(out: &mut Vec<u8>, value: u32) {
        out.push((value & 0xff) as u8);
        out.push(((value >> 8) & 0xff) as u8);
        out.push(((value >> 16) & 0xff) as u8);
    }

    fn put_u40_le(out: &mut Vec<u8>, value: u64) {
        for shift in [0, 8, 16, 24, 32] {
            out.push(((value >> shift) & 0xff) as u8);
        }
    }

    fn put_u40_be(out: &mut Vec<u8>, value: u64) {
        for shift in [32u32, 24, 16, 8, 0] {
            out.push(((value >> shift) & 0xff) as u8);
        }
    }

    fn build_toc(
        methods: &[&str],
        blocks: &[(u64, u32, u32, u8)],
        chunk_offset: u64,
        chunk_len: u64,
        flags: u8,
    ) -> Vec<u8> {
        let mut toc = Vec::new();
        toc.extend_from_slice(TOC_MAGIC);
        toc.push(4); // version 4 (perfect hash seeds)
        toc.push(0);
        toc.extend_from_slice(&0u16.to_le_bytes());
        toc.extend_from_slice(&(TOC_HEADER_SIZE as u32).to_le_bytes());
        toc.extend_from_slice(&1u32.to_le_bytes()); // entry count
        toc.extend_from_slice(&(blocks.len() as u32).to_le_bytes());
        toc.extend_from_slice(&12u32.to_le_bytes());
        toc.extend_from_slice(&(methods.len() as u32).to_le_bytes());
        toc.extend_from_slice(&32u32.to_le_bytes());
        toc.extend_from_slice(&65536u32.to_le_bytes());
        toc.extend_from_slice(&0u32.to_le_bytes()); // directory index size
        toc.extend_from_slice(&1u32.to_le_bytes()); // partition count
        toc.extend_from_slice(&0xDEAD_BEEFu64.to_le_bytes());
        toc.extend_from_slice(&[0u8; 16]);
        toc.push(flags);
        toc.push(0);
        toc.extend_from_slice(&0u16.to_le_bytes());
        toc.extend_from_slice(&1u32.to_le_bytes()); // perfect hash seeds count
        toc.extend_from_slice(&u64::MAX.to_le_bytes());
        toc.extend_from_slice(&0u32.to_le_bytes());
        toc.extend_from_slice(&0u32.to_le_bytes());
        toc.extend_from_slice(&[0u8; 40]);
        assert_eq!(toc.len(), TOC_HEADER_SIZE);

        // One FIoChunkId (chunk type 1 = ExportBundleData on UE5).
        toc.extend_from_slice(&0x1234_5678_9ABC_DEF0u64.to_le_bytes());
        toc.extend_from_slice(&0u16.to_be_bytes());
        toc.push(0);
        toc.push(1);
        put_u40_be(&mut toc, chunk_offset);
        put_u40_be(&mut toc, chunk_len);
        toc.extend_from_slice(&0i32.to_le_bytes()); // perfect hash seed
        for (offset, compressed, uncompressed, method_index) in blocks {
            put_u40_le(&mut toc, *offset);
            put_u24_le(&mut toc, *compressed);
            put_u24_le(&mut toc, *uncompressed);
            toc.push(*method_index);
        }
        for name in methods {
            let mut slot = [0u8; 32];
            let bytes = name.as_bytes();
            let len = bytes.len().min(31);
            slot[..len].copy_from_slice(&bytes[..len]);
            toc.extend_from_slice(&slot);
        }
        toc
    }

    fn temp_pair(name: &str, toc: &[u8], ucas: &[u8]) -> (PathBuf, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("projectr_utoc_{}_{}", name, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let utoc = dir.join("Container.utoc");
        let ucas_path = dir.join("Container.ucas");
        std::fs::write(&utoc, toc).unwrap();
        std::fs::write(&ucas_path, ucas).unwrap();
        (utoc, dir)
    }

    #[test]
    fn reads_uncompressed_and_prefixed_chunks() {
        let payload = b"Hello IoSt!";
        let toc = build_toc(&[], &[(0, payload.len() as u32, payload.len() as u32, 0)], 0, payload.len() as u64, 0);
        let (utoc, dir) = temp_pair("plain", &toc, payload);
        let archive = IostoreArchive::open(&utoc).unwrap();
        assert_eq!(archive.header().version, 4);
        assert_eq!(archive.chunks_len(), 1);
        assert_eq!(archive.read_chunk(0, &[], 1024).unwrap(), payload);
        assert_eq!(archive.read_chunk(0, &[], 5).unwrap(), b"Hello");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes_zlib_and_oodle_ucas_blocks() {
        let payload = b"CID_55_ZlibHero WID_55_Rifle".repeat(10);
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&payload).unwrap();
        let compressed = encoder.finish().unwrap();
        let toc = build_toc(
            &["Zlib"],
            &[(0, compressed.len() as u32, payload.len() as u32, 1)],
            0,
            payload.len() as u64,
            1,
        );
        let (utoc, dir) = temp_pair("zlib", &toc, &compressed);
        let archive = IostoreArchive::open(&utoc).unwrap();
        assert_eq!(archive.read_chunk(0, &[], 1024 * 1024).unwrap(), payload);
        let _ = std::fs::remove_dir_all(&dir);

        let oodle = include_bytes!("../../tests/fixtures/oodle_kraken_single_symbol.ooz");
        let toc = build_toc(
            &["Oodle"],
            &[(0, oodle.len() as u32, 100, 1)],
            0,
            100,
            1,
        );
        let (utoc, dir) = temp_pair("oodle", &toc, oodle);
        let archive = IostoreArchive::open(&utoc).unwrap();
        let decoded = archive.read_chunk(0, &[], 1024).unwrap();
        assert_eq!(decoded, vec![b'A'; 100]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_corrupt_blocks_and_huge_headers() {
        let mut bad = Vec::new();
        bad.extend_from_slice(b"not-zlib-payload");
        let toc = build_toc(
            &["Zlib"],
            &[(0, bad.len() as u32, 64, 1)],
            0,
            64,
            1,
        );
        let (utoc, dir) = temp_pair("bad", &toc, &bad);
        let archive = IostoreArchive::open(&utoc).unwrap();
        let error = archive.read_chunk(0, &[], 1024).unwrap_err();
        assert!(matches!(error, ArchiveError::Block { block_offset: 0, .. }));
        let _ = std::fs::remove_dir_all(&dir);

        let mut huge = build_toc(&[], &[], 0, 0, 0);
        huge[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            IostoreArchive::open(Path::new("/nonexistent/huge.utoc")),
            Err(ArchiveError::Io(_))
        ));
        let error = IostoreTocHeader::parse(&huge).unwrap_err();
        assert!(matches!(error, ArchiveError::Bounds { .. }));

        let toc = build_toc(
            &["FutureCodec"],
            &[(0, 4, 4, 1)],
            0,
            4,
            1,
        );
        let (utoc, dir) = temp_pair("future", &toc, b"abcd");
        let archive = IostoreArchive::open(&utoc).unwrap();
        let error = archive.read_chunk(0, &[], 1024).unwrap_err();
        assert!(matches!(error, ArchiveError::UnsupportedCodec { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
