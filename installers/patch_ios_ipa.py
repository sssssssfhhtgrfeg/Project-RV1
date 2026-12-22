#!/usr/bin/env python3
"""Patch a decrypted Fortnite Chapter 1 Season 3 (v3.5) iOS .ipa for Project R.

Usage:
    python3 patch_ios_ipa.py Fortnite-3.5-decrypted.ipa ProjectR-3.5.ipa

What it does:
  * Checks that Payload/FortniteClient.app/FortniteClient exists.
  * Reads Payload/FortniteClient.app/ue4commandline.txt.
  * Appends the Project R / offline launch flags if they are missing
    (-skippatchcheck, -epicapp=Fortnite, -epicenv=Prod, -epicportal, ...).
  * Writes a new .ipa archive with the other files unchanged.

The input .ipa MUST already be decrypted (FairPlay DRM removed). This script
cannot decrypt App Store binaries. The output is unsigned; sign it with your
own certificate (Sideloadly, AltStore, SideStore, Xcode, eSign, etc.).
"""

from __future__ import annotations

import sys
import zipfile

CMDLINE_PATH = "Payload/FortniteClient.app/ue4commandline.txt"
BINARY_PATH = "Payload/FortniteClient.app/FortniteClient"
REQUIRED_FLAGS = [
    "-epicapp=Fortnite",
    "-epicenv=Prod",
    "-epicportal",
    "-skippatchcheck",
    "-nossl",
    "-NOSSLPINNING",
]
DEFAULT_UPROJECT = "../../../FortniteGame/FortniteGame.uproject"


def patch_commandline(raw: str, version: str) -> str:
    text = raw.strip()
    if not text:
        text = DEFAULT_UPROJECT
    tokens = text.split()
    for flag in REQUIRED_FLAGS:
        if not any(tok.lower() == flag.lower() for tok in tokens):
            tokens.append(flag)
        elif flag == "-skippatchcheck":
            # Keep Epic's casing if the flag already exists in any form.
            pass
    version_flag = f"-projectr-version={version}"
    if not any(tok.lower().startswith("-projectr-version=") for tok in tokens):
        tokens.append(version_flag)
    return " ".join(tokens) + "\n"


def main(argv: list[str]) -> int:
    if len(argv) not in (3, 4):
        print(__doc__.strip())
        return 2
    src, dst = argv[1], argv[2]
    version = argv[3] if len(argv) == 4 else "3.5"

    try:
        with zipfile.ZipFile(src, "r") as zin:
            names = set(zin.namelist())
            if BINARY_PATH not in names:
                print(
                    "ERROR: Missing Payload/FortniteClient.app/FortniteClient. "
                    "Use a Chapter 1 Season 3 iOS .ipa archive.",
                    file=sys.stderr,
                )
                return 1
            if CMDLINE_PATH not in names:
                print(
                    f"ERROR: Missing {CMDLINE_PATH}. Use a full Fortnite iOS .ipa archive.",
                    file=sys.stderr,
                )
                return 1
            original = zin.read(CMDLINE_PATH).decode("utf-8", errors="replace")
            patched = patch_commandline(original, version)
            print("Original ue4commandline.txt:")
            print("  " + original.strip())
            print("Patched ue4commandline.txt:")
            print("  " + patched.strip())

            with zipfile.ZipFile(dst, "w", compression=zipfile.ZIP_DEFLATED) as zout:
                for item in zin.infolist():
                    data = zin.read(item.filename)
                    if item.filename == CMDLINE_PATH:
                        data = patched.encode("utf-8")
                    zout.writestr(item, data)
    except (OSError, zipfile.BadZipFile) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    print(f"\nWrote {dst}.")
    print("Sign it with your own certificate before installing on the device.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
