#!/usr/bin/env bash
# Installs (or updates) the Vibe Proxy menu bar app from the latest release:
#
#   curl -fsSL https://raw.githubusercontent.com/vkpdeveloper/vibe-proxy/main/menubar/install.sh | bash
set -euo pipefail

REPO=vkpdeveloper/vibe-proxy
DEST="/Applications/Vibe Proxy.app"

if [ "$(uname -s)" != Darwin ]; then
  echo "Vibe Proxy's menu bar app runs on macOS only." >&2
  exit 1
fi

url=$(curl -fsSL "https://api.github.com/repos/$REPO/releases?per_page=50" \
  | grep -o '"browser_download_url": *"[^"]*/VibeProxy-[^"]*\.dmg"' \
  | head -1 | sed 's/.*"\(https[^"]*\)"/\1/')
if [ -z "$url" ]; then
  echo "Couldn't find a Vibe Proxy release on github.com/$REPO." >&2
  exit 1
fi

tmp=$(mktemp -d)
cleanup() {
  hdiutil detach "$tmp/mnt" -quiet 2>/dev/null || true
  rm -rf "$tmp"
}
trap cleanup EXIT

echo "Downloading ${url##*/}"
curl -fL --progress-bar "$url" -o "$tmp/VibeProxy.dmg"
hdiutil attach "$tmp/VibeProxy.dmg" -nobrowse -quiet -mountpoint "$tmp/mnt"

# Replace a running copy.
pkill -x vibe-bar 2>/dev/null || true
rm -rf "$DEST"
ditto "$tmp/mnt/Vibe Proxy.app" "$DEST"
xattr -dr com.apple.quarantine "$DEST" 2>/dev/null || true

open "$DEST"
echo "Installed to $DEST. Vibe Proxy is in your menu bar."
