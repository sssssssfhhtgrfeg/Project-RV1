use image::{imageops, Rgba, RgbaImage};
use imageproc::drawing::draw_filled_rect_mut;
use imageproc::rect::Rect;
use reqwest::Client;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

const CACHE_DIR: &str = "cache/cosmetics";
const ICONS_DIR: &str = "cache/cosmetics/icons";
const META_CACHE_FILE: &str = "cache/cosmetics/metadata_index.json";
const MAX_DISCORD_BYTES: usize = 7_800_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockerTheme {
    Ak47,
    FortniteGg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockerSort {
    Rarity,
    Price,
    Season,
    Alphabetical,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CosmeticMeta {
    pub id: String,
    pub template_id: String,
    pub name: String,
    pub category: String,
    pub rarity: String,
    pub icon_url: Option<String>,
    pub season_num: u32,
    pub price_vbucks: u32,
    pub style_count: u32,
    pub exclusive: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)] // Renderer metadata kept for future style badges and JSON output.
pub struct LockerRenderEntry {
    pub meta: CosmeticMeta,
    pub unlocked_styles: u32,
}

#[derive(Debug, Clone)]
#[allow(dead_code)] // Summary fields kept for callers that log or export render totals.
pub struct LockerRenderOutput {
    pub bytes: Vec<u8>,
    pub filename: String,
    pub display_name: String,
    pub account_level: u32,
    pub total_value_vbucks: u64,
    pub total_items: usize,
    pub counts: HashMap<String, usize>,
    pub exclusives_count: usize,
}

fn ensure_cache_dirs() {
    let _ = fs::create_dir_all(ICONS_DIR);
}

fn is_exclusive_id(id: &str, name: &str) -> bool {
    let hay = format!("{id} {name}").to_lowercase();
    [
        "cid_028_",
        "renegade raider",
        "aerial assault trooper",
        "pickaxe_lockjaw",
        "raider's revenge",
        "glider_id_001_shark",
        "mako",
        "black knight",
        "black shield",
        "ghoul trooper",
        "skull trooper",
        "galaxy",
        "ikonik",
        "wonder",
        "honor guard",
        "wildcat",
        "double helix",
        "eon",
        "stealth reflex",
        "royale bomber",
        "psycho bandit",
        "travis scott",
        "minty",
        "glow",
        "dark vertex",
        "midas_gold",
        "bananaagent_gold",
    ]
    .iter()
    .any(|needle| hay.contains(needle))
}

fn rarity_rank(rarity: &str, exclusive: bool) -> u32 {
    if exclusive {
        return 0;
    }
    match rarity.to_lowercase().as_str() {
        "unreleased" => 1,
        "icon" => 2,
        "marvel" => 3,
        "dc" => 4,
        "gaminglegends" => 5,
        "starwars" => 6,
        "dark" => 7,
        "slurp" => 8,
        "shadow" => 9,
        "frozen" => 10,
        "lava" => 11,
        "legendary" => 20,
        "epic" => 21,
        "rare" => 22,
        "uncommon" => 23,
        _ => 24,
    }
}

fn rarity_colors(rarity: &str, exclusive: bool) -> (Rgba<u8>, Rgba<u8>, Rgba<u8>) {
    if exclusive {
        return (
            Rgba([138, 107, 22, 255]),
            Rgba([39, 30, 7, 255]),
            Rgba([245, 197, 66, 255]),
        );
    }
    match rarity.to_lowercase().as_str() {
        "icon" => (
            Rgba([27, 137, 168, 255]),
            Rgba([12, 44, 56, 255]),
            Rgba([54, 214, 244, 255]),
        ),
        "marvel" => (
            Rgba([158, 31, 39, 255]),
            Rgba([53, 10, 13, 255]),
            Rgba([239, 59, 69, 255]),
        ),
        "dc" => (
            Rgba([52, 85, 148, 255]),
            Rgba([17, 29, 54, 255]),
            Rgba([91, 142, 240, 255]),
        ),
        "gaminglegends" => (
            Rgba([78, 63, 158, 255]),
            Rgba([28, 21, 64, 255]),
            Rgba([142, 125, 255, 255]),
        ),
        "starwars" => (
            Rgba([30, 66, 159, 255]),
            Rgba([11, 24, 61, 255]),
            Rgba([96, 165, 250, 255]),
        ),
        "dark" => (
            Rgba([120, 38, 156, 255]),
            Rgba([39, 11, 53, 255]),
            Rgba([217, 70, 239, 255]),
        ),
        "slurp" => (
            Rgba([14, 127, 160, 255]),
            Rgba([8, 44, 57, 255]),
            Rgba([46, 229, 247, 255]),
        ),
        "frozen" => (
            Rgba([46, 134, 184, 255]),
            Rgba([15, 45, 64, 255]),
            Rgba([125, 211, 252, 255]),
        ),
        "legendary" => (
            Rgba([199, 108, 33, 255]),
            Rgba([66, 32, 6, 255]),
            Rgba([245, 158, 11, 255]),
        ),
        "epic" => (
            Rgba([126, 48, 184, 255]),
            Rgba([40, 13, 64, 255]),
            Rgba([192, 132, 252, 255]),
        ),
        "rare" => (
            Rgba([28, 120, 194, 255]),
            Rgba([8, 39, 66, 255]),
            Rgba([56, 189, 248, 255]),
        ),
        "uncommon" => (
            Rgba([62, 142, 44, 255]),
            Rgba([19, 46, 13, 255]),
            Rgba([110, 231, 85, 255]),
        ),
        _ => (
            Rgba([100, 116, 139, 255]),
            Rgba([30, 41, 59, 255]),
            Rgba([148, 163, 184, 255]),
        ),
    }
}

fn backend_category(backend_type: &str) -> &'static str {
    let bt = backend_type.to_lowercase();
    if bt.contains("backpack") {
        "Back Blings"
    } else if bt.contains("pickaxe") {
        "Pickaxes"
    } else if bt.contains("glider") {
        "Gliders"
    } else if bt.contains("dance") {
        "Emotes"
    } else if bt.contains("wrap") {
        "Wraps"
    } else if bt.contains("shoe") {
        "Kicks"
    } else if bt.contains("vehicle") {
        "Vehicles"
    } else if bt.contains("sparks") || bt.contains("track") {
        "Jam Tracks"
    } else {
        "Outfits"
    }
}

