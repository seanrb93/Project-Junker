#!/bin/bash
# Checks one translated file in a private copy of the crate, where the other sub_* files are the empty stubs.
# usage: agent_check.sh <file stem, e.g. sub_a>
set -e
stem="$1"
root="$(cd "$(dirname "$0")/.." && pwd)"
dir="$root/work/check_$stem"
mkdir -p "$dir/src"
rm -rf "$dir/src"
cp -r "$root/snatcher-rs/src" "$dir/src"
for f in "$dir"/src/game/sub_?.rs; do
    if [ "$(basename "$f" .rs)" != "$stem" ]; then
        cp "$root/tools/sub_stub.rs" "$f"
    fi
done
cat > "$dir/Cargo.toml" <<EOF
[package]
name = "snatcher"
version = "0.1.0"
edition = "2024"

[lib]
path = "src/lib.rs"

[workspace]
EOF
cd "$dir"
cargo check --lib --message-format short 2>&1 | grep -E "$stem|^error: could not|Finished" || true
