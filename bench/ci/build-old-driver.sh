#!/usr/bin/env bash
# Builds the whole-clip bench driver that the streaming one replaced, beside it, so
# bench/ci/driver_identity.py can show their streams are equal and measure both overheads.
# OLD: the commit whose bench/drivers/avocet/src/main.rs is that whole-clip driver for this tree's
# encoder API (main at 2dc1f54; a branch that changes the API names its own last whole-clip driver).
set -euo pipefail
OLD=2dc1f54bb51b32af5de5b32ab77ec83cb20733ba
git fetch -q --depth 1 origin "$OLD"
mkdir -p bench/drivers/avocet-old/src
cp bench/drivers/avocet/Cargo.toml bench/drivers/avocet/Cargo.lock bench/drivers/avocet-old/
git show "$OLD:bench/drivers/avocet/src/main.rs" > bench/drivers/avocet-old/src/main.rs
cargo build --release --locked --manifest-path bench/drivers/avocet-old/Cargo.toml
