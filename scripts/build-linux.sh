#!/usr/bin/env bash
# Build AutoSync for Linux and install it for the current user (~/.local).
# Usage: scripts/build-linux.sh [--no-install]
set -euo pipefail
cd "$(dirname "$0")/.."

(cd ui && bun install --frozen-lockfile && bun run build)
(cd src-tauri && CARGO_TARGET_DIR=../target bunx @tauri-apps/cli@2 build --no-bundle --config '{"build":{"beforeBuildCommand":""}}')

BIN=target/release/autosync-app
echo "Built $BIN ($(du -h "$BIN" | cut -f1))"
[ "${1:-}" = "--no-install" ] && exit 0

mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/128x128/apps
# Replace a running copy safely.
install -m 755 "$BIN" ~/.local/bin/autosync.new && mv -f ~/.local/bin/autosync.new ~/.local/bin/autosync
install -m 644 src-tauri/icons/128x128.png ~/.local/share/icons/hicolor/128x128/apps/autosync.png
cat > ~/.local/share/applications/autosync.desktop <<DESK
[Desktop Entry]
Type=Application
Name=AutoSync
Comment=Đồng bộ clipboard và gửi file giữa các máy
Exec=$HOME/.local/bin/autosync
Icon=autosync
Categories=Utility;Network;
StartupWMClass=autosync-app
DESK
echo "Installed: ~/.local/bin/autosync (menu: AutoSync)"