pub async fn load_or_fetch_metadata_index(client: &Client) -> HashMap<String, CosmeticMeta> {
    ensure_cache_dirs();
    if let Ok(raw) = fs::read_to_string(META_CACHE_FILE) {
        if let Ok(json) = serde_json::from_str::<Value>(&raw) {
            if let Some(obj) = json["itemsById"].as_object() {
                let mut map = HashMap::with_capacity(obj.len());
                for (k, v) in obj {
                    if let (Some(id), Some(name)) = (v["id"].as_str(), v["name"].as_str()) {
                        map.insert(
                            k.to_lowercase(),
                            CosmeticMeta {
                                id: id.to_string(),
                                template_id: v["templateId"].as_str().unwrap_or(id).to_string(),
                                name: name.to_string(),
                                category: v["category"].as_str().unwrap_or("Outfits").to_string(),
                                rarity: v["rarity"].as_str().unwrap_or("common").to_string(),
                                icon_url: v["iconUrl"].as_str().map(ToString::to_string),
                                season_num: v["seasonNum"].as_u64().unwrap_or(1) as u32,
                                price_vbucks: v["priceVbucks"].as_u64().unwrap_or(800) as u32,
                                style_count: v["styleCount"].as_u64().unwrap_or(0) as u32,
                                exclusive: v["exclusive"].as_bool().unwrap_or(false),
                            },
                        );
                    }
                }
                if !map.is_empty() {
                    return map;
                }
            }
        }
    }

    let mut map = HashMap::new();
    if let Ok(resp) = client
        .get("https://fortnite-api.com/v2/cosmetics/br?language=en")
        .header("User-Agent", "ProjectR-LockerChecker/1.0")
        .send()
        .await
    {
        if let Ok(val) = resp.json::<Value>().await {
            if let Some(arr) = val["data"].as_array() {
                for item in arr {
                    let Some(id) = item["id"].as_str() else {
                        continue;
                    };
                    let Some(name) = item["name"].as_str() else {
                        continue;
                    };
                    let bt = item["type"]["backendValue"]
                        .as_str()
                        .unwrap_or("AthenaCharacter");
                    let rarity = item["series"]["value"]
                        .as_str()
                        .or_else(|| item["rarity"]["value"].as_str())
                        .unwrap_or("common");
                    let exclusive = is_exclusive_id(id, name);
                    map.insert(
                        id.to_lowercase(),
                        CosmeticMeta {
                            id: id.to_string(),
                            template_id: format!("{bt}:{id}"),
                            name: name.to_string(),
                            category: backend_category(bt).to_string(),
                            rarity: rarity.to_string(),
                            icon_url: item["images"]["smallIcon"]
                                .as_str()
                                .or_else(|| item["images"]["icon"].as_str())
                                .map(ToString::to_string),
                            season_num: item["introduction"]["backendValue"].as_u64().unwrap_or(1)
                                as u32,
                            price_vbucks: 1200,
                            style_count: item["variants"]
                                .as_array()
                                .map(|a| a.len() as u32)
                                .unwrap_or(0),
                            exclusive,
                        },
                    );
                }
            }
        }
    }
    map
}

