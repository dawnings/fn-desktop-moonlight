#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ ${1:-x86_64/generic} == x86_64/generic ]] || exit 2
D=${FN_DESKTOP_REPO:-"$PWD/../飞牛桌面"}
name=$(sed -n 's/^appname=fn-desktop-//p' fnos/manifest)
out="$PWD/dist/x86_64/generic"
mkdir -p "$out"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
cargo build --locked --release --target x86_64-unknown-linux-musl
cp "target/x86_64-unknown-linux-musl/release/fn-desktop-$name" "$out/provider"
export ZIG_GLOBAL_CACHE_DIR="$D/dist/zig-cache" PATH="$D/dist/zig/ziglang:$PATH"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$D/scripts/zig-gnu"
export TARGET_CC="$D/scripts/zig-gnu" TARGET_AR="$D/scripts/zig-ar"
export CARGO_TARGET_DIR=${FN_UI_TARGET:-"$PWD/dist/slint-target"}
cargo build --locked --manifest-path ui/Cargo.toml --release --target x86_64-unknown-linux-gnu -j 7
cp "$CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/$name-ui" "$out/surface"
