#!/bin/sh
# Uji layar komputer dan HP memakai toko tiruan. Gambar tiap layar disimpan di folder pada argumen pertama.
cd "$(dirname "$0")/.." || exit 1
out=${1:-$(mktemp -d)}
mkdir -p "$out"
home=$(mktemp -d)
pids=
trap 'kill $pids 2>/dev/null; rm -rf "$home"' EXIT
cargo test --no-run -p synaptic-code -p synaptic-android || exit 1
# uji <paket> <port>: tiap uji punya toko dan folder data sendiri, jadi bisa berjalan bersamaan.
uji() {
    mkdir -p "$home/$1"
    python3 tests/toko_tiruan.py "$2" >"$home/$1.toko" 2>&1 &
    pids="$pids $!"
    sleep 1
    SYNAPTIC_HOME="$home/$1" SYNAPTIC_SHOTS="$out" SYNAPTIC_TEST_SHOP="http://127.0.0.1:$2" perl -e 'alarm 150; exec @ARGV' cargo test -p "$1" login_sampai -- --ignored >"$home/$1.log" 2>&1
}
uji synaptic-code 8099 & a=$!
uji synaptic-android 8098 & b=$!
wait $a; ra=$?
wait $b; rb=$?
pkill -f 'tests/toko_tiruan.py 809[89]'
tail -n 15 "$home/synaptic-code.log" "$home/synaptic-android.log"
[ $ra = 0 ] && [ $rb = 0 ]
