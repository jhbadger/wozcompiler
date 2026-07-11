#!/usr/bin/env bash
# Builds a .woz program into a bootable DOS 3.3 disk image, using this
# project's own toolchain end to end: wozc -> asm6502 -> dskbuild. No
# ca65/ld65 dependency.
#
# Usage: ./build.sh examples/bouncing_ball.woz [--autoboot]

set -euo pipefail

if [ $# -lt 1 ]; then
    echo "usage: $0 <program.woz> [--autoboot]" >&2
    exit 1
fi

SRC="$1"
AUTOBOOT="${2:-}"
NAME="$(basename "$SRC" .woz)"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BUILD_DIR="$ROOT/build"
mkdir -p "$BUILD_DIR"

CODE_ORG=0x6000
BSS_ORG=0x8000

echo "==> compiling $SRC"
cargo run --release -q --bin wozc -- "$SRC" -o "$BUILD_DIR/$NAME.s"

echo "==> assembling (asm6502, no ca65/ld65)"
cargo run --release -q --bin asm6502 -- \
    "$BUILD_DIR/$NAME.s" \
    "$ROOT/runtime/lores.s" \
    "$ROOT/runtime/hires.s" \
    "$ROOT/runtime/sound.s" \
    -o "$BUILD_DIR/$NAME.bin" \
    --code-org "$CODE_ORG" --bss-org "$BSS_ORG"

echo "==> packaging disk image"
DSKBUILD_ARGS=()
if [ "$AUTOBOOT" = "--autoboot" ]; then
    DSKBUILD_ARGS+=(--autoboot)
fi
cargo run --release -q --bin dskbuild -- \
    "${DSKBUILD_ARGS[@]}" \
    "$ROOT/dskbuild/templates/blank_dos33.dsk" \
    "$BUILD_DIR/$NAME.dsk" \
    "$BUILD_DIR/$NAME.bin" \
    6000

echo "==> done: $BUILD_DIR/$NAME.dsk"
