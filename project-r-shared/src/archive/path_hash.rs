//! Unreal path hashing, candidate dictionaries and sibling IoStore cross-reference.
//!
//! The helpers here implement the exact byte recipes used by Unreal Engine:
//! lowercased ASCII path text encoded as UTF-16LE without a NUL terminator,
//! hashed with FNV-1a-64 (with the v10 legacy constant swap for
//! `PakFile_Version_Fnv64BugFix` and the corrected recipe for v11+) and with
//! Unreal's CityHash64 `HashString` flavour. Candidate paths are built
//! deterministically from known Fortnite virtual prefixes, catalog and era
//! metadata, JSON asset manifests and sibling `.utoc`/`.ucas` containers.

use super::iostore::IostoreArchive;
use super::read_at;
use super::zen::parse_zen_package_header;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};

/// Known Fortnite/UE virtual content prefixes used to seed package candidates.
pub const FORTNITE_VIRTUAL_PREFIXES: [&str; 12] = [
    "/Game/Athena/Items/Cosmetics/Characters/",
    "/Game/Athena/Items/Cosmetics/Backpacks/",
    "/Game/Athena/Items/Cosmetics/Pickaxes/",
    "/Game/Athena/Items/Cosmetics/Gliders/",
    "/Game/Athena/Items/Cosmetics/Dances/",
    "/Game/Athena/Items/Cosmetics/Wraps/",
    "/Game/Athena/Items/Cosmetics/MusicPacks/",
    "/Game/Athena/Items/Cosmetics/LoadingScreens/",
    "/Game/Athena/Items/Cosmetics/Shoes/",
    "/Game/Athena/Items/Cosmetics/Sparks/",
    "/Game/Items/Weapons/",
    "/Game/Athena/Playlists/",
];

/// Upper bound on generated candidate paths per archive scan.
pub const MAX_CANDIDATE_PATHS: usize = 200_000;

const MAX_CANDIDATE_PATH_BYTES: usize = 1024;
const MAX_SEED_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SEED_JSON_NODES: usize = 200_000;
const MAX_SEED_TOKENS: usize = 100_000;
const MAX_SIBLING_UTOCS: usize = 8;
const MAX_SIBLING_UCAS: usize = 8;
const MAX_SIBLING_CHUNKS: usize = 1024;
const MAX_SIBLING_CHUNK_BYTES: usize = 256 * 1024;
const MAX_SIBLING_TOTAL_BYTES: usize = 4 * 1024 * 1024;
const MAX_RAW_STRING_BYTES: usize = 512;

const FNV1A64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A64_PRIME: u64 = 0x0000_0100_0000_01b3;

const CITY_K0: u64 = 0xc3a5_c85c_97cb_3127;
const CITY_K1: u64 = 0xb492_b66f_be98_f273;
const CITY_K2: u64 = 0x9ae1_6a3b_2f90_404f;
const CITY_KMUL: u64 = 0x9ddf_ea08_eb38_2d69;

const BUILTIN_SEED_IDS: &[&str] = &[
    "Playlist_DefaultSolo",
    "Playlist_PlaygroundV2",
    "Playlist_NoBuildBR_Solo",
    "AthenaCharacter:CID_001_Athena_Commando_F_Default",
    "CID_001_Athena_Commando_F_Default",
    "CID_028_Athena_Commando_F_RenegadeRaider",
    "CID_694_Athena_Commando_M_BananaAgent_Gold",
];

/// Normalize a path relative to a mount point using Unreal's pak hashing rules.
///
/// Backslashes become forward slashes, a matching mount prefix and leading
/// slashes are removed, and ASCII letters are lowercased. The returned path has
/// no leading slash and is ready for UTF-16LE encoding.
pub fn normalized_pak_relative_path(mount: &str, path: &str) -> String {
    let forward_path = path.replace('\\', "/");
    let mount_trimmed = mount.replace('\\', "/");
    let mount_trimmed = mount_trimmed.trim_matches('/');
    let relative = if mount_trimmed.is_empty() {
        forward_path.trim_start_matches('/')
    } else {
        let mount_prefix = format!("{mount_trimmed}/");
        if let Some(rest) = forward_path.strip_prefix(&mount_prefix) {
            rest
        } else if forward_path == mount_trimmed {
            ""
        } else if let Some(rest) = forward_path.strip_prefix(mount_trimmed) {
            if rest.starts_with('/') {
                rest.trim_start_matches('/')
            } else {
                forward_path.trim_start_matches('/')
            }
        } else {
            forward_path.trim_start_matches('/')
        }
    };
    relative
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_ascii_lowercase()
}

fn utf16le_ascii_lowercase(text: &str) -> Option<Vec<u8>> {
    let capacity = text.len().checked_mul(2)?;
    let mut out = Vec::new();
    out.try_reserve_exact(capacity).ok()?;
    for ch in text.chars() {
        if ch.is_ascii() {
            let unit = ch.to_ascii_lowercase() as u16;
            out.extend_from_slice(&unit.to_le_bytes());
        } else {
            let mut buffer = [0u16; 2];
            for unit in ch.encode_utf16(&mut buffer) {
                out.extend_from_slice(&unit.to_le_bytes());
            }
        }
    }
    Some(out)
}

fn utf16le_ascii_lowercase_lossy(text: &str) -> Vec<u8> {
    utf16le_ascii_lowercase(text).unwrap_or_default()
}

/// Standard FNV-1a-64 over `data` with `seed` added to the offset basis.
pub fn fnv1a_64(data: &[u8], seed: u64) -> u64 {
    let mut hash = FNV1A64_OFFSET_BASIS.wrapping_add(seed);
    for &byte in data {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV1A64_PRIME);
    }
    hash
}

/// Unreal v10 `FFnv::LegacyMemFnv64`: offset basis and prime are swapped.
pub fn legacy_fnv64(data: &[u8], seed: u64) -> u64 {
    let mut hash = FNV1A64_PRIME.wrapping_add(seed);
    for &byte in data {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV1A64_OFFSET_BASIS);
    }
    hash
}

