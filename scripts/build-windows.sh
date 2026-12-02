#!/usr/bin/env bash
# Cross-compile AutoSync.exe for Windows (x64) on Linux with cargo-xwin.
# No installer: Linux has no makensis. Windows asks to allow the app through
# the firewall on first start.
# Needs: rustup target x86_64-pc-windows-msvc, cargo install cargo-xwin, clang/lld.
# Usage: scripts/build-windows.sh [OUT.exe]   (default dist/AutoSync-windows-x64.exe)
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="${1:-dist/AutoSync-windows-x64.exe}"
export PATH="$PATH:$HOME/.cargo/bin"
command -v cargo-xwin >/dev/null || { echo "Missing cargo-xwin: cargo install --locked cargo-xwin" >&2; exit 1; }

(cd ui && bun install --frozen-lockfile)
(cd src-tauri && bunx @tauri-apps/cli@2 build --runner cargo-xwin --target x86_64-pc-windows-msvc --no-bundle)
mkdir -p "$(dirname "$OUT")"
cp src-tauri/target/x86_64-pc-windows-msvc/release/autosync-app.exe "$OUT"
echo "Built $OUT ($(du -h "$OUT" | cut -f1))"
