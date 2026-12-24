#!/usr/bin/env python3
import argparse
import hashlib
import hmac
import json
import os
import sys
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SPRITES_DIR = ROOT / "assets" / "sprites"
ICONS_DIR = SPRITES_DIR / "icons"
CATALOG_PATH = SPRITES_DIR / "catalog.json"
MANIFEST_PATH = SPRITES_DIR / "manifest.sha256.json"

ALL_VARIANTS = [
    "Base", "Gold", "Gummy", "Galaxy", "Holofoil", "Cube",
    "Quack", "Gem", "Fortune", "Cursed", "Cheat Master", "Infinite", "Out of Time",
]

BUILTIN_SPRITES = [
    {"id": "WID_Sprite_Held_Water", "name": "Water Sprite", "era": "C6", "type": "active", "rarity": "rare", "variants": ["Base"]},
    {"id": "WID_Sprite_Held_Air", "name": "Air Sprite", "era": "C6", "type": "active", "rarity": "rare", "variants": ["Base"]},
    {"id": "Athena_Sprite_Earth", "name": "Earth Sprite", "era": "C6", "type": "shrine", "rarity": "rare", "variants": ["Base"]},
    {"id": "WID_Sprite_Held_ZeroPoint", "name": "Dash Sprite", "era": "C6", "type": "active", "rarity": "epic", "variants": ["Base"]},
    {"id": "WID_Sprite_Held_WhisperRemedySweet", "name": "Superman Sprite", "era": "C6", "type": "active", "rarity": "mythic", "variants": ["Base"]},
    {"id": "ESD_EarthSprite", "name": "Earth Companion Sprite", "era": "C7", "type": "companion", "rarity": "rare", "variants": ALL_VARIANTS},
    {"id": "ESD_Spitfire", "name": "Fire Sprite", "era": "C7", "type": "companion", "rarity": "rare", "variants": ALL_VARIANTS},
    {"id": "ESD_Water", "name": "Water Companion Sprite", "era": "C7", "type": "companion", "rarity": "rare", "variants": ALL_VARIANTS},
    {"id": "ESD_FishySprite", "name": "Fishy Sprite", "era": "C7", "type": "companion", "rarity": "rare", "variants": ALL_VARIANTS},
    {"id": "ESD_AirSprite", "name": "Air Companion Sprite", "era": "C7", "type": "companion", "rarity": "rare", "variants": ALL_VARIANTS},
    {"id": "ESD_DuckSprite", "name": "Duck Sprite", "era": "C7", "type": "companion", "rarity": "epic", "variants": ALL_VARIANTS},
    {"id": "ESD_GhostSprite", "name": "Ghost Sprite", "era": "C7", "type": "companion", "rarity": "epic", "variants": ALL_VARIANTS},
    {"id": "ESD_DemonSprite", "name": "Demon Sprite", "era": "C7", "type": "companion", "rarity": "epic", "variants": ALL_VARIANTS},
    {"id": "ESD_KingSprite", "name": "King Sprite", "era": "C7", "type": "companion", "rarity": "epic", "variants": ALL_VARIANTS},
    {"id": "ESD_SoccerSprite", "name": "Striker Sprite", "era": "C7", "type": "companion", "rarity": "epic", "variants": ALL_VARIANTS},
    {"id": "ESD_DrifterSprite", "name": "Aura Sprite", "era": "C7", "type": "companion", "rarity": "epic", "variants": ALL_VARIANTS},
    {"id": "ESD_SleepySprite", "name": "Dream Sprite", "era": "C7", "type": "companion", "rarity": "legendary", "variants": ALL_VARIANTS},
    {"id": "ESD_PunkSprite", "name": "Punk Sprite", "era": "C7", "type": "companion", "rarity": "legendary", "variants": ALL_VARIANTS},
    {"id": "ESD_SevenSprite", "name": "Seven Sprite", "era": "C7", "type": "companion", "rarity": "legendary", "variants": ALL_VARIANTS},
    {"id": "ESD_PeelySprite", "name": "Peeky Peely Sprite", "era": "C7", "type": "companion", "rarity": "legendary", "variants": ALL_VARIANTS},
    {"id": "ESD_ZeroPoint", "name": "Zero Point Sprite", "era": "C7", "type": "companion", "rarity": "mythic", "variants": ALL_VARIANTS},
    {"id": "ESD_JohnWick", "name": "John Wick Sprite", "era": "C7", "type": "companion", "rarity": "mythic", "variants": ALL_VARIANTS},
    {"id": "ESD_Ironmouse", "name": "Ironmouse Sprite", "era": "C7", "type": "companion", "rarity": "mythic", "variants": ALL_VARIANTS},
    {"id": "ESD_Overshield", "name": "Overshield Sprite", "era": "C7S4", "type": "companion", "rarity": "epic", "variants": ALL_VARIANTS},
    {"id": "ESD_StormScout", "name": "Storm Scout Sprite", "era": "C7S4", "type": "companion", "rarity": "epic", "variants": ALL_VARIANTS},
    {"id": "ESD_Onigiri", "name": "Onigiri Sprite", "era": "C7S4", "type": "companion", "rarity": "rare", "variants": ALL_VARIANTS},
    {"id": "ESD_XRay", "name": "X-Ray Sprite", "era": "C7S4", "type": "companion", "rarity": "legendary", "variants": ALL_VARIANTS},
    {"id": "ESD_MegaMan", "name": "Mega Man Sprite", "era": "C7S4", "type": "companion", "rarity": "mythic", "variants": ALL_VARIANTS},
    {"id": "ESD_Sonic", "name": "Sonic Sprite", "era": "C7S4", "type": "companion", "rarity": "mythic", "variants": ALL_VARIANTS},
    {"id": "ESD_Tails", "name": "Tails Sprite", "era": "C7S4", "type": "companion", "rarity": "epic", "variants": ALL_VARIANTS},
    {"id": "ESD_Shadow", "name": "Shadow Sprite", "era": "C7S4", "type": "companion", "rarity": "mythic", "variants": ALL_VARIANTS},
    {"id": "ESD_Klombo", "name": "Klombo Sprite", "era": "C7S4", "type": "companion", "rarity": "legendary", "variants": ALL_VARIANTS},
    {"id": "ESD_MiniMiku", "name": "Mini Miku Sprite", "era": "C7S5", "type": "companion", "rarity": "mythic", "variants": ALL_VARIANTS},
]


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def fetch_remote_sprites() -> list[dict]:
    urls = [
        u.strip()
        for u in [os.getenv("SPRITE_API_URL", ""), os.getenv("FORTNITE_API_URL", "")]
        if u.strip()
    ]
    results: list[dict] = []
    for api_url in urls:
        try:
            headers = {"User-Agent": "Project-RV1-SpriteSync/1.0"}
            header_name = os.getenv("SPRITE_API_HEADER_NAME", "").strip()
            header_value = os.getenv("SPRITE_API_HEADER_VALUE", "").strip()
            if header_name and header_value:
                headers[header_name] = header_value
            req = urllib.request.Request(api_url, headers=headers)
            with urllib.request.urlopen(req, timeout=10) as resp:
                payload = json.loads(resp.read().decode("utf-8"))
                items = payload.get("data", payload) if isinstance(payload, dict) else payload
                if isinstance(items, list):
                    results.extend(items)
        except Exception as exc:
            print(
                f"[warn] Remote Sprite API ({api_url}) unavailable ({exc}); using cached/built-in catalog.",
                file=sys.stderr,
            )
    return results


