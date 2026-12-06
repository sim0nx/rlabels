#!/bin/sh
# Builds the release binary and packs it with the udev rule and install script:
#   packaging/linux/dist.sh            -> dist/rlabels-<version>-<arch>-linux.tar.gz
set -eu

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
ARCH="$(uname -m)"
NAME="rlabels-$VERSION-$ARCH-linux"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
OUT="$ROOT/dist"

cargo build --release --locked -p rlabels

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
mkdir "$STAGE/$NAME"
cp "$TARGET_DIR/release/rlabels" "$STAGE/$NAME/"
cp packaging/linux/60-rlabels-ptouch.rules packaging/linux/install.sh LICENSE README.md "$STAGE/$NAME/"
chmod 0755 "$STAGE/$NAME/install.sh"

mkdir -p "$OUT"
tar -C "$STAGE" -czf "$OUT/$NAME.tar.gz" "$NAME"
echo "$OUT/$NAME.tar.gz"