fn read_u32_le(data: &[u8], offset: usize) -> u32 {
    let Some(end) = offset.checked_add(4) else {
        return 0;
    };
    let Some(slice) = data.get(offset..end) else {
        return 0;
    };
    let Ok(bytes) = <[u8; 4]>::try_from(slice) else {
        return 0;
    };
    u32::from_le_bytes(bytes)
}

fn read_u64_le(data: &[u8], offset: usize) -> u64 {
    let Some(end) = offset.checked_add(8) else {
        return 0;
    };
    let Some(slice) = data.get(offset..end) else {
        return 0;
    };
    let Ok(bytes) = <[u8; 8]>::try_from(slice) else {
        return 0;
    };
    u64::from_le_bytes(bytes)
}

fn read_u8(data: &[u8], offset: usize) -> u8 {
    data.get(offset).copied().unwrap_or(0)
}

fn rotate64(value: u64, shift: u32) -> u64 {
    value.rotate_right(shift)
}

fn shift_mix(value: u64) -> u64 {
    value ^ (value >> 47)
}

fn hash_128_to_64(low: u64, high: u64) -> u64 {
    let mut a = (low ^ high).wrapping_mul(CITY_KMUL);
    a ^= a >> 47;
    let mut b = (high ^ a).wrapping_mul(CITY_KMUL);
    b ^= b >> 47;
    b.wrapping_mul(CITY_KMUL)
}

fn hash_len_16(low: u64, high: u64) -> u64 {
    hash_128_to_64(low, high)
}

fn hash_len_16_mul(low: u64, high: u64, mul: u64) -> u64 {
    let mut a = (low ^ high).wrapping_mul(mul);
    a ^= a >> 47;
    let mut b = (high ^ a).wrapping_mul(mul);
    b ^= b >> 47;
    b.wrapping_mul(mul)
}

fn hash_len_0_to_16(data: &[u8]) -> u64 {
    let len = data.len();
    if len >= 8 {
        let len_u64 = len as u64;
        let mul = CITY_K2.wrapping_add(len_u64.wrapping_mul(2));
        let a = read_u64_le(data, 0).wrapping_add(CITY_K2);
        let b = read_u64_le(data, len.wrapping_sub(8));
        let c = rotate64(b, 37).wrapping_mul(mul).wrapping_add(a);
        let d = rotate64(a, 25).wrapping_add(b).wrapping_mul(mul);
        return hash_len_16_mul(c, d, mul);
    }
    if len >= 4 {
        let len_u64 = len as u64;
        let mul = CITY_K2.wrapping_add(len_u64.wrapping_mul(2));
        let a = read_u32_le(data, 0);
        let b = read_u32_le(data, len.wrapping_sub(4));
        let low = len_u64.wrapping_add(u64::from(a) << 3);
        return hash_len_16_mul(low, u64::from(b), mul);
    }
    if len > 0 {
        let a = u32::from(read_u8(data, 0));
        let b = u32::from(read_u8(data, len >> 1));
        let c = u32::from(read_u8(data, len.wrapping_sub(1)));
        let y = a.wrapping_add(b << 8);
        let z = (len as u32).wrapping_add(c << 2);
        let mixed = u64::from(y).wrapping_mul(CITY_K2) ^ u64::from(z).wrapping_mul(CITY_K0);
        return shift_mix(mixed).wrapping_mul(CITY_K2);
    }
    CITY_K2
}

fn hash_len_17_to_32(data: &[u8]) -> u64 {
    let len = data.len();
    let len_u64 = len as u64;
    let mul = CITY_K2.wrapping_add(len_u64.wrapping_mul(2));
    let a = read_u64_le(data, 0).wrapping_mul(CITY_K1);
    let b = read_u64_le(data, 8);
    let c = read_u64_le(data, len.wrapping_sub(8)).wrapping_mul(mul);
    let d = read_u64_le(data, len.wrapping_sub(16)).wrapping_mul(CITY_K2);
    let low = rotate64(a.wrapping_add(b), 43)
        .wrapping_add(rotate64(c, 30))
        .wrapping_add(d);
    let high = a
        .wrapping_add(rotate64(b.wrapping_add(CITY_K2), 18))
        .wrapping_add(c);
    hash_len_16_mul(low, high, mul)
}

#[derive(Debug, Clone, Copy)]
struct Uint12864 {
    lo: u64,
    hi: u64,
}

fn weak_hash_len_32_with_seeds_values(w: u64, x: u64, y: u64, z: u64, a: u64, b: u64) -> Uint12864 {
    let mut a = a.wrapping_add(w);
    let mut b = rotate64(b.wrapping_add(a).wrapping_add(z), 21);
    let c = a;
    a = a.wrapping_add(x).wrapping_add(y);
    b = b.wrapping_add(rotate64(a, 44));
    Uint12864 {
        lo: a.wrapping_add(z),
        hi: b.wrapping_add(c),
    }
}

fn weak_hash_len_32_with_seeds(data: &[u8], offset: usize, a: u64, b: u64) -> Uint12864 {
    weak_hash_len_32_with_seeds_values(
        read_u64_le(data, offset),
        read_u64_le(data, offset.wrapping_add(8)),
        read_u64_le(data, offset.wrapping_add(16)),
        read_u64_le(data, offset.wrapping_add(24)),
        a,
        b,
    )
}