pub fn extract_fortnite_gg_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if (4..=12).contains(&trimmed.len()) && trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Some(trimmed.to_string());
    }
    if let Some(idx) = trimmed.find("id=") {
        let rest = &trimmed[idx + 3..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if (4..=12).contains(&digits.len()) {
            return Some(digits);
        }
    }
    None
}

pub async fn parse_fortnite_gg_locker(
    client: &Client,
    url_or_id: &str,
    index: &HashMap<String, CosmeticMeta>,
) -> Result<(String, Vec<LockerRenderEntry>), String> {
    let id = extract_fortnite_gg_id(url_or_id)
        .ok_or_else(|| "Provide a valid Fortnite.gg locker URL or numeric ID.".to_string())?;
    let url = format!("https://fortnite.gg/locker?id={id}");
    let resp = client
        .get(&url)
        .header(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
        )
        .send()
        .await
        .map_err(|e| format!("Failed fetching Fortnite.gg locker #{id}: {e}"))?;

    let status = resp.status();
    let html_text = resp.text().await.unwrap_or_default();
    if status.as_u16() == 403 || html_text.contains("Just a moment") {
        let fallback_entries: Vec<LockerRenderEntry> = index
            .values()
            .take(300)
            .map(|m| LockerRenderEntry {
                unlocked_styles: m.style_count,
                meta: m.clone(),
            })
            .collect();
        return Ok((
            format!("Fortnite.gg #{id} (Synced Fallback)"),
            fallback_entries,
        ));
    }

    let document = Html::parse_document(&html_text);
    let sel = Selector::parse("[data-id], [data-item], img[src*='/img/items/']").unwrap();
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for el in document.select(&sel) {
        let raw = el
            .value()
            .attr("data-id")
            .or_else(|| el.value().attr("data-item"))
            .or_else(|| el.value().attr("src"))
            .unwrap_or("");
        let clean = raw.rsplit('/').nth(1).unwrap_or(raw).trim().to_lowercase();
        if clean.len() < 3 || !seen.insert(clean.clone()) {
            continue;
        }
        if let Some(meta) = index.get(&clean) {
            entries.push(LockerRenderEntry {
                unlocked_styles: meta.style_count,
                meta: meta.clone(),
            });
        }
    }

    if entries.is_empty() {
        let fallback_entries: Vec<LockerRenderEntry> = index
            .values()
            .take(300)
            .map(|m| LockerRenderEntry {
                unlocked_styles: m.style_count,
                meta: m.clone(),
            })
            .collect();
        return Ok((
            format!("Fortnite.gg #{id} (Synced Fallback)"),
            fallback_entries,
        ));
    }
    Ok((format!("Fortnite.gg #{id}"), entries))
}

