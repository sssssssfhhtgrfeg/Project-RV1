//! Safe Unreal Engine 5 Zen package header and FName batch reader.
//!
//! Parses the `FZenPackageSummary` (pre-5.3 40-byte and 5.3+ 52-byte shapes),
//! optional versioning info, optional cell offsets (UE 5.5+), and the
//! serialized FName batch. Every offset and count is checked before use.

use super::{ArchiveError, SafeReader};

pub const MAX_ZEN_HEADER_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_ZEN_NAMES: usize = 1_000_000;
pub const MAX_NAME_BATCH_BYTES: usize = 64 * 1024 * 1024;
const MAX_CUSTOM_VERSIONS: i32 = 65_536;

/// `FZenPackageSummary` fields needed to locate the name map and export maps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZenPackageSummary {
    pub has_versioning_info: bool,
    pub header_size: u32,
    pub name_index: u32,
    pub name_number: u32,
    pub package_flags: u32,
    pub cooked_header_size: u32,
    pub imported_public_export_hashes_offset: i32,
    pub import_map_offset: i32,
    pub export_map_offset: i32,
    pub export_bundle_entries_offset: i32,
    pub dependency_bundle_headers_offset: Option<i32>,
    pub dependency_bundle_entries_offset: Option<i32>,
    pub imported_package_names_offset: Option<i32>,
}

/// Parsed `FZenPackageVersioningInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZenPackageVersioningInfo {
    pub zen_version: u32,
    pub package_version_ue4: i32,
    pub package_version_ue5: i32,
    pub licensee_version: i32,
    pub custom_version_count: usize,
}

/// Serialized FName batch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZenNameBatch {
    names: Vec<String>,
}

impl ZenNameBatch {
    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

/// Parsed Zen package header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZenPackageHeader {
    pub summary: ZenPackageSummary,
    pub versioning_info: Option<ZenPackageVersioningInfo>,
    pub package_name: String,
    pub name_batch: ZenNameBatch,
    pub header_size: u32,
}

impl ZenPackageHeader {
    pub fn names(&self) -> &[String] {
        self.name_batch.names()
    }
}

/// Parse the Zen package header from the start of an export bundle chunk.
pub fn parse_zen_package_header(data: &[u8]) -> Result<ZenPackageHeader, ArchiveError> {
    if data.len() < 40 {
        return Err(ArchiveError::truncated(
            "zen package summary",
            40,
            data.len(),
        ));
    }
    let mut last_error: Option<ArchiveError> = None;
    // UE 5.3+ has three extra summary offsets (52 bytes); UE 5.0-5.2 has 40.
    for summary_size in [52usize, 40usize] {
        if data.len() < summary_size {
            last_error = Some(ArchiveError::truncated(
                "zen package summary",
                summary_size,
                data.len(),
            ));
            continue;
        }
        match parse_with_summary_size(data, summary_size) {
            Ok(header) => return Ok(header),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| ArchiveError::invalid("zen package", "invalid header")))
}