fn hash_len_33_to_64(data: &[u8]) -> u64 {
    let len = data.len();
    let len_u64 = len as u64;
    let mul = CITY_K2.wrapping_add(len_u64.wrapping_mul(2));
    let a = read_u64_le(data, 0).wrapping_mul(CITY_K2);
    let b = read_u64_le(data, 8);
    let c = read_u64_le(data, len.wrapping_sub(24));
    let d = read_u64_le(data, len.wrapping_sub(32));
    let e = read_u64_le(data, 16).wrapping_mul(CITY_K2);
    let f = read_u64_le(data, 24).wrapping_mul(9);
    let g = read_u64_le(data, len.wrapping_sub(8));
    let h = read_u64_le(data, len.wrapping_sub(16)).wrapping_mul(mul);
    let u = rotate64(a.wrapping_add(g), 43)
        .wrapping_add(rotate64(b, 30).wrapping_add(c).wrapping_mul(9));
    let v = (a.wrapping_add(g) ^ d).wrapping_add(f).wrapping_add(1);
    let w = (u.wrapping_add(v).wrapping_mul(mul))
        .swap_bytes()
        .wrapping_add(h);
    let x = rotate64(e.wrapping_add(f), 42).wrapping_add(c);
    let y = (v.wrapping_add(w).wrapping_mul(mul))
        .swap_bytes()
        .wrapping_add(g)
        .wrapping_mul(mul);
    let z = e.wrapping_add(f).wrapping_add(c);
    let a2 = (x.wrapping_add(z).wrapping_mul(mul).wrapping_add(y))
        .swap_bytes()
        .wrapping_add(b);
    let b2 = shift_mix(
        z.wrapping_add(a2)
            .wrapping_mul(mul)
            .wrapping_add(d)
            .wrapping_add(h),
    )
    .wrapping_mul(mul);
    b2.wrapping_add(x)
}

/// Unreal's CityHash64 (the compatibility implementation in `Core/Hash/CityHash.cpp`).
pub fn city_hash64(data: &[u8]) -> u64 {
    let len = data.len();
    if len <= 32 {
        if len <= 16 {
            return hash_len_0_to_16(data);
        }
        return hash_len_17_to_32(data);
    }
    if len <= 64 {
        return hash_len_33_to_64(data);
    }
    let len_u64 = len as u64;
    let mut x = read_u64_le(data, len.wrapping_sub(40));
    let mut y = read_u64_le(data, len.wrapping_sub(16))
        .wrapping_add(read_u64_le(data, len.wrapping_sub(56)));
    let mut z = hash_len_16(
        read_u64_le(data, len.wrapping_sub(48)).wrapping_add(len_u64),
        read_u64_le(data, len.wrapping_sub(24)),
    );
    let mut v = weak_hash_len_32_with_seeds(data, len.wrapping_sub(64), len_u64, z);
    let mut w = weak_hash_len_32_with_seeds(data, len.wrapping_sub(32), y.wrapping_add(CITY_K1), x);
    x = x.wrapping_mul(CITY_K1).wrapping_add(read_u64_le(data, 0));
    let mut offset = 0usize;
    let mut remaining = len.wrapping_sub(1) & !63usize;
    while remaining != 0 {
        x = rotate64(
            x.wrapping_add(y)
                .wrapping_add(v.lo)
                .wrapping_add(read_u64_le(data, offset.wrapping_add(8))),
            37,
        )
        .wrapping_mul(CITY_K1);
        y = rotate64(
            y.wrapping_add(v.hi)
                .wrapping_add(read_u64_le(data, offset.wrapping_add(48))),
            42,
        )
        .wrapping_mul(CITY_K1);
        x ^= w.hi;
        y = y
            .wrapping_add(v.lo)
            .wrapping_add(read_u64_le(data, offset.wrapping_add(40)));
        z = rotate64(z.wrapping_add(w.lo), 33).wrapping_mul(CITY_K1);
        v = weak_hash_len_32_with_seeds(
            data,
            offset,
            v.hi.wrapping_mul(CITY_K1),
            x.wrapping_add(w.lo),
        );
        w = weak_hash_len_32_with_seeds(
            data,
            offset.wrapping_add(32),
            z.wrapping_add(w.hi),
            y.wrapping_add(read_u64_le(data, offset.wrapping_add(16))),
        );
        std::mem::swap(&mut z, &mut x);
        offset = offset.wrapping_add(64);
        remaining = remaining.wrapping_sub(64);
    }
    hash_len_16(
        hash_len_16(v.lo, w.lo)
            .wrapping_add(shift_mix(y).wrapping_mul(CITY_K1))
            .wrapping_add(z),
        hash_len_16(v.hi, w.hi).wrapping_add(x),
    )
}

/// `CityHash64WithSeed`: hashes with seed0 = k2 and the supplied seed1.
pub fn city_hash64_with_seed(data: &[u8], seed: u64) -> u64 {
    city_hash64_with_seeds(data, CITY_K2, seed)
}

/// `CityHash64WithSeeds`: standard CityHash two-seed helper.
pub fn city_hash64_with_seeds(data: &[u8], seed0: u64, seed1: u64) -> u64 {
    hash_len_16(city_hash64(data).wrapping_sub(seed0), seed1)
}

/// Unreal `HashString` over UTF-16LE lowercased text (no NUL terminator).
pub fn ue_hash_string(text: &str) -> u64 {
    let bytes = utf16le_ascii_lowercase_lossy(text);
    city_hash64(&bytes)
}

/// Unreal `HashString` with a seed over UTF-16LE lowercased text.
pub fn ue_hash_string_with_seed(text: &str, seed: u64) -> u64 {
    let bytes = utf16le_ascii_lowercase_lossy(text);
    city_hash64_with_seed(&bytes, seed)
}

fn utf16le_path_bytes(relative_path: &str) -> Vec<u8> {
    utf16le_ascii_lowercase_lossy(relative_path)
}

/// Version-dependent FNV-1a path hash over the UTF-16LE mount-relative path.
pub fn pak_path_hash(mount: &str, path: &str, seed: u64, version: u32) -> u64 {
    let relative = normalized_pak_relative_path(mount, path);
    let bytes = utf16le_path_bytes(&relative);
    if version >= 11 {
        fnv1a_64(&bytes, seed)
    } else {
        legacy_fnv64(&bytes, seed)
    }
}

/// CityHash64 path hash over the UTF-16LE mount-relative path.
pub fn city_hash_path(mount: &str, path: &str) -> u64 {
    let relative = normalized_pak_relative_path(mount, path);
    let bytes = utf16le_path_bytes(&relative);
    city_hash64(&bytes)
}

/// CityHash64 path hash with a seed over the UTF-16LE mount-relative path.
pub fn city_hash_path_with_seed(mount: &str, path: &str, seed: u64) -> u64 {
    let relative = normalized_pak_relative_path(mount, path);
    let bytes = utf16le_path_bytes(&relative);
    city_hash64_with_seed(&bytes, seed)
}

