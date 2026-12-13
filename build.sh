#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
mkdir -p "$SCRIPT_DIR/bin"

cargo build --locked --release --manifest-path "$SCRIPT_DIR/rust/Cargo.toml"
install -m 755 \
  "$SCRIPT_DIR/rust/target/release/omarchy-kids-spelling-bee-backend" \
  "$SCRIPT_DIR/bin/omarchy-kids-spelling-bee-backend"

echo "Built $SCRIPT_DIR/bin/omarchy-kids-spelling-bee-backend"
