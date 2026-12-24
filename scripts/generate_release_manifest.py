#!/usr/bin/env python3
"""Build the launcher auto-update manifest (latest.json) for a GitHub release.

The manifest carries one launcher asset per desktop platform/architecture and
keeps legacy top-level version/url/sha256 fields for old launchers. Optional
full release bundles and installer files are listed under `bundles` so sites
and download helpers can discover every package.
"""

from __future__ import annotations

import argparse
import datetime as _dt
import hashlib
import json
import pathlib
import sys

PLATFORMS = [
    "windows-x64",
    "windows-arm64",
    "linux-x64",
    "linux-arm64",
    "macos-arm64",
    "macos-x64",
]

LAUNCHER_PATTERNS = {
    "windows-x64": ["ProjectR-Launcher-windows-x64.exe", "ProjectR-Launcher.exe"],
    "windows-arm64": ["ProjectR-Launcher-windows-arm64.exe"],
    "linux-x64": ["ProjectR-Launcher-linux-x64"],
    "linux-arm64": ["ProjectR-Launcher-linux-arm64"],
    "macos-arm64": ["ProjectR-Launcher-macos-arm64"],
    "macos-x64": ["ProjectR-Launcher-macos-x64"],
}

BUNDLE_PATTERNS = {
    "windows-x64": ["ProjectR-Windows-PC-Handheld.zip", "ProjectR-v1.0-win64.zip"],
    "windows-arm64": ["ProjectR-Windows-ARM64.zip"],
    "linux-x64": ["ProjectR-Linux-SteamDeck.tar.gz"],
    "linux-arm64": ["ProjectR-Linux-ARM64.tar.gz"],
    "macos-arm64": ["ProjectR-Mac-AppleSilicon.zip"],
    "macos-x64": ["ProjectR-Mac-Intel.zip"],
}


def sha256_file(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def index_assets(root: pathlib.Path) -> dict[str, pathlib.Path]:
    found: dict[str, pathlib.Path] = {}
    if not root.is_dir():
        return found
    for path in sorted(root.rglob("*")):
        if path.is_file() and path.name not in found:
            found[path.name] = path
    return found


def pick(files: dict[str, pathlib.Path], patterns: list[str]) -> pathlib.Path | None:
    for name in patterns:
        if name in files:
            return files[name]
    return None


def asset_entry(path: pathlib.Path, url: str) -> dict[str, object]:
    return {
        "url": url,
        "sha256": sha256_file(path),
        "fileName": path.name,
        "size": path.stat().st_size,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True, help="Release version, with or without leading v")
    parser.add_argument("--tag", required=True, help="GitHub release tag used in asset URLs")
    parser.add_argument("--repo", required=True, help="GitHub repository owner/name")
    parser.add_argument("--notes-file", default="")
    parser.add_argument("--assets-dir", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--published-at", default="")
    args = parser.parse_args()

    version = args.version.strip().lstrip("vV")
    if not version:
        print("error: version is empty", file=sys.stderr)
        return 2
    tag = args.tag.strip()
    repo = args.repo.strip().strip("/")
    if not tag or not repo:
        print("error: --tag and --repo are required", file=sys.stderr)
        return 2

    root = pathlib.Path(args.assets_dir)
    files = index_assets(root)
    base = f"https://github.com/{repo}/releases/download/{tag}"

    platforms: dict[str, dict[str, object]] = {}
    for platform in PLATFORMS:
        launcher = pick(files, LAUNCHER_PATTERNS[platform])
        if launcher is not None:
            platforms[platform] = asset_entry(launcher, f"{base}/{launcher.name}")

    bundles: dict[str, dict[str, object]] = {}
    for platform in PLATFORMS:
        bundle = pick(files, BUNDLE_PATTERNS[platform])
        if bundle is not None:
            bundles[platform] = asset_entry(bundle, f"{base}/{bundle.name}")

    if not platforms:
        print("error: no launcher binaries found in assets directory", file=sys.stderr)
        return 1

    top_platform = "windows-x64" if "windows-x64" in platforms else sorted(platforms)[0]
    top = platforms[top_platform]
    notes = ""
    if args.notes_file:
        notes_path = pathlib.Path(args.notes_file)
        if notes_path.is_file():
            notes = notes_path.read_text(encoding="utf-8", errors="replace").strip()
    notes = notes[:8000]
    published_at = args.published_at.strip() or _dt.datetime.now(_dt.timezone.utc).replace(
        microsecond=0
    ).isoformat().replace("+00:00", "Z")

    manifest: dict[str, object] = {
        "version": version,
        "notes": notes,
        "channel": "stable",
        "publishedAt": published_at,
        "url": top["url"],
        "download_url": top["url"],
        "sha256": top["sha256"],
        "platforms": platforms,
        "bundles": bundles,
        "releaseTag": tag,
        "releaseUrl": f"https://github.com/{repo}/releases/tag/{tag}",
    }
    out = pathlib.Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(manifest, indent=2, sort_keys=False) + "\n", encoding="utf-8")
    print(
        f"wrote {out}: version={version} platforms={','.join(platforms)} "
        f"bundles={len(bundles)}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