fn push_unique_hash(hashes: &mut Vec<u64>, hash: u64) {
    if !hashes.contains(&hash) {
        hashes.push(hash);
    }
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        text.get(prefix.len()..)
    } else {
        None
    }
}

fn add_relative_hash_variants(
    hashes: &mut Vec<u64>,
    rel: &str,
    seed: u64,
    version: u32,
    include_content_mapping: bool,
) {
    let bytes = utf16le_path_bytes(rel);
    push_unique_hash(hashes, pak_path_hash_relative_bytes(&bytes, seed, version));
    // Cross-version fallbacks: a v10 pak can be mislabelled and vice versa.
    push_unique_hash(hashes, fnv1a_64(&bytes, seed));
    push_unique_hash(hashes, legacy_fnv64(&bytes, seed));
    // CityHash64 HashString support for tools that seed path tables with CityHash.
    push_unique_hash(hashes, city_hash64_with_seed(&bytes, seed));
    push_unique_hash(hashes, city_hash64(&bytes));
    if include_content_mapping {
        let mapped_tail = strip_prefix_ci(rel, "fortnitegame/content/")
            .map(str::to_string)
            .or_else(|| {
                strip_prefix_ci(rel, "game/").map(|tail| format!("fortnitegame/content/{tail}"))
            });
        if let Some(tail) = mapped_tail {
            let mapped = utf16le_path_bytes(&tail);
            push_unique_hash(hashes, pak_path_hash_relative_bytes(&mapped, seed, version));
            push_unique_hash(hashes, fnv1a_64(&mapped, seed));
            push_unique_hash(hashes, legacy_fnv64(&mapped, seed));
            push_unique_hash(hashes, city_hash64_with_seed(&mapped, seed));
            push_unique_hash(hashes, city_hash64(&mapped));
        }
    }
}

fn pak_path_hash_relative_bytes(bytes: &[u8], seed: u64, version: u32) -> u64 {
    if version >= 11 {
        fnv1a_64(bytes, seed)
    } else {
        legacy_fnv64(bytes, seed)
    }
}

/// All hash candidates tried when recovering a path-hash index entry.
pub fn pak_path_hash_candidates(mount: &str, path: &str, seed: u64, version: u32) -> Vec<u64> {
    let mut hashes = Vec::new();
    let relative = normalized_pak_relative_path(mount, path);
    add_relative_hash_variants(&mut hashes, &relative, seed, version, true);
    let forward = path.replace('\\', "/");
    let stripped = forward.trim_start_matches('/');
    if let Some(tail) = strip_prefix_ci(stripped, "game/") {
        add_relative_hash_variants(&mut hashes, tail, seed, version, false);
        let content = format!("fortnitegame/content/{tail}");
        add_relative_hash_variants(&mut hashes, &content, seed, version, false);
    } else if let Some(tail) = strip_prefix_ci(stripped, "fortnitegame/content/") {
        add_relative_hash_variants(&mut hashes, tail, seed, version, false);
    } else if let Some(tail) = strip_prefix_ci(stripped, "athena/") {
        add_relative_hash_variants(
            &mut hashes,
            &format!("fortnitegame/content/athena/{tail}"),
            seed,
            version,
            false,
        );
    }
    hashes
}

struct CandidateSet {
    paths: BTreeSet<String>,
    truncated: bool,
}

impl CandidateSet {
    fn new() -> Self {
        Self {
            paths: BTreeSet::new(),
            truncated: false,
        }
    }

    fn insert_path(&mut self, path: &str) {
        let clean = path.trim().trim_matches('\0').replace('\\', "/");
        if clean.is_empty() || clean.len() > MAX_CANDIDATE_PATH_BYTES {
            return;
        }
        if self.paths.contains(clean.as_str()) {
            return;
        }
        if self.paths.len() >= MAX_CANDIDATE_PATHS {
            self.truncated = true;
            return;
        }
        self.paths.insert(clean);
    }

    fn insert_mapped_path(&mut self, path: &str) {
        self.insert_path(path);
        let forward = path.replace('\\', "/");
        let trimmed = forward.trim_start_matches('/');
        if let Some(tail) = strip_prefix_ci(trimmed, "game/") {
            self.insert_path(&format!("FortniteGame/Content/{tail}"));
        } else if let Some(tail) = strip_prefix_ci(trimmed, "fortnitegame/content/") {
            self.insert_path(&format!("/Game/{tail}"));
        } else if strip_prefix_ci(trimmed, "athena/").is_some() {
            self.insert_path(&format!("FortniteGame/Content/{trimmed}"));
            self.insert_path(&format!("/Game/{trimmed}"));
            self.insert_path(&format!("/Game/Athena/Items/Cosmetics/{trimmed}"));
        }
    }

    fn add_path_family(&mut self, path: &str) {
        let normalized = path.trim().trim_matches('\0').replace('\\', "/");
        let trimmed = normalized.trim_end_matches('/');
        if trimmed.is_empty() {
            return;
        }
        self.insert_mapped_path(trimmed);
        let lower = trimmed.to_ascii_lowercase();
        let has_extension = [
            ".uasset", ".umap", ".uexp", ".ubulk", ".uobject", ".ini", ".json",
        ]
        .iter()
        .any(|ext| lower.ends_with(ext));
        if !has_extension {
            for extension in [".uasset", ".umap"] {
                let candidate = format!("{trimmed}{extension}");
                self.insert_mapped_path(&candidate);
            }
        }
    }

    fn add_package_variants(&mut self, prefix: &str, id: &str) {
        let clean_id = id.trim().trim_matches('/');
        if clean_id.is_empty() {
            return;
        }
        let base = format!("{prefix}{clean_id}");
        self.add_path_family(&base);
        if !clean_id.contains('/') {
            let nested = format!("{base}/{clean_id}");
            self.add_path_family(&nested);
            let object_path = format!("{base}.{clean_id}");
            self.insert_mapped_path(&object_path);
        }
    }

