#!/usr/bin/env python3
"""Patch a Fortnite Android .apk with Project R offline launch flags.

Usage:
    python3 patch_android_apk.py Fortnite-android.apk ProjectR-Fortnite.apk [build_version]

What it does:
  * Checks that the input is an APK (AndroidManifest.xml is present).
  * Reads assets/UE4CommandLine.txt inside the APK. Unreal Engine 4 for Android
    reads launch flags from this asset.
  * Appends the Project R / offline flags if they are missing
    (-skippatchcheck, -epicapp=Fortnite, -epicenv=Prod, -epicportal, ...).
  * Writes a new .apk with the other files unchanged and old signatures removed.

The output is unsigned. Align and sign it with your own key before installing:
    zipalign -f 4 ProjectR-Fortnite.apk ProjectR-Fortnite-aligned.apk
    apksigner sign --ks my-key.jks --out ProjectR-Fortnite-signed.apk ProjectR-Fortnite-aligned.apk
Uninstall any old Fortnite app first (the signing key changes).
"""

from __future__ import annotations

import sys
import zipfile

CMDLINE_PATH = "assets/UE4CommandLine.txt"
MANIFEST_PATH = "AndroidManifest.xml"
REQUIRED_FLAGS = [
    "-epicapp=Fortnite",
    "-epicenv=Prod",
    "-epicportal",
    "-skippatchcheck",
    "-nossl",
    "-NOSSLPINNING",
]
DEFAULT_UPROJECT = "../../../FortniteGame/FortniteGame.uproject"


def patch_commandline(raw: str, version: str | None) -> str:
    text = raw.strip()
    if not text:
        text = DEFAULT_UPROJECT
    tokens = text.split()
    existing = {tok.lower() for tok in tokens}
    for flag in REQUIRED_FLAGS:
        if flag.lower() not in existing:
            tokens.append(flag)
        existing.add(flag.lower())
    if version and not any(tok.lower().startswith("-projectr-version=") for tok in tokens):
        tokens.append(f"-projectr-version={version}")
    return " ".join(tokens) + "\n"


def is_signature_entry(name: str) -> bool:
    if not name.startswith("META-INF/"):
        return False
    upper = name.upper()
    return upper == "META-INF/MANIFEST.MF" or upper.endswith((".SF", ".RSA", ".DSA", ".EC"))


def main(argv: list[str]) -> int:
    if len(argv) not in (3, 4):
        print(__doc__.strip())
        return 2
    src, dst = argv[1], argv[2]
    version = argv[3] if len(argv) == 4 else None

    try:
        with zipfile.ZipFile(src, "r") as zin:
            names = set(zin.namelist())
            if MANIFEST_PATH not in names:
                print(
                    "ERROR: Missing AndroidManifest.xml. Use a Fortnite Android .apk file.",
                    file=sys.stderr,
                )
                return 1
            if not any(name.endswith("/libUE4.so") for name in names):
                print(
                    "WARNING: No libUE4.so found in the APK. "
                    "This may not be an Unreal Engine 4 game.",
                    file=sys.stderr,
                )
            original = (
                zin.read(CMDLINE_PATH).decode("utf-8", errors="replace")
                if CMDLINE_PATH in names
                else ""
            )
            patched = patch_commandline(original, version)
            print("Patched assets/UE4CommandLine.txt:")
            print("  " + patched.strip())

            with zipfile.ZipFile(dst, "w", compression=zipfile.ZIP_DEFLATED) as zout:
                for item in zin.infolist():
                    if is_signature_entry(item.filename):
                        continue
                    data = zin.read(item.filename)
                    if item.filename == CMDLINE_PATH:
                        data = patched.encode("utf-8")
                    zout.writestr(item, data)
                if CMDLINE_PATH not in names:
                    zout.writestr(CMDLINE_PATH, patched.encode("utf-8"))
    except (OSError, zipfile.BadZipFile) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    print(f"\nWrote {dst} (unsigned).")
    print("Sign it with your own key before installing:")
    print("  zipalign -f 4 ProjectR-Fortnite.apk ProjectR-Fortnite-aligned.apk")
    print(
        "  apksigner sign --ks my-key.jks --out ProjectR-Fortnite-signed.apk "
        "ProjectR-Fortnite-aligned.apk"
    )
    print("Then uninstall the old Fortnite app and install the signed APK.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