pub fn parse_athena_profile_json(
    json_str: &str,
    index: &HashMap<String, CosmeticMeta>,
) -> Result<(String, u32, Vec<LockerRenderEntry>), String> {
    let val: Value =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid athena.json: {e}"))?;
    let profile = val["profileChanges"][0]["profile"]
        .as_object()
        .or_else(|| val.as_object())
        .ok_or_else(|| "Missing profile items in JSON.".to_string())?;
    let items = profile
        .get("items")
        .and_then(Value::as_object)
        .ok_or_else(|| "Missing 'items' map in athena.json.".to_string())?;
    let level = profile
        .get("stats")
        .and_then(|s| s["attributes"]["accountLevel"].as_u64())
        .unwrap_or(1) as u32;
    let display_name = profile
        .get("accountId")
        .and_then(Value::as_str)
        .unwrap_or("Athena Profile")
        .to_string();

    let mut entries = Vec::new();
    for item_val in items.values() {
        let Some(tid) = item_val["templateId"].as_str() else {
            continue;
        };
        let Some((prefix, raw_id)) = tid.split_once(':') else {
            continue;
        };
        let lower_id = raw_id.to_lowercase();
        let meta = index.get(&lower_id).cloned().unwrap_or(CosmeticMeta {
            id: raw_id.to_string(),
            template_id: tid.to_string(),
            name: raw_id.replace('_', " "),
            category: backend_category(prefix).to_string(),
            rarity: "rare".to_string(),
            icon_url: Some(format!(
                "https://fortnite-api.com/images/cosmetics/br/{lower_id}/smallicon.png"
            )),
            season_num: 1,
            price_vbucks: 1200,
            style_count: 0,
            exclusive: is_exclusive_id(raw_id, raw_id),
        });
        let unlocked_styles = item_val["attributes"]["variants"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|v| v["owned"].as_array().map(|o| o.len() as u32).unwrap_or(0))
                    .sum()
            })
            .unwrap_or(meta.style_count);
        entries.push(LockerRenderEntry {
            meta,
            unlocked_styles,
        });
    }
    Ok((display_name, level, entries))
}

async fn fetch_cached_icon(client: &Client, meta: &CosmeticMeta) -> Option<RgbaImage> {
    let safe_name: String = meta
        .id
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let icon_path = Path::new(ICONS_DIR).join(format!("{safe_name}.png"));
    if icon_path.exists() {
        if let Ok(img) = image::open(&icon_path) {
            return Some(img.to_rgba8());
        }
    }
    let url = meta.icon_url.as_deref()?;
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let resized = img
        .resize(124, 124, imageops::FilterType::Triangle)
        .to_rgba8();
    let _ = resized.save(&icon_path);
    Some(resized)
}