/// Parse a serialized FName batch and return the batch plus the bytes used.
pub fn parse_fname_batch(data: &[u8]) -> Result<(ZenNameBatch, usize), ArchiveError> {
    let mut reader = SafeReader::new(data);
    let num_raw = reader.read_u32_le("fname batch count")?;
    if num_raw == 0 {
        return Ok((ZenNameBatch::default(), reader.position()));
    }
    if u64::from(num_raw) > MAX_ZEN_NAMES as u64 {
        return Err(ArchiveError::Bounds {
            field: "fname batch count",
            value: u64::from(num_raw),
            limit: MAX_ZEN_NAMES as u64,
        });
    }
    let num = usize::try_from(num_raw)
        .map_err(|_| ArchiveError::invalid("fname batch", "count overflow"))?;
    let num_string_bytes_raw = reader.read_u32_le("fname batch string bytes")?;
    if u64::from(num_string_bytes_raw) > MAX_NAME_BATCH_BYTES as u64 {
        return Err(ArchiveError::Bounds {
            field: "fname batch string bytes",
            value: u64::from(num_string_bytes_raw),
            limit: MAX_NAME_BATCH_BYTES as u64,
        });
    }
    let num_string_bytes = usize::try_from(num_string_bytes_raw)
        .map_err(|_| ArchiveError::invalid("fname batch", "string byte count overflow"))?;
    if num_string_bytes > reader.remaining() {
        return Err(ArchiveError::truncated(
            "fname batch strings",
            num_string_bytes,
            reader.remaining(),
        ));
    }
    let _hash_version = reader.read_u64_le("fname batch hash version")?;
    let hash_bytes = num
        .checked_mul(8)
        .ok_or_else(|| ArchiveError::invalid("fname batch", "hash table overflow"))?;
    reader.skip(hash_bytes)?;
    let mut headers: Vec<[u8; 2]> = Vec::new();
    headers
        .try_reserve_exact(num)
        .map_err(|_| ArchiveError::AllocationFailed {
            requested: num.saturating_mul(2),
        })?;
    for _ in 0..num {
        headers.push(reader.read_array::<2>("fname entry header")?);
    }
    let mut names: Vec<String> = Vec::new();
    names
        .try_reserve_exact(num)
        .map_err(|_| ArchiveError::AllocationFailed {
            requested: num.saturating_mul(std::mem::size_of::<String>()),
        })?;
    let mut consumed = 0usize;
    for [first, second] in headers {
        let is_utf16 = first & 0x80 != 0;
        let length = (usize::from(first & 0x7f) << 8) | usize::from(second);
        let byte_len = if is_utf16 {
            length
                .checked_mul(2)
                .ok_or_else(|| ArchiveError::invalid("fname batch", "name length overflow"))?
        } else {
            length
        };
        let new_consumed = consumed
            .checked_add(byte_len)
            .ok_or_else(|| ArchiveError::invalid("fname batch", "string byte count overflow"))?;
        if new_consumed > num_string_bytes {
            return Err(ArchiveError::invalid(
                "fname batch",
                "name strings exceed the declared string byte count",
            ));
        }
        let raw = reader.read_bytes(byte_len)?;
        let name = if is_utf16 {
            let mut units: Vec<u16> = Vec::new();
            units
                .try_reserve_exact(length)
                .map_err(|_| ArchiveError::AllocationFailed {
                    requested: byte_len,
                })?;
            for pair in raw.as_chunks::<2>().0 {
                units.push(u16::from_le_bytes(*pair));
            }
            String::from_utf16(&units)
                .map_err(|_| ArchiveError::invalid("fname batch", "invalid UTF-16 name"))?
        } else {
            String::from_utf8_lossy(raw).into_owned()
        };
        names.push(name);
        consumed = new_consumed;
    }
    if consumed < num_string_bytes {
        let padding = num_string_bytes
            .checked_sub(consumed)
            .ok_or_else(|| ArchiveError::invalid("fname batch", "string cursor overflow"))?;
        reader.skip(padding)?;
    }
    Ok((ZenNameBatch { names }, reader.position()))
}