def sign_manifest(files_map: dict[str, str], timestamp: str, secret: str) -> str:
    canonical = json.dumps(
        {"timestamp": timestamp, "files": files_map},
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8")
    return hmac.new(secret.encode("utf-8"), canonical, hashlib.sha256).hexdigest()


def build_and_sign(secret: str) -> None:
    SPRITES_DIR.mkdir(parents=True, exist_ok=True)
    ICONS_DIR.mkdir(parents=True, exist_ok=True)

    merged: dict[str, dict] = {item["id"]: item for item in BUILTIN_SPRITES}
    for remote in fetch_remote_sprites():
        sid = remote.get("id") or remote.get("templateId")
        if sid and ("Sprite" in sid or sid.startswith(("ESD_", "WID_Sprite"))):
            merged[sid] = {**merged.get(sid, {}), **remote, "id": sid}

    catalog = {"version": 1, "sprites": list(merged.values())}
    CATALOG_PATH.write_text(json.dumps(catalog, indent=2), encoding="utf-8")

    palette = {
        "rare": "#29B6F6",
        "epic": "#AB47BC",
        "legendary": "#FFA726",
        "mythic": "#FFEE58",
    }
    for sprite in catalog["sprites"]:
        svg_path = ICONS_DIR / f"{sprite['id']}.svg"
        if not svg_path.exists():
            color = palette.get(sprite.get("rarity", "rare"), "#29B6F6")
            name = str(sprite.get("name", sprite["id"]))[:14]
            svg_path.write_text(
                f'<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128">'
                f'<rect width="128" height="128" rx="24" fill="#0F172A" stroke="{color}" stroke-width="6"/>'
                f'<circle cx="64" cy="56" r="26" fill="{color}"/>'
                f'<text x="64" y="108" font-family="sans-serif" font-size="12" fill="#F8FAFC" text-anchor="middle">{name}</text>'
                f"</svg>",
                encoding="utf-8",
            )

    files_map: dict[str, str] = {}
    for p in sorted(SPRITES_DIR.rglob("*")):
        if p.is_file() and p.name != MANIFEST_PATH.name:
            rel = p.relative_to(SPRITES_DIR).as_posix()
            files_map[rel] = sha256_file(p)

    ts = datetime.now(timezone.utc).isoformat()
    manifest = {
        "algorithm": "HMAC-SHA256",
        "timestamp": ts,
        "catalog_count": len(catalog["sprites"]),
        "files": files_map,
        "signature": sign_manifest(files_map, ts, secret),
    }
    MANIFEST_PATH.write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(
        f"[ok] Signed {len(files_map)} sprite files ({len(catalog['sprites'])} catalog entries) -> {MANIFEST_PATH}"
    )


def verify_manifest(secret: str) -> bool:
    if not MANIFEST_PATH.exists():
        print("[fail] manifest.sha256.json missing", file=sys.stderr)
        return False
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    expected_sig = sign_manifest(manifest["files"], manifest["timestamp"], secret)
    if not hmac.compare_digest(expected_sig, manifest.get("signature", "")):
        print("[fail] Manifest signature mismatch!", file=sys.stderr)
        return False
    for rel, expected_hash in manifest["files"].items():
        target = SPRITES_DIR / rel
        if not target.exists() or sha256_file(target) != expected_hash:
            print(f"[fail] File hash mismatch: {rel}", file=sys.stderr)
            return False
    print(f"[ok] Verified {len(manifest['files'])} signed sprite assets.")
    return True


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--verify", action="store_true")
    args = parser.parse_args()
    signing_key = os.getenv("SPRITE_MANIFEST_KEY", "project-r-dev-sprite-signing-key")
    if args.verify:
        sys.exit(0 if verify_manifest(signing_key) else 1)
    build_and_sign(signing_key)
