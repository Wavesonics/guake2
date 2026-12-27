#!/usr/bin/env bash
# Builds the release tarball into dist/.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name=guake2-$version-$(uname -m)-linux

cargo build --release --locked

rm -rf dist
mkdir -p "dist/$name"
install -m755 "${CARGO_TARGET_DIR:-target}/release/guake2" "dist/$name/guake2"
cp -r data install.sh README.md COPYING "dist/$name/"
tar -C dist -czf "dist/$name.tar.gz" "$name"

echo "dist/$name.tar.gz"
if [[ -n ${GITHUB_OUTPUT:-} ]]; then
    echo "tarball=dist/$name.tar.gz" >>"$GITHUB_OUTPUT"
fi
