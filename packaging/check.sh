#!/bin/sh
# Everything that must be right before a change is done: form, warnings, tests, and a Spanish text for each sentence.
set -e
cd "$(dirname "$0")/.."
ours="-p shiocore -p shiocore-filters -p shiocore-engine -p shiocore-screen -p shiocore-windows -p shiomi -p shiomi-look -p shiomi-setup"
cargo fmt $ours --check
cargo clippy $ours --all-targets -- -D warnings
cargo test $ours -q
python3 crates/look/words/sentences.py