    fn add_any_seed(&mut self, raw: &str) {
        let trimmed = raw.trim().trim_matches('\0').trim();
        if trimmed.is_empty() || trimmed.len() > MAX_CANDIDATE_PATH_BYTES {
            return;
        }
        if let Some(path) = extract_game_path(trimmed) {
            self.add_path_family(path);
            return;
        }
        if trimmed.starts_with('/') && trimmed.contains('/') {
            self.add_path_family(trimmed);
            return;
        }
        let (category, id) = match trimmed.split_once(':') {
            Some((left, right)) if !right.is_empty() => (Some(left), right),
            _ => (None, trimmed),
        };
        if let Some(prefix) = prefix_for_seed(category, id) {
            self.add_package_variants(prefix, id);
            return;
        }
        if trimmed.contains('/') || trimmed.ends_with(".uasset") || trimmed.ends_with(".umap") {
            self.add_path_family(trimmed);
        }
    }

    fn add_static_defaults(&mut self) {
        for prefix in FORTNITE_VIRTUAL_PREFIXES {
            self.insert_mapped_path(prefix);
        }
        for id in BUILTIN_SEED_IDS {
            self.add_any_seed(id);
        }
        self.add_eras_toml_seeds();
        self.add_manifest_seeds();
    }

    fn add_eras_toml_seeds(&mut self) {
        let Some(path) = find_upward_file("config/eras.toml") else {
            return;
        };
        let Some(bytes) = read_small_file(&path, MAX_SEED_FILE_BYTES) else {
            return;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            return;
        };
        let Ok(value) = toml::from_str::<toml::Value>(&text) else {
            return;
        };
        let mut tokens = BTreeSet::new();
        let mut nodes = 0usize;
        collect_toml_tokens(&value, &mut tokens, &mut nodes, 0);
        for token in tokens {
            if looks_like_seed_token(&token) {
                self.add_any_seed(&token);
            }
        }
    }

    fn add_manifest_seeds(&mut self) {
        let mut manifest_paths: Vec<PathBuf> = Vec::new();
        if let Ok(value) = std::env::var("PROJECTR_PAK_SEED_MANIFESTS") {
            for part in value.split(';') {
                let part = part.trim();
                if !part.is_empty() {
                    manifest_paths.push(PathBuf::from(part));
                }
            }
        }
        for key in ["PROJECTR_PAK_SEED_MANIFEST", "PROJECT_R_SEED_MANIFEST"] {
            if let Ok(value) = std::env::var(key) {
                let value = value.trim();
                if !value.is_empty() {
                    manifest_paths.push(PathBuf::from(value));
                }
            }
        }
        for relative in [
            "data/auto_update_manifest.json",
            "ProjectR_Data/auto_update_manifest.json",
        ] {
            if let Some(path) = find_upward_file(relative) {
                manifest_paths.push(path);
            }
        }
        manifest_paths.sort();
        manifest_paths.dedup();
        let mut tokens: Vec<String> = Vec::new();
        let mut seen_tokens = BTreeSet::new();
        for path in manifest_paths {
            let Some(bytes) = read_small_file(&path, MAX_SEED_FILE_BYTES) else {
                continue;
            };
            let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            let mut nodes = 0usize;
            collect_json_tokens(&value, &mut tokens, &mut seen_tokens, &mut nodes);
            if tokens.len() >= MAX_SEED_TOKENS {
                break;
            }
        }
        for token in tokens {
            self.add_any_seed(&token);
        }
    }

