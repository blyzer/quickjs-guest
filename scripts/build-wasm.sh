#!/bin/sh
# Build the wasm32 module. Callers such as omp-fabric load the artifact.
# They do not compile this crate.
set -eu
cd "$(dirname "$0")/.."
cargo build --target wasm32-unknown-unknown --release
cp target/wasm32-unknown-unknown/release/fabric_guest.wasm fabric-guest.wasm
echo "wrote $(pwd)/fabric-guest.wasm"
