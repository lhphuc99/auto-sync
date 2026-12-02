#!/usr/bin/env bash
# Build AutoSync.app on the Mac over SSH and install it in /Applications.
# The UI is built here (the Mac has no bun); the Mac needs Rust + cargo-tauri.
# Usage: scripts/build-macos.sh [user@host]   (default thawng@100.92.73.101)
set -euo pipefail
cd "$(dirname "$0")/.."
HOST="${1:-thawng@100.92.73.101}"
REMOTE='~/autosync-build'

(cd ui && bun install --frozen-lockfile && bun run build)
rsync -az --delete \
  --exclude target --exclude node_modules --exclude 'src-tauri/gen/android' --exclude .git --exclude dist-android \
  ./ "$HOST:autosync-build/"

ssh "$HOST" bash -s <<REMOTE_SCRIPT
set -euo pipefail
export PATH=\$HOME/.cargo/bin:/opt/homebrew/bin:\$PATH
cd $REMOTE/src-tauri
CARGO_TARGET_DIR=../target cargo tauri build --bundles app --config '{"build":{"beforeBuildCommand":""}}'
APP=../target/release/bundle/macos/AutoSync.app
osascript -e 'quit app "AutoSync"' 2>/dev/null || true
rm -rf /Applications/AutoSync.app
cp -R "\$APP" /Applications/
# Self-built, unsigned: clear the quarantine flag so Gatekeeper lets it open.
xattr -dr com.apple.quarantine /Applications/AutoSync.app 2>/dev/null || true
# Free disk space: keep only the final app.
rm -rf ../target/release/build ../target/release/deps ../target/release/incremental
echo "Installed /Applications/AutoSync.app"
open /Applications/AutoSync.app
REMOTE_SCRIPT
