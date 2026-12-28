#!/bin/sh
# Build the second wasm module: the same qg_* interface as fabric-guest.wasm on the Rust engine in engine/. It is not
# shipped yet. Arguments go to cargo.
set -eu
cd "$(dirname "$0")/../engine/guest"
cargo build --locked --target wasm32-unknown-unknown --release "$@"
cd ../..
cp engine/guest/target/wasm32-unknown-unknown/release/fabric_engine_guest.wasm fabric-engine-guest.wasm
echo "wrote $(pwd)/fabric-engine-guest.wasm: $(wc -c < fabric-engine-guest.wasm) bytes, $(gzip -9 -c fabric-engine-guest.wasm | wc -c) with gzip"
