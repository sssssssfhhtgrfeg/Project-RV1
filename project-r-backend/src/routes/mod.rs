pub mod sprites;

use crate::cosmetic_locks::CosmeticLockTable;
use axum::extract::Path;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use std::path::PathBuf;

pub async fn http_cosmetic_locks() -> Json<CosmeticLockTable> {
    Json(CosmeticLockTable::load_from_catalog(std::path::Path::new(
        "assets/cosmetics/catalog.json",
    )))
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in bytes {
        a = (a + byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 12);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    out
}

/// Deterministic, non-blank 64x64 RGBA icon generated from a tile identifier.
/// Used when no hand-authored artwork exists so every shop tile is a visible
/// colored emblem instead of a transparent pixel or empty image.
pub fn generated_shop_icon_png(key: &str) -> Vec<u8> {
    let mut hash = 0x811C_9DC5u32;
    for byte in key.as_bytes() {
        hash ^= *byte as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    let r = 50 + (hash & 0x9F) as u8;
    let g = 50 + ((hash >> 8) & 0x9F) as u8;
    let b = 50 + ((hash >> 16) & 0x9F) as u8;
    const W: usize = 64;
    const H: usize = 64;
    let mut raw = Vec::with_capacity(H * (1 + W * 4));
    for y in 0..H {
        raw.push(0); // filter: None
        for x in 0..W {
            let edge = x < 3 || y < 3 || x >= W - 3 || y >= H - 3;
            let cx = x.abs_diff(W / 2);
            let cy = y.abs_diff(H / 2);
            let diamond = cx + cy < 20;
            let inner = cx + cy < 8;
            let stripe = (x + y) % 16 < 3;
            let (pr, pg, pb, pa) = if edge {
                (245, 245, 250, 255)
            } else if inner {
                (255, 255, 255, 255)
            } else if diamond {
                (r.saturating_add(60), g.saturating_add(40), b, 255)
            } else if stripe {
                (
                    r.saturating_add(25),
                    g.saturating_add(25),
                    b.saturating_add(35),
                    255,
                )
            } else {
                (r, g, b, 255)
            };
            raw.extend_from_slice(&[pr, pg, pb, pa]);
        }
    }
    // zlib stream with uncompressed deflate blocks.
    let mut zlib = vec![0x78, 0x01];
    let mut offset = 0usize;
    while offset < raw.len() {
        let end = (offset + 65_535).min(raw.len());
        let chunk = &raw[offset..end];
        let len = chunk.len() as u16;
        zlib.push(0x00);
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(chunk);
        offset = end;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(W as u32).to_be_bytes());
    ihdr.extend_from_slice(&(H as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    png.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&png_chunk(b"IDAT", &zlib));
    png.extend_from_slice(&png_chunk(b"IEND", &[]));
    png
}

/// `GET /api/cdn/shop-icons/:id.png` — local CDN for shop tile icons with a
/// guaranteed valid PNG fallback so clients never display blank tiles.
pub async fn http_shop_icon(Path(id): Path<String>) -> Response {
    let clean = id
        .trim()
        .trim_end_matches(".png")
        .replace(['/', '\\', ':'], "_");
    let roots = [
        PathBuf::from("data/assets/icons"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data/assets/icons"),
    ];
    let mut candidates: Vec<PathBuf> = Vec::new();
    for root in &roots {
        candidates.push(root.join(format!("{clean}.png")));
        if let Some((_, short)) = clean.split_once('_').or_else(|| clean.split_once(':')) {
            candidates.push(root.join(format!("{short}.png")));
        }
    }
    for root in &roots {
        candidates.push(root.join("fallback.png"));
    }
    let bytes = candidates
        .iter()
        .find_map(|path| std::fs::read(path).ok())
        .unwrap_or_else(|| generated_shop_icon_png(&clean));
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/png"));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    (StatusCode::OK, headers, bytes).into_response()
}

pub fn router() -> Router<crate::RouterState> {
    Router::new()
        .route("/api/cosmetics/locks", get(http_cosmetic_locks))
        .route("/api/cdn/shop-icons/:id", get(http_shop_icon))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn shop_icon_endpoint_serves_precomputed_real_artwork() {
        let resp = http_shop_icon(Path("cid_ot1_released_outfit.png".to_string())).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("icon body");
        let disk = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../data/assets/icons/cid_ot1_released_outfit.png"),
        )
        .expect("precomputed icon file");
        assert_eq!(&body[..], &disk[..]);
        assert!(body.len() > 2000);

        let fallback_resp = http_shop_icon(Path("definitely_missing_tile.png".to_string())).await;
        assert_eq!(fallback_resp.status(), StatusCode::OK);
        let fallback_body = axum::body::to_bytes(fallback_resp.into_body(), usize::MAX)
            .await
            .expect("fallback body");
        let fallback_disk = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../data/assets/icons/fallback.png"),
        )
        .expect("fallback icon file");
        assert_eq!(&fallback_body[..], &fallback_disk[..]);
        assert!(fallback_body.len() > 2000);
    }

    #[test]
    fn generated_shop_icon_is_a_valid_nonblank_png() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let png = generated_shop_icon_png("PermanentMega_weekly_featured_01");
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]));
        assert!(png.ends_with(&[0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82]));
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes([png[16], png[17], png[18], png[19]]), 64);
        assert_eq!(u32::from_be_bytes([png[20], png[21], png[22], png[23]]), 64);
        let mut pos = 8usize;
        let mut idat = Vec::new();
        while pos + 8 <= png.len() {
            let len =
                u32::from_be_bytes([png[pos], png[pos + 1], png[pos + 2], png[pos + 3]]) as usize;
            let kind = &png[pos + 4..pos + 8];
            let data = &png[pos + 8..pos + 8 + len];
            let expected_crc = u32::from_be_bytes([
                png[pos + 8 + len],
                png[pos + 9 + len],
                png[pos + 10 + len],
                png[pos + 11 + len],
            ]);
            let mut input = kind.to_vec();
            input.extend_from_slice(data);
            assert_eq!(crc32(&input), expected_crc, "chunk CRC");
            if kind == b"IDAT" {
                idat.extend_from_slice(data);
            }
            pos += 12 + len;
        }
        assert!(idat.len() > 64);
        assert_eq!(&idat[..2], &[0x78, 0x01]);
        assert_eq!(idat.len(), zlib_len_check(&idat));
        // Different tile IDs get distinct artwork.
        assert_ne!(png, generated_shop_icon_png("PermanentMega_daily_deals_01"));
    }

    fn zlib_len_check(stream: &[u8]) -> usize {
        // One or more stored deflate blocks followed by a 4-byte Adler-32.
        let mut pos = 2usize;
        loop {
            let len = u16::from_le_bytes([stream[pos + 1], stream[pos + 2]]) as usize;
            let nlen = u16::from_le_bytes([stream[pos + 3], stream[pos + 4]]);
            assert_eq!(!(len as u16), nlen);
            pos += 5 + len;
            if pos + 4 == stream.len() || stream[pos] != 0x00 {
                return pos + 4;
            }
        }
    }
}
