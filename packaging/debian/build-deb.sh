#!/bin/sh
# Builds the .deb with cargo-deb:
#   packaging/debian/build-deb.sh      -> dist/rlabels_<version>-<revision>_<arch>.deb
# Needs cargo-deb, cargo-about and python3. Generates the man page, the copyright file (with the
# licences of every linked crate) and the Debian changelog into dist/deb-assets/ first.
set -eu

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
ASSETS="$ROOT/dist/deb-assets"

cargo build --release --locked -p rlabels

rm -rf "$ASSETS"
mkdir -p "$ASSETS"
"$TARGET_DIR/release/rlabels" man | gzip -9n > "$ASSETS/rlabels.1.gz"
cargo about generate --locked --format json -c packaging/debian/about.toml -m crates/rlabels/Cargo.toml -o "$ASSETS/licenses.json"
python3 packaging/debian/assets.py "$ASSETS/licenses.json" "$ASSETS"

mkdir -p dist
cargo deb -p rlabels --no-build --locked -o dist/