fn parse_with_summary_size(
    data: &[u8],
    summary_size: usize,
) -> Result<ZenPackageHeader, ArchiveError> {
    let mut reader = SafeReader::new(data);
    let has_versioning_raw = reader.read_u32_le("zen versioning flag")?;
    if has_versioning_raw > 1 {
        return Err(ArchiveError::invalid(
            "zen package summary",
            format!("bad versioning flag {has_versioning_raw}"),
        ));
    }
    let has_versioning_info = has_versioning_raw != 0;
    let header_size_raw = reader.read_u32_le("zen header size")?;
    let header_size = usize::try_from(header_size_raw)
        .map_err(|_| ArchiveError::invalid("zen package summary", "header size overflow"))?;
    if header_size < summary_size {
        return Err(ArchiveError::invalid(
            "zen package summary",
            format!("header size {header_size} is smaller than the summary"),
        ));
    }
    if header_size > data.len() {
        return Err(ArchiveError::truncated(
            "zen package header",
            header_size,
            data.len(),
        ));
    }
    if header_size > MAX_ZEN_HEADER_BYTES {
        return Err(ArchiveError::Bounds {
            field: "zen header size",
            value: header_size as u64,
            limit: MAX_ZEN_HEADER_BYTES as u64,
        });
    }
    let name_index = reader.read_u32_le("zen package name index")?;
    let name_number = reader.read_u32_le("zen package name number")?;
    let package_flags = reader.read_u32_le("zen package flags")?;
    let cooked_header_size = reader.read_u32_le("zen cooked header size")?;
    let imported_public_export_hashes_offset =
        reader.read_i32_le("zen imported public export hashes offset")?;
    let import_map_offset = reader.read_i32_le("zen import map offset")?;
    let export_map_offset = reader.read_i32_le("zen export map offset")?;
    let export_bundle_entries_offset = reader.read_i32_le("zen export bundle entries offset")?;
    let (
        dependency_bundle_headers_offset,
        dependency_bundle_entries_offset,
        imported_package_names_offset,
    ) = if summary_size >= 52 {
        (
            Some(reader.read_i32_le("zen dependency bundle headers offset")?),
            Some(reader.read_i32_le("zen dependency bundle entries offset")?),
            Some(reader.read_i32_le("zen imported package names offset")?),
        )
    } else {
        (None, None, None)
    };
    for (name, offset) in [
        (
            "imported public export hashes",
            imported_public_export_hashes_offset,
        ),
        ("import map", import_map_offset),
        ("export map", export_map_offset),
        ("export bundle entries", export_bundle_entries_offset),
    ] {
        if offset < 0 {
            return Err(ArchiveError::invalid(
                "zen package summary",
                format!("negative {name} offset {offset}"),
            ));
        }
    }
    let body = data
        .get(summary_size..header_size)
        .ok_or_else(|| ArchiveError::truncated("zen package body", header_size, data.len()))?;
    let mut body_reader = SafeReader::new(body);
    let versioning_info = if has_versioning_info {
        Some(parse_versioning_info(&mut body_reader)?)
    } else {
        None
    };
    let mut candidate_positions = Vec::new();
    candidate_positions.push(body_reader.position());
    if let Some(with_cells) = body_reader.position().checked_add(8) {
        if with_cells < body.len() {
            candidate_positions.push(with_cells);
        }
    }
    let mut last_error: Option<ArchiveError> = None;
    for position in candidate_positions {
        let Some(rest) = body.get(position..) else {
            continue;
        };
        match parse_fname_batch(rest) {
            Ok((name_batch, _used)) => {
                if name_batch.is_empty() {
                    last_error = Some(ArchiveError::invalid("zen name batch", "empty name batch"));
                    continue;
                }
                let mapped_index = name_index & 0x3FFF_FFFF;
                let index = usize::try_from(mapped_index)
                    .map_err(|_| ArchiveError::invalid("zen package name", "index overflow"))?;
                let Some(base) = name_batch.names().get(index) else {
                    last_error = Some(ArchiveError::InvalidData {
                        context: "zen package name",
                        detail: format!(
                            "name index {index} is outside the {}-entry name map",
                            name_batch.len()
                        ),
                    });
                    continue;
                };
                let package_name = if name_number == 0 {
                    base.clone()
                } else {
                    format!("{}_{}", base, name_number.saturating_sub(1))
                };
                return Ok(ZenPackageHeader {
                    summary: ZenPackageSummary {
                        has_versioning_info,
                        header_size: header_size_raw,
                        name_index,
                        name_number,
                        package_flags,
                        cooked_header_size,
                        imported_public_export_hashes_offset,
                        import_map_offset,
                        export_map_offset,
                        export_bundle_entries_offset,
                        dependency_bundle_headers_offset,
                        dependency_bundle_entries_offset,
                        imported_package_names_offset,
                    },
                    versioning_info,
                    package_name,
                    name_batch,
                    header_size: header_size_raw,
                });
            }
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| ArchiveError::invalid("zen name batch", "name map not found")))
}