    fn add_sibling_candidates(&mut self, archive_path: &Path, keys: &[[u8; 32]]) {
        let directory = archive_path.parent().unwrap_or_else(|| Path::new("."));
        let stem = archive_path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        let mut utocs: Vec<PathBuf> = Vec::new();
        let same_stem_utoc = directory.join(format!("{stem}.utoc"));
        if same_stem_utoc.is_file() {
            utocs.push(same_stem_utoc);
        }
        let mut other_utocs: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(directory) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let is_utoc = path
                    .extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("utoc"));
                if is_utoc && !utocs.contains(&path) {
                    other_utocs.push(path);
                }
            }
        }
        other_utocs.sort();
        for path in other_utocs
            .into_iter()
            .take(MAX_SIBLING_UTOCS.saturating_sub(utocs.len()))
        {
            utocs.push(path);
        }
        let mut budget = MAX_SIBLING_TOTAL_BYTES;
        for utoc in &utocs {
            if budget == 0 {
                break;
            }
            match IostoreArchive::open(utoc) {
                Ok(archive) => {
                    let chunk_count = archive.chunks_len().min(MAX_SIBLING_CHUNKS);
                    for chunk_index in 0..chunk_count {
                        if budget == 0 {
                            break;
                        }
                        let want = budget.min(MAX_SIBLING_CHUNK_BYTES);
                        if let Ok(prefix) = archive.read_chunk(chunk_index, keys, want) {
                            budget = budget.saturating_sub(prefix.len());
                            self.add_bytes_candidates(&prefix);
                        }
                    }
                }
                Err(_) => {
                    if let Some(bytes) = read_small_file(utoc, MAX_SEED_FILE_BYTES) {
                        self.add_bytes_candidates(&bytes);
                    }
                }
            }
        }
        let mut ucas_paths: Vec<PathBuf> = Vec::new();
        let same_stem_ucas = directory.join(format!("{stem}.ucas"));
        if same_stem_ucas.is_file() {
            ucas_paths.push(same_stem_ucas);
        }
        let mut other_ucas: Vec<PathBuf> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(directory) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let is_ucas = path
                    .extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ucas"));
                if is_ucas && !ucas_paths.contains(&path) {
                    other_ucas.push(path);
                }
            }
        }
        other_ucas.sort();
        for path in other_ucas
            .into_iter()
            .take(MAX_SIBLING_UCAS.saturating_sub(ucas_paths.len()))
        {
            ucas_paths.push(path);
        }
        for ucas in ucas_paths {
            if budget == 0 {
                break;
            }
            let Ok(metadata) = std::fs::metadata(&ucas) else {
                continue;
            };
            let file_len = metadata.len();
            if file_len == 0 {
                continue;
            }
            let Ok(mut file) = File::open(&ucas) else {
                continue;
            };
            let max_region = (MAX_SIBLING_CHUNK_BYTES as u64).min(budget as u64);
            let head_len = file_len.min(max_region);
            if let Ok(head_len_usize) = usize::try_from(head_len) {
                if let Ok(bytes) = read_at(&mut file, file_len, 0, head_len_usize, "sibling ucas") {
                    budget = budget.saturating_sub(bytes.len());
                    self.add_bytes_candidates(&bytes);
                }
            }
            if file_len > head_len && budget > 0 {
                let tail_budget = (MAX_SIBLING_CHUNK_BYTES as u64).min(budget as u64);
                let tail_len = file_len.min(tail_budget);
                let tail_offset = file_len.saturating_sub(tail_len);
                if let Ok(tail_len_usize) = usize::try_from(tail_len) {
                    if let Ok(bytes) = read_at(
                        &mut file,
                        file_len,
                        tail_offset,
                        tail_len_usize,
                        "sibling ucas",
                    ) {
                        budget = budget.saturating_sub(bytes.len());
                        self.add_bytes_candidates(&bytes);
                    }
                }
            }
        }
    }

    fn add_bytes_candidates(&mut self, bytes: &[u8]) {
        if let Ok(header) = parse_zen_package_header(bytes) {
            if !header.package_name.is_empty() {
                self.add_any_seed(&header.package_name);
            }
            for name in header.names().iter().take(128) {
                if looks_like_seed_token(name) {
                    self.add_any_seed(name);
                }
            }
        }
        let mut ascii = String::new();
        for &byte in bytes {
            if (0x20..=0x7e).contains(&byte) {
                ascii.push(char::from(byte));
                if ascii.len() >= MAX_RAW_STRING_BYTES {
                    self.add_text_candidate(&ascii);
                    ascii.clear();
                }
            } else {
                if ascii.len() >= 4 {
                    self.add_text_candidate(&ascii);
                }
                ascii.clear();
            }
        }
        if ascii.len() >= 4 {
            self.add_text_candidate(&ascii);
        }
        let mut utf16 = String::new();
        let mut cursor = 0usize;
        while cursor.saturating_add(1) < bytes.len() {
            let low = bytes.get(cursor).copied().unwrap_or(0);
            let high = bytes.get(cursor.saturating_add(1)).copied().unwrap_or(0);
            if high == 0 && (0x20..=0x7e).contains(&low) {
                utf16.push(char::from(low));
                cursor = cursor.saturating_add(2);
                if utf16.len() >= MAX_RAW_STRING_BYTES {
                    self.add_text_candidate(&utf16);
                    utf16.clear();
                }
            } else {
                if utf16.len() >= 4 {
                    self.add_text_candidate(&utf16);
                }
                utf16.clear();
                cursor = cursor.saturating_add(1);
            }
        }
        if utf16.len() >= 4 {
            self.add_text_candidate(&utf16);
        }
    }

    fn add_text_candidate(&mut self, text: &str) {
        if let Some(path) = extract_game_path(text) {
            self.add_any_seed(path);
            return;
        }
        if looks_like_seed_token(text) && looks_like_seed_id(text) {
            self.add_any_seed(text);
        }
    }

    fn into_vec(self) -> Vec<String> {
        self.paths.into_iter().collect()
    }
}

fn extract_game_path(text: &str) -> Option<&str> {
    let start = text
        .find("/Game/")
        .or_else(|| text.find("FortniteGame/Content/"))?;
    let candidate = text.get(start..)?;
    let lower = candidate.to_ascii_lowercase();
    for extension in [".uasset", ".umap", ".uexp", ".ubulk", ".uobject"] {
        if let Some(position) = lower.find(extension) {
            if let Some(end) = position.checked_add(extension.len()) {
                return candidate.get(..end);
            }
        }
    }
    let end = candidate
        .char_indices()
        .find(|(_, ch)| !(ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | '-' | '.')))
        .map(|(index, _)| index)
        .unwrap_or(candidate.len());
    let trimmed = candidate.get(..end)?.trim_end_matches(['.', '/']);
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn looks_like_seed_token(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.len() < 4 || trimmed.len() > MAX_CANDIDATE_PATH_BYTES {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    trimmed.contains("/Game/")
        || lower.contains("fortnitegame/content/")
        || lower.contains("playlist_")
        || lower.contains("cid_")
        || lower.contains("bid_")
        || lower.contains("pid_")
        || lower.contains("gid_")
        || lower.contains("eid_")
        || lower.contains("wid_")
        || lower.contains("lsid_")
        || lower.contains("mpid_")
        || lower.contains("wrap_")
        || lower.contains("athena")
        || lower.contains("fortweapon")
        || lower.contains("sparks")
        || lower.contains("spark_")
        || lower.contains("shoe")
        || lower.contains("cosmetic")
        || lower.contains("backpack_")
        || lower.contains("character_")
        || lower.contains("pickaxe_")
        || lower.contains("glider_")
        || lower.contains("dance_")
        || lower.contains("emote_")
        || lower.contains("instrument_")
        || lower.contains(".uasset")
        || lower.contains(".umap")
}

fn looks_like_seed_id(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.len() < 4 || trimmed.len() > 256 {
        return false;
    }
    trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | ':' | '/'))
}

fn prefix_for_category(category: &str) -> Option<&'static str> {
    let lower = category.trim().trim_matches('*').to_ascii_lowercase();
    match lower.as_str() {
        "athenacharacter" | "character" => Some("/Game/Athena/Items/Cosmetics/Characters/"),
        "athenabackpack" | "backpack" => Some("/Game/Athena/Items/Cosmetics/Backpacks/"),
        "athenapickaxe" | "pickaxe" => Some("/Game/Athena/Items/Cosmetics/Pickaxes/"),
        "athenaglider" | "glider" => Some("/Game/Athena/Items/Cosmetics/Gliders/"),
        "athenadance" | "dance" | "emote" => Some("/Game/Athena/Items/Cosmetics/Dances/"),
        "athenaitemwrap" | "itemwrap" | "wrap" => Some("/Game/Athena/Items/Cosmetics/Wraps/"),
        "athenamusicpack" | "musicpack" => Some("/Game/Athena/Items/Cosmetics/MusicPacks/"),
        "athenaloadingscreen" | "loadingscreen" => {
            Some("/Game/Athena/Items/Cosmetics/LoadingScreens/")
        }
        "athenashoe" | "cosmeticshoes" | "shoes" | "shoe" => {
            Some("/Game/Athena/Items/Cosmetics/Shoes/")
        }
        "sparks" | "athenasparks" | "instrument" => Some("/Game/Athena/Items/Cosmetics/Sparks/"),
        "fortweapon" | "athenaweapon" | "weapon" | "weapons" => Some("/Game/Items/Weapons/"),
        "playlist" | "playlists" => Some("/Game/Athena/Playlists/"),
        _ => None,
    }
}

