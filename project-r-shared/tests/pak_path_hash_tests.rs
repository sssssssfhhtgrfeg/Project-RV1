//! Deterministic integration tests for legacy flat `.pak` indexes, v10+/v11+
//! stripped path-hash indexes, sibling IoStore cross-reference and bounds safety.

use project_r_shared::archive::{
    matches_iostore_chunk_id, pak_path_hash, scan_archive_path, ue_hash_string, ArchiveError,
    ArchiveScanOptions, CompressionMethod, PakArchive, PAK_MAGIC,
};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_i32(out: &mut Vec<u8>, value: i32) {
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

fn put_footer_slots(out: &mut Vec<u8>) {
    put_slot(out, "Zlib");
    put_slot(out, "Gzip");
    put_slot(out, "LZ4");
    put_slot(out, "Oodle");
    put_slot(out, "");
}

fn compress_payload(payload: &[u8], method: CompressionMethod) -> (Vec<u8>, u32) {
    match method {
        CompressionMethod::None => (payload.to_vec(), 0),
        CompressionMethod::Zlib => {
            let mut encoder =
                flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(payload).unwrap();
            (encoder.finish().unwrap(), 1)
        }
        CompressionMethod::Gzip => {
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(payload).unwrap();
            (encoder.finish().unwrap(), 2)
        }
        CompressionMethod::Lz4 => (lz4_flex::block::compress(payload), 3),
        // The builder has no Oodle encoder; slot 4 is kept for method-name
        // recovery assertions and decoder fixture tests.
        CompressionMethod::Oodle => (payload.to_vec(), 4),
    }
}

fn inline_entry_bytes(
    offset_field: u64,
    compressed_size: u64,
    uncompressed_size: u64,
    compression_index: u32,
    blocks: &[(u64, u64)],
    block_size: u32,
) -> Vec<u8> {
    let mut out = Vec::new();
    put_u64(&mut out, offset_field);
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
    out.push(0); // flags: not encrypted
    put_u32(&mut out, block_size);
    out
}

fn build_flat_pak(version: u32, entries: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut records = Vec::new();
    for (name, payload, method) in entries {
        let record_offset = data.len() as u64;
        let (stored, compression_index) = compress_payload(payload, *method);
        let blocks = if compression_index != 0 {
            vec![(73u64, 73u64 + stored.len() as u64)]
        } else {
            Vec::new()
        };
        let header = inline_entry_bytes(
            0,
            stored.len() as u64,
            payload.len() as u64,
            compression_index,
            &blocks,
            65_536,
        );
        data.extend_from_slice(&header);
        data.extend_from_slice(&stored);
        records.push((name.to_string(), record_offset, header, compression_index));
    }
    let index_offset = data.len() as u64;
    let mut index = Vec::new();
    put_fstring(&mut index, "../../../");
    put_u32(&mut index, records.len() as u32);
    for (name, record_offset, header, _) in &records {
        put_fstring(&mut index, name);
        let mut record = header.clone();
        record[..8].copy_from_slice(&record_offset.to_le_bytes());
        index.extend_from_slice(&record);
    }
    let index_size = index.len() as u64;
    let mut pak = data;
    pak.extend_from_slice(&index);
    pak.extend_from_slice(&[0u8; 16]);
    pak.push(0);
    put_u32(&mut pak, PAK_MAGIC);
    put_u32(&mut pak, version);
    put_u64(&mut pak, index_offset);
    put_u64(&mut pak, index_size);
    pak.extend_from_slice(&[0u8; 20]);
    if version == 9 {
        pak.push(0); // frozen index flag
    }
    put_footer_slots(&mut pak);
    pak
}

#[derive(Clone)]
struct HashPakEntry {
    path: String,
    payload: Vec<u8>,
    method: CompressionMethod,
    non_encoded: bool,
}

impl HashPakEntry {
    fn new(path: &str, payload: &[u8], method: CompressionMethod, non_encoded: bool) -> Self {
        Self {
            path: path.to_string(),
            payload: payload.to_vec(),
            method,
            non_encoded,
        }
    }
}

#[derive(Clone)]
struct V11BuildOptions {
    version: u32,
    mount: String,
    seed: u64,
    phi_flag: bool,
    full_directory: bool,
    encrypted_flag: bool,
    file_count_override: Option<u32>,
    phi_offset_override: Option<u64>,
    phi_size_override: Option<u64>,
    phi_bytes_override: Option<Vec<u8>>,
}

impl Default for V11BuildOptions {
    fn default() -> Self {
        Self {
            version: 11,
            mount: "../../../".to_string(),
            seed: 0x9c4d_d25a,
            phi_flag: true,
            full_directory: false,
            encrypted_flag: false,
            file_count_override: None,
            phi_offset_override: None,
            phi_size_override: None,
            phi_bytes_override: None,
        }
    }
}

struct PreparedEntry {
    offset: u64,
    compressed_size: u64,
    uncompressed_size: u64,
    compression_index: u32,
    block_size: u32,
    blocks: Vec<(u64, u64)>,
    non_encoded: bool,
}

fn encode_encoded_entry(entry: &PreparedEntry) -> Vec<u8> {
    let offset_u32 = u32::try_from(entry.offset).ok();
    let uncompressed_u32 = u32::try_from(entry.uncompressed_size).ok();
    let compressed_u32 = if entry.compression_index != 0 {
        u32::try_from(entry.compressed_size).ok()
    } else {
        None
    };
    let block_size_code = entry.block_size >> 11;
    let block_size_code = if block_size_code <= 0x3e {
        block_size_code
    } else {
        0x3f
    };
    let mut flags = 0u32;
    if offset_u32.is_some() {
        flags |= 1 << 31;
    }
    if uncompressed_u32.is_some() {
        flags |= 1 << 30;
    }
    if entry.compression_index != 0 && compressed_u32.is_some() {
        flags |= 1 << 29;
    }
    flags |= (entry.compression_index & 0x3f) << 23;
    let block_count = if entry.compression_index != 0 {
        1u32
    } else {
        0u32
    };
    flags |= (block_count & 0xffff) << 6;
    flags |= block_size_code;
    let mut out = Vec::new();
    put_u32(&mut out, flags);
    if block_size_code == 0x3f {
        put_u32(&mut out, entry.block_size);
    }
    if let Some(value) = offset_u32 {
        put_u32(&mut out, value);
    } else {
        put_u64(&mut out, entry.offset);
    }
    if let Some(value) = uncompressed_u32 {
        put_u32(&mut out, value);
    } else {
        put_u64(&mut out, entry.uncompressed_size);
    }
    if entry.compression_index != 0 {
        if let Some(value) = compressed_u32 {
            put_u32(&mut out, value);
        } else {
            put_u64(&mut out, entry.compressed_size);
        }
    }
    out
}

fn build_full_directory_index(entries: &[HashPakEntry], locations: &[i32]) -> Vec<u8> {
    let mut directories: BTreeMap<String, Vec<(String, i32)>> = BTreeMap::new();
    for (entry, location) in entries.iter().zip(locations.iter()) {
        let path = entry.path.replace('\\', "/");
        let (directory, file) = match path.rfind('/') {
            Some(index) => (path[..=index].to_string(), path[index + 1..].to_string()),
            None => ("/".to_string(), path),
        };
        directories
            .entry(directory)
            .or_default()
            .push((file, *location));
    }
    let mut out = Vec::new();
    put_u32(&mut out, directories.len() as u32);
    for (directory, files) in directories {
        put_fstring(&mut out, &directory);
        put_u32(&mut out, files.len() as u32);
        for (file, location) in files {
            put_fstring(&mut out, &file);
            put_i32(&mut out, location);
        }
    }
    out
}

fn build_v11_pak(entries: &[HashPakEntry], options: &V11BuildOptions) -> Vec<u8> {
    let mut data = Vec::new();
    let mut prepared = Vec::new();
    for entry in entries {
        let record_offset = data.len() as u64;
        let (stored, compression_index) = compress_payload(&entry.payload, entry.method);
        let blocks = if compression_index != 0 {
            vec![(73u64, 73u64 + stored.len() as u64)]
        } else {
            Vec::new()
        };
        let header = inline_entry_bytes(
            0,
            stored.len() as u64,
            entry.payload.len() as u64,
            compression_index,
            &blocks,
            65_536,
        );
        data.extend_from_slice(&header);
        data.extend_from_slice(&stored);
        prepared.push(PreparedEntry {
            offset: record_offset,
            compressed_size: stored.len() as u64,
            uncompressed_size: entry.payload.len() as u64,
            compression_index,
            block_size: 65_536,
            blocks,
            non_encoded: entry.non_encoded,
        });
    }

    let mut encoded_blob = Vec::new();
    let mut non_encoded_blob = Vec::new();
    let mut non_encoded_count = 0u32;
    let mut locations = Vec::new();
    for entry in &prepared {
        if entry.non_encoded {
            let location = -(non_encoded_count as i32) - 1;
            locations.push(location);
            non_encoded_count = non_encoded_count.saturating_add(1);
            non_encoded_blob.extend_from_slice(&inline_entry_bytes(
                entry.offset,
                entry.compressed_size,
                entry.uncompressed_size,
                entry.compression_index,
                &entry.blocks,
                entry.block_size,
            ));
        } else {
            let location = i32::try_from(encoded_blob.len()).unwrap_or(i32::MAX);
            locations.push(location);
            encoded_blob.extend_from_slice(&encode_encoded_entry(entry));
        }
    }

    let generated_phi = if options.phi_flag {
        let mut phi = Vec::new();
        put_u32(&mut phi, entries.len() as u32);
        for (entry, location) in entries.iter().zip(locations.iter()) {
            let hash = pak_path_hash(&options.mount, &entry.path, options.seed, options.version);
            put_u64(&mut phi, hash);
            put_i32(&mut phi, *location);
        }
        // Optional trailing pruned directory index (empty).
        put_u32(&mut phi, 0);
        phi
    } else {
        Vec::new()
    };
    let phi_region = options.phi_bytes_override.clone().unwrap_or(generated_phi);
    let directory_region = if options.full_directory {
        build_full_directory_index(entries, &locations)
    } else {
        Vec::new()
    };
    let file_count = options.file_count_override.unwrap_or(entries.len() as u32);

    let build_primary = |phi_offset: u64, directory_offset: u64| -> Vec<u8> {
        let mut primary = Vec::new();
        put_fstring(&mut primary, &options.mount);
        put_u32(&mut primary, file_count);
        put_u64(&mut primary, options.seed);
        put_u32(&mut primary, u32::from(options.phi_flag));
        if options.phi_flag {
            put_u64(&mut primary, phi_offset);
            put_u64(
                &mut primary,
                options.phi_size_override.unwrap_or(phi_region.len() as u64),
            );
            primary.extend_from_slice(&[0u8; 20]);
        }
        put_u32(&mut primary, u32::from(options.full_directory));
        if options.full_directory {
            put_u64(&mut primary, directory_offset);
            put_u64(&mut primary, directory_region.len() as u64);
            primary.extend_from_slice(&[0u8; 20]);
        }
        put_u32(&mut primary, encoded_blob.len() as u32);
        primary.extend_from_slice(&encoded_blob);
        put_u32(&mut primary, non_encoded_count);
        primary.extend_from_slice(&non_encoded_blob);
        primary
    };

    let placeholder = build_primary(0, 0);
    let index_offset = data.len() as u64;
    let natural_phi_offset = index_offset + placeholder.len() as u64;
    let natural_directory_offset = natural_phi_offset + phi_region.len() as u64;
    let phi_offset = options.phi_offset_override.unwrap_or(natural_phi_offset);
    let directory_offset = natural_directory_offset;
    let primary = build_primary(phi_offset, directory_offset);
    let index_size = primary.len() as u64;

    let mut pak = data;
    pak.extend_from_slice(&primary);
    pak.extend_from_slice(&phi_region);
    pak.extend_from_slice(&directory_region);
    pak.extend_from_slice(&[0u8; 16]);
    pak.push(u8::from(options.encrypted_flag));
    put_u32(&mut pak, PAK_MAGIC);
    put_u32(&mut pak, options.version);
    put_u64(&mut pak, index_offset);
    put_u64(&mut pak, index_size);
    pak.extend_from_slice(&[0u8; 20]);
    put_footer_slots(&mut pak);
    pak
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

fn build_stored_utoc(chunk_id: u64, payload_len: usize) -> Vec<u8> {
    let mut toc = Vec::new();
    toc.extend_from_slice(b"-==--==--==--==-");
    toc.push(4); // TOC version
    toc.push(0);
    toc.extend_from_slice(&0u16.to_le_bytes());
    put_u32(&mut toc, 144);
    put_u32(&mut toc, 1); // entry count
    put_u32(&mut toc, 1); // compressed block count
    put_u32(&mut toc, 12); // block entry size
    put_u32(&mut toc, 0); // method name count
    put_u32(&mut toc, 32); // method name length
    put_u32(&mut toc, 65_536); // compression block size
    put_u32(&mut toc, 0); // directory index size
    put_u32(&mut toc, 1); // partition count
    put_u64(&mut toc, 1); // container id
    toc.extend_from_slice(&[0u8; 16]); // encryption key guid
    toc.push(0); // container flags: not encrypted, not signed, not indexed
    toc.push(0); // encryption method
    toc.extend_from_slice(&0u16.to_le_bytes());
    put_u32(&mut toc, 0); // perfect hash seeds count
    put_u64(&mut toc, 1024 * 1024); // partition size
    put_u32(&mut toc, 0); // chunks without perfect hash count
    put_u32(&mut toc, 0);
    toc.extend_from_slice(&[0u8; 40]);
    put_u64(&mut toc, chunk_id);
    toc.extend_from_slice(&0u16.to_be_bytes());
    toc.push(0);
    toc.push(1); // ExportBundleData chunk type
    put_u40_be(&mut toc, 0);
    put_u40_be(&mut toc, payload_len as u64);
    put_u40_le(&mut toc, 0);
    put_u24_le(&mut toc, payload_len as u32);
    put_u24_le(&mut toc, payload_len as u32);
    toc.push(0); // stored
    toc
}

#[test]
fn legacy_plain_text_pak_v8_v9_multi_codec() {
    let dir = TempDir::new().unwrap();
    let specs: Vec<(&str, Vec<u8>, CompressionMethod)> = vec![
        (
            "FortniteGame/Content/Legacy/stored.bin",
            b"stored legacy payload ".repeat(20),
            CompressionMethod::None,
        ),
        (
            "FortniteGame/Content/Legacy/zlib.uasset",
            b"CID_101_LegacyZlib legacy zlib payload ".repeat(20),
            CompressionMethod::Zlib,
        ),
        (
            "FortniteGame/Content/Legacy/gzip.uasset",
            b"CID_102_LegacyGzip legacy gzip payload ".repeat(20),
            CompressionMethod::Gzip,
        ),
        (
            "FortniteGame/Content/Legacy/lz4.uasset",
            b"CID_103_LegacyLz4 legacy lz4 payload ".repeat(20),
            CompressionMethod::Lz4,
        ),
    ];
    for version in [8u32, 9u32] {
        let borrowed: Vec<(&str, &[u8], CompressionMethod)> = specs
            .iter()
            .map(|(name, payload, method)| (*name, payload.as_slice(), *method))
            .collect();
        let pak = build_flat_pak(version, &borrowed);
        let path = dir.path().join(format!("legacy-v{version}.pak"));
        fs::write(&path, pak).unwrap();
        let archive = PakArchive::open(&path).unwrap();
        assert_eq!(archive.footer().version, version);
        assert!(!archive.footer().has_path_hash_index);
        assert!(!archive.footer().has_full_directory_index);
        assert!(archive.path_hash_index().is_none());
        assert_eq!(archive.unmapped_hashed_entries(), 0);
        assert_eq!(archive.entries().len(), specs.len());
        for (name, payload, method) in &specs {
            let entry = archive
                .find_entry(name)
                .unwrap_or_else(|| panic!("missing legacy entry {name}"));
            assert_eq!(
                archive
                    .read_entry_prefix(entry, &[], payload.len())
                    .unwrap(),
                *payload
            );
            assert_eq!(archive.entry_compression_method(entry).unwrap(), *method);
        }
        assert_eq!(
            archive.footer().method_for_index(4).unwrap(),
            CompressionMethod::Oodle
        );
        let scan = scan_archive_path(&path, &[], &ArchiveScanOptions::default()).unwrap();
        assert_eq!(scan.entries_scanned, specs.len());
        assert_eq!(scan.unmapped_hashed_entries, 0);
        assert!(scan
            .items
            .iter()
            .any(|item| item.text.contains("CID_101_LegacyZlib")));
    }
}

#[test]
fn stripped_path_hash_pak_v11_resolves_seeded_and_counts_unmapped() {
    let dir = TempDir::new().unwrap();
    let cosmetic =
        "/Game/Athena/Items/Cosmetics/Characters/CID_4242_TestHero/CID_4242_TestHero.uasset";
    let playlist = "/Game/Athena/Playlists/Playlist_DefaultSolo.uasset";
    let unseeded_one = "/Game/Private/Unknown/Alpha_Unseeded.uasset";
    let unseeded_two = "/Game/Private/Unknown/Beta_Unseeded.uasset";
    let cosmetic_payload = b"CID_4242_TestHero path hash cosmetic payload ".repeat(18);
    let playlist_payload = b"Playlist_DefaultSolo path hash playlist payload ".repeat(18);
    let entries = vec![
        HashPakEntry::new(cosmetic, &cosmetic_payload, CompressionMethod::Zlib, false),
        HashPakEntry::new(playlist, &playlist_payload, CompressionMethod::Lz4, true),
        HashPakEntry::new(
            unseeded_one,
            b"unseeded alpha payload ".repeat(12).as_slice(),
            CompressionMethod::None,
            false,
        ),
        HashPakEntry::new(
            unseeded_two,
            b"unseeded beta payload ".repeat(12).as_slice(),
            CompressionMethod::None,
            true,
        ),
    ];
    let options = V11BuildOptions::default();
    let pak = build_v11_pak(&entries, &options);
    let path = dir.path().join("pakchunk0-WindowsClient.pak");
    fs::write(&path, pak).unwrap();

    let archive =
        PakArchive::open_with_keys_and_seeds(&path, &[], &[cosmetic.to_string()]).unwrap();
    assert_eq!(archive.footer().version, 11);
    assert!(archive.footer().has_path_hash_index);
    assert!(!archive.footer().has_full_directory_index);
    assert_eq!(archive.footer().path_hash_seed, options.seed);
    assert!(archive
        .footer()
        .path_hash_index_offset
        .is_some_and(|offset| offset > 0));
    assert!(archive
        .footer()
        .path_hash_index_size
        .is_some_and(|size| size > 0));
    let hash_index = archive.path_hash_index().unwrap();
    assert_eq!(hash_index.len(), entries.len());
    assert_eq!(archive.unmapped_hashed_entries(), 2);
    assert_eq!(archive.entries().len(), 2);

    let cosmetic_entry = archive
        .find_entry(cosmetic)
        .expect("seeded cosmetic path should resolve");
    assert!(cosmetic_entry.encoded);
    assert_eq!(
        archive.entry_compression_method(cosmetic_entry).unwrap(),
        CompressionMethod::Zlib
    );
    assert_eq!(
        archive
            .read_entry_prefix(cosmetic_entry, &[], cosmetic_payload.len())
            .unwrap(),
        cosmetic_payload
    );

    let playlist_entry = archive
        .find_entry(playlist)
        .expect("era/builtin playlist seed should resolve");
    assert!(!playlist_entry.encoded);
    assert_eq!(
        archive.entry_compression_method(playlist_entry).unwrap(),
        CompressionMethod::Lz4
    );
    assert_eq!(
        archive
            .read_entry_prefix(playlist_entry, &[], playlist_payload.len())
            .unwrap(),
        playlist_payload
    );

    let scan = scan_archive_path(
        &path,
        &[],
        &ArchiveScanOptions {
            extra_candidates: vec![cosmetic.to_string()],
            ..ArchiveScanOptions::default()
        },
    )
    .unwrap();
    assert_eq!(scan.entries_scanned, 2);
    assert_eq!(scan.unmapped_hashed_entries, 2);
    assert!(scan
        .items
        .iter()
        .any(|item| item.text.contains("CID_4242_TestHero")));
    assert!(scan
        .items
        .iter()
        .any(|item| item.text.contains("Playlist_DefaultSolo")));

    // Without the explicit cosmetic seed, only the built-in playlist resolves.
    let scratch = PakArchive::open_with_keys(&path, &[]).unwrap();
    assert_eq!(scratch.entries().len(), 1);
    assert_eq!(scratch.unmapped_hashed_entries(), 3);
    assert!(scratch.find_entry(cosmetic).is_none());
}

#[test]
fn v11_with_full_directory_index_detects_both_index_flags() {
    let dir = TempDir::new().unwrap();
    let asset = "/Game/Athena/Items/Cosmetics/Characters/CID_77_FullDir/CID_77_FullDir.uasset";
    let payload = b"CID_77_FullDir directory index payload ".repeat(20);
    let entries = vec![HashPakEntry::new(
        asset,
        &payload,
        CompressionMethod::Zlib,
        false,
    )];
    let options = V11BuildOptions {
        full_directory: true,
        ..V11BuildOptions::default()
    };
    let path = dir.path().join("v11-full-directory.pak");
    fs::write(&path, build_v11_pak(&entries, &options)).unwrap();
    let archive = PakArchive::open(&path).unwrap();
    assert_eq!(archive.footer().version, 11);
    assert!(archive.footer().has_path_hash_index);
    assert!(archive.footer().has_full_directory_index);
    assert_eq!(archive.path_hash_index().unwrap().len(), 1);
    assert_eq!(archive.unmapped_hashed_entries(), 0);
    assert_eq!(archive.entries().len(), 1);
    let entry = archive.find_entry(asset).unwrap();
    assert_eq!(
        archive
            .read_entry_prefix(entry, &[], payload.len())
            .unwrap(),
        payload
    );
}

#[test]
fn paired_utoc_ucas_seeds_path_hash_pak_entries() {
    let dir = TempDir::new().unwrap();
    let asset_path =
        "/Game/Athena/Items/Cosmetics/Characters/CID_900_IoStoreHero/CID_900_IoStoreHero.uasset";
    let payload = b"CID_900_IoStoreHero paired utoc/ucas payload ".repeat(20);
    let entries = vec![HashPakEntry::new(
        asset_path,
        &payload,
        CompressionMethod::Gzip,
        false,
    )];
    let pak = build_v11_pak(&entries, &V11BuildOptions::default());
    let pak_path = dir.path().join("pakchunk0-WindowsClient.pak");
    fs::write(&pak_path, pak).unwrap();

    let mut ucas = format!("ZenPackage {asset_path}").into_bytes();
    ucas.extend_from_slice(&[0, 1, 2, 3]);
    let ucas_path = dir.path().join("pakchunk0-WindowsClient.ucas");
    fs::write(&ucas_path, &ucas).unwrap();
    let chunk_id = ue_hash_string(asset_path);
    let utoc_path = dir.path().join("pakchunk0-WindowsClient.utoc");
    fs::write(&utoc_path, build_stored_utoc(chunk_id, ucas.len())).unwrap();

    assert!(matches_iostore_chunk_id(asset_path, &[chunk_id]));

    // No explicit candidate seeds: only the sibling .utoc/.ucas can supply the path.
    let archive = PakArchive::open_with_keys(&pak_path, &[]).unwrap();
    assert_eq!(
        archive.footer().path_hash_seed,
        V11BuildOptions::default().seed
    );
    assert_eq!(archive.path_hash_index().unwrap().len(), 1);
    assert_eq!(archive.unmapped_hashed_entries(), 0);
    assert_eq!(archive.entries().len(), 1);
    let entry = archive
        .find_entry(asset_path)
        .expect("sibling utoc/ucas package path should resolve the pak entry");
    assert_eq!(
        archive.entry_compression_method(entry).unwrap(),
        CompressionMethod::Gzip
    );
    assert_eq!(
        archive
            .read_entry_prefix(entry, &[], payload.len())
            .unwrap(),
        payload
    );

    let scan = scan_archive_path(&pak_path, &[], &ArchiveScanOptions::default()).unwrap();
    assert_eq!(scan.entries_scanned, 1);
    assert_eq!(scan.unmapped_hashed_entries, 0);
    assert!(scan
        .items
        .iter()
        .any(|item| item.text.contains("CID_900_IoStoreHero")));
}

#[test]
fn malformed_and_out_of_bounds_path_hash_indexes_return_errors() {
    let dir = TempDir::new().unwrap();
    let entry = HashPakEntry::new(
        "/Game/Athena/Items/Cosmetics/Characters/CID_1_Bounds/CID_1_Bounds.uasset",
        b"bounds payload".as_slice(),
        CompressionMethod::None,
        false,
    );
    let entries = [entry];

    // Truncated footer.
    let truncated_path = dir.path().join("truncated.pak");
    fs::write(&truncated_path, b"short").unwrap();
    assert!(matches!(
        PakArchive::open(&truncated_path),
        Err(ArchiveError::Truncated { .. })
    ));

    // Out-of-bounds path-hash index offset.
    let options = V11BuildOptions {
        phi_offset_override: Some(1_000_000),
        ..V11BuildOptions::default()
    };
    let path = dir.path().join("oob-offset.pak");
    fs::write(&path, build_v11_pak(&entries, &options)).unwrap();
    assert!(PakArchive::open(&path).is_err());

    // Path-hash index offset + size overflow.
    let options = V11BuildOptions {
        phi_offset_override: Some(u64::MAX - 8),
        phi_size_override: Some(64),
        ..V11BuildOptions::default()
    };
    let path = dir.path().join("overflow-offset.pak");
    fs::write(&path, build_v11_pak(&entries, &options)).unwrap();
    assert!(PakArchive::open(&path).is_err());

    // u32::MAX path-hash entry count must fail bounds validation before allocation.
    let options = V11BuildOptions {
        phi_bytes_override: Some(vec![0xff, 0xff, 0xff, 0xff]),
        ..V11BuildOptions::default()
    };
    let path = dir.path().join("huge-count.pak");
    fs::write(&path, build_v11_pak(&entries, &options)).unwrap();
    assert!(matches!(
        PakArchive::open(&path),
        Err(ArchiveError::Bounds { .. })
    ));

    // Truncated entry table inside the path-hash region.
    let options = V11BuildOptions {
        phi_bytes_override: Some(vec![1, 0, 0, 0, 1, 2, 3]),
        ..V11BuildOptions::default()
    };
    let path = dir.path().join("short-phi.pak");
    fs::write(&path, build_v11_pak(&entries, &options)).unwrap();
    assert!(matches!(
        PakArchive::open(&path),
        Err(ArchiveError::Truncated { .. })
    ));

    // u32::MAX file count in the primary index.
    let options = V11BuildOptions {
        file_count_override: Some(u32::MAX),
        ..V11BuildOptions::default()
    };
    let path = dir.path().join("huge-file-count.pak");
    fs::write(&path, build_v11_pak(&entries, &options)).unwrap();
    assert!(matches!(
        PakArchive::open(&path),
        Err(ArchiveError::Bounds { .. })
    ));

    // Encrypted index without a key returns Encrypted.
    let options = V11BuildOptions {
        encrypted_flag: true,
        ..V11BuildOptions::default()
    };
    let path = dir.path().join("encrypted-index.pak");
    fs::write(&path, build_v11_pak(&entries, &options)).unwrap();
    assert!(matches!(
        PakArchive::open(&path),
        Err(ArchiveError::Encrypted { .. })
    ));
}

fn collect_archive_files(directory: &Path, output: &mut Vec<PathBuf>, depth: usize) {
    if depth > 8 || output.len() >= 10_000 {
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_archive_files(&path, output, depth + 1);
        } else if path.is_file() {
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .map(|value| value.to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(extension.as_str(), "pak" | "utoc" | "ucas") {
                output.push(path);
            }
        }
    }
}

#[test]
fn test_scan_real_archives() {
    let Some(raw_dir) = std::env::var_os("PROJECT_R_REAL_PAKS_DIR") else {
        eprintln!("PROJECT_R_REAL_PAKS_DIR is not set; skipping real archive scan");
        return;
    };
    let root = PathBuf::from(raw_dir);
    if root.as_os_str().is_empty() {
        eprintln!("PROJECT_R_REAL_PAKS_DIR is empty; skipping real archive scan");
        return;
    }
    if !root.is_dir() {
        eprintln!(
            "PROJECT_R_REAL_PAKS_DIR={} is not a directory; skipping real archive scan",
            root.display()
        );
        return;
    }
    let mut files = Vec::new();
    collect_archive_files(&root, &mut files, 0);
    if files.is_empty() {
        eprintln!(
            "No .pak/.utoc/.ucas files found under {}; skipping real archive scan",
            root.display()
        );
        return;
    }

    let mut pak_count = 0usize;
    let mut utoc_count = 0usize;
    let mut ucas_count = 0usize;
    let mut resolved_hashes = 0usize;
    let mut unmapped_hashes = 0usize;
    let mut encrypted_skipped = 0usize;
    let mut failures: Vec<String> = Vec::new();

    for file in files {
        let extension = file
            .extension()
            .and_then(|value| value.to_str())
            .map(|value| value.to_ascii_lowercase())
            .unwrap_or_default();
        match extension.as_str() {
            "pak" => {
                pak_count += 1;
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    PakArchive::open(&file)
                }));
                match outcome {
                    Err(_) => failures.push(format!("panic opening {}", file.display())),
                    Ok(Err(ArchiveError::Encrypted { .. })) => {
                        encrypted_skipped += 1;
                        eprintln!("encrypted pak skipped (no key): {}", file.display());
                    }
                    Ok(Err(error)) => {
                        failures.push(format!("open {}: {error}", file.display()));
                    }
                    Ok(Ok(archive)) => {
                        let footer = archive.footer();
                        if footer.version >= 10 {
                            assert!(
                                footer.has_path_hash_index || footer.has_full_directory_index,
                                "v{} pak has neither index: {}",
                                footer.version,
                                file.display()
                            );
                        }
                        if footer.has_path_hash_index {
                            assert!(
                                footer.path_hash_index_offset.is_some(),
                                "path hash flag without offset: {}",
                                file.display()
                            );
                        } else {
                            assert!(
                                footer.path_hash_index_offset.is_none(),
                                "path hash offset without flag: {}",
                                file.display()
                            );
                        }
                        if let Some(index) = archive.path_hash_index() {
                            let index_len = index.len();
                            let unmapped = archive.unmapped_hashed_entries();
                            assert!(
                                unmapped <= index_len,
                                "unmapped {unmapped} exceeds index {index_len}: {}",
                                file.display()
                            );
                            if footer.version >= 10
                                && footer.has_path_hash_index
                                && !footer.has_full_directory_index
                            {
                                assert_eq!(
                                    archive.entries().len().saturating_add(unmapped),
                                    index_len,
                                    "stripped path-hash accounting mismatch: {}",
                                    file.display()
                                );
                            }
                            resolved_hashes =
                                resolved_hashes.saturating_add(index_len.saturating_sub(unmapped));
                            unmapped_hashes = unmapped_hashes.saturating_add(unmapped);
                        }
                        let read_outcome =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                for entry in archive.entries().iter().take(4) {
                                    let _ = archive.read_entry_prefix(entry, &[], 4096);
                                }
                            }));
                        if read_outcome.is_err() {
                            failures.push(format!("panic reading {}", file.display()));
                        }
                    }
                }
            }
            "utoc" => {
                utoc_count += 1;
                let options = ArchiveScanOptions {
                    chunk_prefix_bytes: 256 * 1024,
                    max_chunks: 64,
                    max_entries: 64,
                    max_total_bytes: 8 * 1024 * 1024,
                    ..ArchiveScanOptions::default()
                };
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    scan_archive_path(&file, &[], &options)
                }));
                match outcome {
                    Err(_) => failures.push(format!("panic scanning {}", file.display())),
                    Ok(Err(ArchiveError::Encrypted { .. })) => {
                        encrypted_skipped += 1;
                        eprintln!("encrypted utoc skipped (no key): {}", file.display());
                    }
                    Ok(Err(ArchiveError::UnsupportedCodec { name })) => {
                        eprintln!("utoc {} uses unsupported codec {name}", file.display());
                    }
                    Ok(Err(error)) => {
                        eprintln!("utoc {} returned {error}", file.display());
                    }
                    Ok(Ok(scan)) => {
                        assert_eq!(scan.unmapped_hashed_entries, 0);
                    }
                }
            }
            "ucas" => ucas_count += 1,
            _ => {}
        }
    }

    assert!(
        failures.is_empty(),
        "real archive scan failures: {}",
        failures.join("; ")
    );
    eprintln!(
        "real archive scan OK: {} pak(s), {} utoc(s), {} ucas file(s), {} resolved path-hash entries, {} unmapped, {} encrypted skipped",
        pak_count, utoc_count, ucas_count, resolved_hashes, unmapped_hashes, encrypted_skipped
    );
}
