#!/bin/sh
# Everything that must hold before an engine change merges.
#
#   engine/tools/check.sh                 unit tests, determinism, differential corpus
#   TEST262=/path/to/test262 engine/tools/check.sh   ... and the test262 ratchet
#
# Needs ../fabric-guest.wasm (scripts/build-wasm.sh) as the oracle, and Node.
set -eu
cd "$(dirname "$0")/.."

echo "== unit and integration tests"
cargo test --quiet
echo "== the register-machine spike agrees with the stack machine (separate target directory)"
CARGO_TARGET_DIR=target-spike-test cargo test --release --quiet --features spike --test reg_diff
echo "== release binaries"
cargo build --release --quiet
( cd probe && cargo build --release --quiet --target wasm32-unknown-unknown )
echo "== native and wasm32 agree"
node tools/determinism.mjs
echo "== fuel and peak memory of the benchmark programs equal the committed baselines"
node tools/baseline-check.mjs
echo "== differential corpus and operator matrix against QuickJS"
node tools/diff.mjs --matrix
echo "== modules against Node"
node --experimental-vm-modules tools/diff-modules.mjs
if [ -n "${TEST262:-}" ]; then
  echo "== test262 ratchet (no test that passed may stop passing)"
  ./target/release/t262 --baseline baselines/test262-passing.tsv "$TEST262"
  echo "== test262 parse-only ratchet (the syntax layer)"
  ./target/release/t262 --parse-only --baseline baselines/test262-parse-passing.tsv "$TEST262"
else
  echo "== test262 skipped (set TEST262 to a checkout to run it)"
fi
echo "all checks passed"