fn prefix_for_seed(category: Option<&str>, id: &str) -> Option<&'static str> {
    if let Some(category) = category {
        if let Some(prefix) = prefix_for_category(category) {
            return Some(prefix);
        }
    }
    let lower = id.to_ascii_lowercase();
    if lower.starts_with("cid_") || lower.starts_with("character_") {
        Some("/Game/Athena/Items/Cosmetics/Characters/")
    } else if lower.starts_with("bid_") || lower.starts_with("backpack_") {
        Some("/Game/Athena/Items/Cosmetics/Backpacks/")
    } else if lower.starts_with("pid_") || lower.starts_with("pickaxe_") {
        Some("/Game/Athena/Items/Cosmetics/Pickaxes/")
    } else if lower.starts_with("gid_") || lower.starts_with("glider_") {
        Some("/Game/Athena/Items/Cosmetics/Gliders/")
    } else if lower.starts_with("eid_")
        || lower.starts_with("dance_")
        || lower.starts_with("emote_")
    {
        Some("/Game/Athena/Items/Cosmetics/Dances/")
    } else if lower.starts_with("wrap_") || lower.starts_with("itemwrap_") {
        Some("/Game/Athena/Items/Cosmetics/Wraps/")
    } else if lower.starts_with("musicpack_") || lower.starts_with("mpid_") {
        Some("/Game/Athena/Items/Cosmetics/MusicPacks/")
    } else if lower.starts_with("loadingscreen_") || lower.starts_with("lsid_") {
        Some("/Game/Athena/Items/Cosmetics/LoadingScreens/")
    } else if lower.starts_with("shoe_")
        || lower.starts_with("shoes_")
        || lower.starts_with("athenashoe_")
    {
        Some("/Game/Athena/Items/Cosmetics/Shoes/")
    } else if lower.starts_with("spark_")
        || lower.starts_with("sparks_")
        || lower.starts_with("instrument_")
    {
        Some("/Game/Athena/Items/Cosmetics/Sparks/")
    } else if lower.starts_with("playlist_") || lower.starts_with("play_") {
        Some("/Game/Athena/Playlists/")
    } else if lower.starts_with("wid_")
        || lower.starts_with("fortweapon_")
        || lower.starts_with("weapon_")
    {
        Some("/Game/Items/Weapons/")
    } else {
        None
    }
}

fn find_upward_file(relative: &str) -> Option<PathBuf> {
    let mut directory = std::env::current_dir().ok()?;
    for _ in 0..8 {
        let candidate = directory.join(relative);
        if candidate.is_file() {
            return Some(candidate);
        }
        if !directory.pop() {
            break;
        }
    }
    None
}

fn read_small_file(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let length = usize::try_from(metadata.len()).ok()?;
    let mut file = File::open(path).ok()?;
    read_at(&mut file, metadata.len(), 0, length, "candidate seed file").ok()
}

fn collect_toml_tokens(
    value: &toml::Value,
    tokens: &mut BTreeSet<String>,
    nodes: &mut usize,
    depth: usize,
) {
    if *nodes >= MAX_SEED_JSON_NODES || depth > 32 {
        return;
    }
    *nodes = nodes.saturating_add(1);
    match value {
        toml::Value::String(text) => {
            if tokens.len() < MAX_SEED_TOKENS {
                tokens.insert(text.clone());
            }
        }
        toml::Value::Array(items) => {
            for item in items {
                collect_toml_tokens(item, tokens, nodes, depth.saturating_add(1));
            }
        }
        toml::Value::Table(table) => {
            for item in table.values() {
                collect_toml_tokens(item, tokens, nodes, depth.saturating_add(1));
            }
        }
        _ => {}
    }
}

fn collect_json_tokens(
    value: &Value,
    tokens: &mut Vec<String>,
    seen: &mut BTreeSet<String>,
    nodes: &mut usize,
) {
    if *nodes >= MAX_SEED_JSON_NODES || tokens.len() >= MAX_SEED_TOKENS {
        return;
    }
    *nodes = nodes.saturating_add(1);
    match value {
        Value::String(text) => {
            if looks_like_seed_token(text) && seen.insert(text.clone()) {
                tokens.push(text.clone());
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_json_tokens(item, tokens, seen, nodes);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_json_tokens(item, tokens, seen, nodes);
            }
        }
        _ => {}
    }
}

/// Expand asset IDs, object names or virtual paths into deterministic candidate
/// package paths (including `/Game/...` and `FortniteGame/Content/...` forms).
pub fn candidate_paths_from_ids<I, S>(ids: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut candidates = CandidateSet::new();
    for id in ids {
        candidates.add_any_seed(id.as_ref());
    }
    candidates.into_vec()
}

/// Build the full deterministic candidate dictionary for one `.pak` archive.
///
/// `archive_path` enables sibling `.utoc`/`.ucas` cross-referencing. When no
/// archive path is available (for example a unit test), pass `None`.
pub fn collect_candidate_paths(
    archive_path: Option<&Path>,
    keys: &[[u8; 32]],
    extra_candidates: &[String],
) -> Vec<String> {
    let mut candidates = CandidateSet::new();
    candidates.add_static_defaults();
    for seed in extra_candidates {
        candidates.add_any_seed(seed);
    }
    if let Some(path) = archive_path {
        candidates.add_sibling_candidates(path, keys);
    }
    if candidates.truncated {
        tracing::warn!(
            limit = MAX_CANDIDATE_PATHS,
            "pak path-hash candidate dictionary reached its limit; some hashes may stay unmapped"
        );
    }
    candidates.into_vec()
}