fn parse_versioning_info(
    reader: &mut SafeReader<'_>,
) -> Result<ZenPackageVersioningInfo, ArchiveError> {
    let zen_version = reader.read_u32_le("zen version")?;
    let package_version_ue4 = reader.read_i32_le("zen package version UE4")?;
    let package_version_ue5 = reader.read_i32_le("zen package version UE5")?;
    let licensee_version = reader.read_i32_le("zen licensee version")?;
    let custom_version_count_raw = reader.read_i32_le("zen custom version count")?;
    if !(0..=MAX_CUSTOM_VERSIONS).contains(&custom_version_count_raw) {
        return Err(ArchiveError::Bounds {
            field: "zen custom version count",
            value: u64::try_from(custom_version_count_raw).unwrap_or(0),
            limit: u64::try_from(MAX_CUSTOM_VERSIONS).unwrap_or(65_536),
        });
    }
    let custom_version_count = usize::try_from(custom_version_count_raw)
        .map_err(|_| ArchiveError::invalid("zen custom versions", "negative count"))?;
    // Cooked Zen packages use the optimized container: GUID (16 bytes) +
    // version (i32) per entry.
    let custom_bytes = custom_version_count
        .checked_mul(20)
        .ok_or_else(|| ArchiveError::invalid("zen custom versions", "size overflow"))?;
    reader.skip(custom_bytes)?;
    Ok(ZenPackageVersioningInfo {
        zen_version,
        package_version_ue4,
        package_version_ue5,
        licensee_version,
        custom_version_count,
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

    fn put_u32(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn put_i32(out: &mut Vec<u8>, value: i32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn name_batch(names: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        put_u32(&mut out, names.len() as u32);
        let total: usize = names.iter().map(|name| name.len()).sum();
        put_u32(&mut out, total as u32);
        out.extend_from_slice(&0u64.to_le_bytes()); // hash version
        for _ in names {
            out.extend_from_slice(&0u64.to_le_bytes()); // hash
        }
        for name in names {
            let len = name.len();
            out.push(((len >> 8) & 0x7f) as u8);
            out.push((len & 0xff) as u8);
        }
        for name in names {
            out.extend_from_slice(name.as_bytes());
        }
        out
    }

    fn zen_header(body: &[u8], has_versioning: u32, header_size: usize) -> Vec<u8> {
        let mut out = Vec::new();
        put_u32(&mut out, has_versioning);
        put_u32(&mut out, header_size as u32);
        put_u32(&mut out, 0); // name index
        put_u32(&mut out, 0); // name number
        put_u32(&mut out, 0); // package flags
        put_u32(&mut out, 0); // cooked header size
        put_i32(&mut out, header_size as i32);
        put_i32(&mut out, header_size as i32);
        put_i32(&mut out, header_size as i32);
        put_i32(&mut out, header_size as i32);
        put_i32(&mut out, header_size as i32);
        put_i32(&mut out, header_size as i32);
        put_i32(&mut out, header_size as i32);
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn parses_summary_and_fname_batch() {
        let batch = name_batch(&[
            "/Game/Items/CID_123_TestHero",
            "FortWeaponItemDefinition",
            "Boss_StormKing",
        ]);
        let header_size = 52 + batch.len();
        let header = zen_header(&batch, 0, header_size);
        let parsed = parse_zen_package_header(&header).unwrap();
        assert_eq!(parsed.package_name, "/Game/Items/CID_123_TestHero");
        assert_eq!(parsed.names().len(), 3);
        assert_eq!(parsed.summary.header_size as usize, header_size);
        assert!(parsed.versioning_info.is_none());
    }

    #[test]
    fn parses_versioning_info_and_cell_offsets() {
        let batch = name_batch(&["/Game/Athena/Items/Cosmetics/CID_777_Hero"]);
        let mut body = Vec::new();
        put_u32(&mut body, 4); // zen version
        put_i32(&mut body, 522); // UE4 file version
        put_i32(&mut body, 1009); // UE5 file version
        put_i32(&mut body, 0); // licensee version
        put_i32(&mut body, 1); // one custom version
        body.extend_from_slice(&[0u8; 16]); // custom GUID
        put_i32(&mut body, 7); // custom version value
        let header_size = 52 + body.len() + batch.len();
        body.extend_from_slice(&batch);
        let header = zen_header(&body, 1, header_size);
        let parsed = parse_zen_package_header(&header).unwrap();
        let versioning = parsed.versioning_info.unwrap();
        assert_eq!(versioning.package_version_ue5, 1009);
        assert_eq!(versioning.custom_version_count, 1);
        assert_eq!(
            parsed.package_name,
            "/Game/Athena/Items/Cosmetics/CID_777_Hero"
        );

        // UE 5.5+ inserts 8 bytes of cell offsets before the name batch.
        let mut with_cells = Vec::new();
        put_u32(&mut with_cells, 0);
        put_i32(&mut with_cells, 0);
        with_cells.extend_from_slice(&batch);
        let header_size = 52 + with_cells.len();
        let header = zen_header(&with_cells, 0, header_size);
        let parsed = parse_zen_package_header(&header).unwrap();
        assert_eq!(
            parsed.package_name,
            "/Game/Athena/Items/Cosmetics/CID_777_Hero"
        );
    }

    #[test]
    fn rejects_huge_or_truncated_name_maps_without_panicking() {
        let mut huge = Vec::new();
        put_u32(&mut huge, u32::MAX);
        assert!(matches!(
            parse_fname_batch(&huge),
            Err(ArchiveError::Bounds { .. })
        ));

        let mut huge_strings = Vec::new();
        put_u32(&mut huge_strings, 1);
        put_u32(&mut huge_strings, u32::MAX);
        huge_strings.extend_from_slice(&0u64.to_le_bytes());
        assert!(matches!(
            parse_fname_batch(&huge_strings),
            Err(ArchiveError::Bounds { .. } | ArchiveError::Truncated { .. })
        ));

        let mut truncated_header = zen_header(&[], 0, 52);
        truncated_header[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_zen_package_header(&truncated_header).is_err());
        assert!(parse_zen_package_header(&[0u8; 8]).is_err());

        // UTF-16 name "Hi" (header high bit set, length 2 code units).
        let mut wide = Vec::new();
        put_u32(&mut wide, 1);
        put_u32(&mut wide, 4);
        wide.extend_from_slice(&0u64.to_le_bytes());
        wide.extend_from_slice(&0u64.to_le_bytes());
        wide.extend_from_slice(&[0x80, 0x02]);
        wide.extend_from_slice(&[b'H', 0, b'i', 0]);
        let (batch, _) = parse_fname_batch(&wide).unwrap();
        assert_eq!(batch.names(), &["Hi".to_string()]);
    }
}
