#!/bin/bash
# Namako attest suite runner (nydus repo rig, Trevor contract trevor-home outbox/repo-rig.md @683a190).
# Lowell invokes exactly `./attest-run.sh` at the image WORKDIR (/namako).
# Its verdict is the exit status: fmt, strict clippy and the whole workspace test run, unpiped.
# nydus-attest-min-test-count: 209
set -eu
export CARGO_NET_OFFLINE=true
cd "$(dirname "$0")"
cargo fmt --all -- --check
cargo clippy --offline --locked --workspace --all-targets -- -D warnings
cargo test --offline --locked --workspace --no-fail-fast
echo "ATTEST SUITE GREEN"
