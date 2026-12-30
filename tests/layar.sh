#!/bin/sh
# Uji layar lengkap memakai toko tiruan. Gambar tiap layar disimpan di folder pada argumen pertama.
cd "$(dirname "$0")/.." || exit 1
out=${1:-$(mktemp -d)}
mkdir -p "$out"
home=$(mktemp -d)
python3 tests/toko_tiruan.py >"$home/toko.log" 2>&1 &
shop=$!
trap 'kill $shop; rm -rf "$home"' EXIT
sleep 1
SYNAPTIC_HOME="$home" SYNAPTIC_SHOTS="$out" SYNAPTIC_TEST_SHOP=http://127.0.0.1:8099 cargo test login_sampai -- --ignored