/// Check whether a package name (UTF-16LE lowercased CityHash64) matches a
/// sibling IoStore `FIoChunkId` package id.
pub fn matches_iostore_chunk_id(package_name: &str, chunk_ids: &[u64]) -> bool {
    let normalized = package_name.trim();
    let hash = ue_hash_string(normalized);
    chunk_ids.contains(&hash)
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
    fn fnv_path_hash_matches_real_v11_reference() {
        let hash = pak_path_hash("../../../", "Engine/Config/Base.ini", 0x9c4d_d25a, 11);
        assert_eq!(hash, 0xaef1_d2ba_e819_faf6);
        assert_eq!(
            fnv1a_64(b"", 0),
            FNV1A64_OFFSET_BASIS,
            "empty FNV-1a vector"
        );
        assert_eq!(fnv1a_64(b"a", 0), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a_64(b"foobar", 0), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn legacy_v10_swaps_fnv_constants() {
        let bytes = utf16le_path_bytes(&normalized_pak_relative_path(
            "../../../",
            "Engine/Config/Base.ini",
        ));
        let seed = 0x9c4d_d25a;
        let legacy = legacy_fnv64(&bytes, seed);
        let fixed = fnv1a_64(&bytes, seed);
        assert_ne!(legacy, fixed);
        let expected = {
            let mut hash = FNV1A64_PRIME.wrapping_add(seed);
            for &byte in &bytes {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(FNV1A64_OFFSET_BASIS);
            }
            hash
        };
        assert_eq!(legacy, expected);
        assert_eq!(
            pak_path_hash("../../../", "Engine/Config/Base.ini", seed, 10),
            legacy
        );
    }

    #[test]
    fn city_hash64_matches_reference_vectors() {
        assert_eq!(city_hash64(b""), 0x9ae1_6a3b_2f90_404f);
        assert_eq!(city_hash64(b"hello"), 0xb48b_e5a9_3138_0ce8);
        assert_eq!(
            city_hash64_with_seed(b"", 0),
            hash_len_16(city_hash64(b"").wrapping_sub(CITY_K2), 0)
        );
    }

    #[test]
    fn hash_string_uses_utf16le_ascii_lowercase() {
        let bytes = utf16le_ascii_lowercase("CID_Abc").unwrap();
        assert_eq!(ue_hash_string("CID_Abc"), city_hash64(&bytes));
        assert_eq!(
            ue_hash_string_with_seed("CID_Abc", 7),
            city_hash64_with_seed(&bytes, 7)
        );
        assert_eq!(
            city_hash_path(
                "../../../",
                "/Game/Athena/Items/Cosmetics/Characters/CID_Abc"
            ),
            city_hash64(
                &utf16le_ascii_lowercase("game/athena/items/cosmetics/characters/cid_abc").unwrap()
            )
        );
    }

    #[test]
    fn candidate_generator_includes_prefixes_and_ids() {
        let generated = candidate_paths_from_ids(["CID_694_Athena_Commando_M_BananaAgent_Gold"]);
        assert!(generated.iter().any(|path| {
            path == "/Game/Athena/Items/Cosmetics/Characters/CID_694_Athena_Commando_M_BananaAgent_Gold.uasset"
        }));
        assert!(generated.iter().any(|path| {
            path == "FortniteGame/Content/Athena/Items/Cosmetics/Characters/CID_694_Athena_Commando_M_BananaAgent_Gold.uasset"
        }));
        let playlists = candidate_paths_from_ids(["Playlist_DefaultSolo"]);
        assert!(playlists
            .iter()
            .any(|path| { path == "/Game/Athena/Playlists/Playlist_DefaultSolo.uasset" }));
        let mut defaults = CandidateSet::new();
        defaults.add_static_defaults();
        let defaults = defaults.into_vec();
        for prefix in FORTNITE_VIRTUAL_PREFIXES {
            assert!(
                defaults.iter().any(|path| path == prefix),
                "missing prefix {prefix}"
            );
        }
        assert!(defaults
            .iter()
            .any(|path| path.starts_with("/Game/Athena/Items/Cosmetics/Characters/CID_001")));
    }

    #[test]
    fn json_manifest_tokens_include_catalog_ids() {
        let value: Value = serde_json::from_str(
            r#"{"assets":[{"id":"CID_999_ManifestHero"},{"other":"nope"}],"paths":["/Game/Items/Weapons/WID_ManifestRifle.uasset"]}"#,
        )
        .unwrap();
        let mut tokens = Vec::new();
        let mut seen = BTreeSet::new();
        let mut nodes = 0usize;
        collect_json_tokens(&value, &mut tokens, &mut seen, &mut nodes);
        assert!(tokens.iter().any(|token| token == "CID_999_ManifestHero"));
        assert!(tokens
            .iter()
            .any(|token| token == "/Game/Items/Weapons/WID_ManifestRifle.uasset"));
        let candidates = candidate_paths_from_ids(tokens);
        assert!(candidates.iter().any(|path| {
            path == "/Game/Athena/Items/Cosmetics/Characters/CID_999_ManifestHero.uasset"
        }));
    }

    #[test]
    fn hashes_cover_cross_version_and_cityhash_lookup() {
        let path = "/Game/Athena/Items/Cosmetics/Characters/CID_123_Hero/CID_123_Hero.uasset";
        let candidates = pak_path_hash_candidates("../../../", path, 42, 11);
        assert!(!candidates.is_empty());
        let relative = normalized_pak_relative_path("../../../", path);
        let bytes = utf16le_path_bytes(&relative);
        assert!(candidates.contains(&fnv1a_64(&bytes, 42)));
        assert!(candidates.contains(&legacy_fnv64(&bytes, 42)));
        assert!(candidates.contains(&city_hash64_with_seed(&bytes, 42)));
        assert!(candidates.contains(&city_hash64(&bytes)));
    }
}