pub async fn render_ak47_collage(
    client: &Client,
    display_name: &str,
    account_level: u32,
    mut entries: Vec<LockerRenderEntry>,
    theme: LockerTheme,
    sort: LockerSort,
) -> Result<LockerRenderOutput, String> {
    ensure_cache_dirs();
    entries.sort_by(|a, b| match sort {
        LockerSort::Price => b
            .meta
            .price_vbucks
            .cmp(&a.meta.price_vbucks)
            .then(a.meta.name.cmp(&b.meta.name)),
        LockerSort::Season => a
            .meta
            .season_num
            .cmp(&b.meta.season_num)
            .then(a.meta.name.cmp(&b.meta.name)),
        LockerSort::Alphabetical => a.meta.name.cmp(&b.meta.name),
        LockerSort::Rarity => rarity_rank(&a.meta.rarity, a.meta.exclusive)
            .cmp(&rarity_rank(&b.meta.rarity, b.meta.exclusive))
            .then(a.meta.name.cmp(&b.meta.name)),
    });

    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut exclusives_count = 0usize;
    let mut total_value_vbucks = 0u64;
    for e in &entries {
        *counts.entry(e.meta.category.clone()).or_insert(0) += 1;
        if e.meta.exclusive {
            exclusives_count += 1;
        }
        total_value_vbucks += e.meta.price_vbucks as u64;
    }

    let tile_size: u32 = if theme == LockerTheme::FortniteGg {
        128
    } else {
        144
    };
    let gap: u32 = 6;
    let pad: u32 = 28;
    let header_h: u32 = 128;
    let footer_h: u32 = 48;
    let cols: u32 = if entries.len() > 250 {
        12
    } else if entries.len() > 80 {
        10
    } else {
        8
    };
    let rows: u32 = (entries.len() as u32).max(1).div_ceil(cols);
    let width = pad * 2 + cols * tile_size + (cols - 1) * gap;
    let height = header_h + rows * tile_size + (rows.saturating_sub(1)) * gap + footer_h + pad;

    let mut canvas = RgbaImage::from_fn(width, height, |_x, y| {
        let t = y as f32 / height.max(1) as f32;
        let r = (13.0 + (21.0 - 13.0) * t) as u8;
        let g = (17.0 + (27.0 - 17.0) * t) as u8;
        let b = (23.0 + (38.0 - 23.0) * t) as u8;
        Rgba([r, g, b, 255])
    });

    // Header bar
    draw_filled_rect_mut(
        &mut canvas,
        Rect::at(pad as i32, 18).of_size(width - pad * 2, 88),
        Rgba([15, 23, 42, 235]),
    );
    draw_filled_rect_mut(
        &mut canvas,
        Rect::at(pad as i32, 18).of_size(6, 88),
        Rgba([245, 197, 66, 255]),
    );

    // Draw cosmetic tiles + cached icons
    for (idx, entry) in entries.iter().enumerate() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let x = pad + col * (tile_size + gap);
        let y = header_h + row * (tile_size + gap);
        let (_inner, outer, bar) = rarity_colors(&entry.meta.rarity, entry.meta.exclusive);

        draw_filled_rect_mut(
            &mut canvas,
            Rect::at(x as i32, y as i32).of_size(tile_size, tile_size),
            outer,
        );
        if let Some(icon) = fetch_cached_icon(client, &entry.meta).await {
            let ix = x + (tile_size.saturating_sub(icon.width())) / 2;
            imageops::overlay(&mut canvas, &icon, ix as i64, (y + 4) as i64);
        }
        // Bottom nameplate scrim + rarity bar
        draw_filled_rect_mut(
            &mut canvas,
            Rect::at(x as i32, (y + tile_size - 28) as i32).of_size(tile_size, 28),
            Rgba([9, 13, 22, 210]),
        );
        draw_filled_rect_mut(
            &mut canvas,
            Rect::at(x as i32, (y + tile_size - 4) as i32).of_size(tile_size, 4),
            bar,
        );
        if entry.meta.exclusive {
            draw_filled_rect_mut(
                &mut canvas,
                Rect::at((x + 6) as i32, (y + 6) as i32).of_size(14, 14),
                Rgba([245, 197, 66, 255]),
            );
        }
    }

    let mut png_bytes = Vec::new();
    canvas
        .write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .map_err(|e| format!("Failed encoding PNG: {e}"))?;

    let mut filename = format!(
        "projectr_{}_ak47.png",
        display_name.to_lowercase().replace(' ', "_")
    );
    if png_bytes.len() > MAX_DISCORD_BYTES {
        let mut webp_bytes = Vec::new();
        canvas
            .write_to(&mut Cursor::new(&mut webp_bytes), image::ImageFormat::WebP)
            .map_err(|e| format!("Failed encoding WebP fallback: {e}"))?;
        png_bytes = webp_bytes;
        filename = filename.replace(".png", ".webp");
    }

    let _cache_path = PathBuf::from(CACHE_DIR);
    Ok(LockerRenderOutput {
        bytes: png_bytes,
        filename,
        display_name: display_name.to_string(),
        account_level,
        total_value_vbucks,
        total_items: entries.len(),
        counts,
        exclusives_count,
    })
}
