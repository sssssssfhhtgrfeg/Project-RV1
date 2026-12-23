#!/usr/bin/env bash
# Build the Project R URL redirector payload.
#
# Usage: build_payload.sh [output-dir]
#
# 1) If a PS4/PS5 homebrew toolchain is found (PS4_PAYLOAD_TOOLCHAIN,
#    PS5_PAYLOAD_TOOLCHAIN, orbis-clang, or prospero-clang), the payload is
#    compiled for the console and cannot be self-tested on this host.
# 2) Otherwise a host/reference ELF is compiled with gcc/cc, named
#    `url_redirector.elf`, and its built-in `--selftest` is run.
#
# The reference ELF is NOT a PS4/PS5 executable. It verifies the URL rewrite
# logic only. See INSTALL-PS4-PS5-JB.md.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SRC="$HERE/url_redirector.c"
OUT_DIR="${1:-$HERE}"
mkdir -p "$OUT_DIR"
OUT="$OUT_DIR/url_redirector.elf"

TOOLCHAIN="${PS4_PAYLOAD_TOOLCHAIN:-${PS5_PAYLOAD_TOOLCHAIN:-}}"

if [ -n "$TOOLCHAIN" ] && command -v "$TOOLCHAIN" >/dev/null 2>&1; then
    echo "[payload] Device build with \$PS4_PAYLOAD_TOOLCHAIN/$TOOLCHAIN"
    "$TOOLCHAIN" -O2 -o "$OUT" "$SRC"
    echo "[payload] Built console payload: $OUT (not host-executable; selftest skipped)"
    exit 0
fi

if command -v prospero-clang >/dev/null 2>&1; then
    echo "[payload] Device build with prospero-clang (PS5)"
    prospero-clang -O2 -o "$OUT" "$SRC"
    echo "[payload] Built console payload: $OUT (not host-executable; selftest skipped)"
    exit 0
fi

if command -v orbis-clang >/dev/null 2>&1; then
    echo "[payload] Device build with orbis-clang (PS4)"
    orbis-clang -O2 -o "$OUT" "$SRC"
    echo "[payload] Built console payload: $OUT (not host-executable; selftest skipped)"
    exit 0
fi

CC_BIN="${CC:-}"
if [ -z "$CC_BIN" ]; then
    if command -v gcc >/dev/null 2>&1; then
        CC_BIN="gcc"
    elif command -v cc >/dev/null 2>&1; then
        CC_BIN="cc"
    elif command -v clang >/dev/null 2>&1; then
        CC_BIN="clang"
    else
        echo "[payload] No C compiler found. Cannot build payload." >&2
        exit 1
    fi
fi

echo "[payload] No Orbis/Prospero toolchain found; building host/reference ELF with $CC_BIN"
"$CC_BIN" -O2 -Wall -Wextra -std=c11 -o "$OUT" "$SRC"
if [ ! -x "$OUT" ]; then
    echo "[payload] Compiler did not produce an executable: $OUT" >&2
    exit 1
fi
echo "[payload] Host/reference ELF written to: $OUT"
echo "[payload] NOTE: this is a host build for logic verification, not a PS4/PS5 payload."
"$OUT" --selftest
echo "[payload] selftest passed"
