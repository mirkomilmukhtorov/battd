#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
PLIST_SRC="$ROOT_DIR/launchd/com.mirko.battd.plist"
PLIST_DST="/Library/LaunchDaemons/com.mirko.battd.plist"
BIN_DIR="/usr/local/bin"

if [[ "$(id -u)" -ne 0 ]]; then
  echo "Run with sudo: sudo $0" >&2
  exit 1
fi

if pgrep -ix "AlDente" >/dev/null 2>&1 || pgrep -f "aldente.*helper" >/dev/null 2>&1; then
  echo "WARNING: AlDente (or its helper) is still running."
  echo "Quit AlDente and disable its Launch at Login / helper before running battd so two daemons don't fight over AppleSMC."
  read -r -p "Continue anyway? [y/N] " reply
  [[ "$reply" =~ ^[Yy]$ ]] || exit 1
fi

if [[ ! -x "$ROOT_DIR/target/release/battd" || ! -x "$ROOT_DIR/target/release/batt" ]]; then
  echo "Release binaries missing. Build first (without sudo): cargo build --release" >&2
  exit 1
fi

mkdir -p "$BIN_DIR" "/Library/Application Support/battd"

launchctl bootout system/com.mirko.battd 2>/dev/null || true

install -m 0755 -o root -g wheel "$ROOT_DIR/target/release/battd" "$BIN_DIR/battd"
install -m 0755 -o root -g wheel "$ROOT_DIR/target/release/batt" "$BIN_DIR/batt"
install -m 0755 -o root -g wheel "$ROOT_DIR/scripts/shortcut-toggle.sh" "$BIN_DIR/batt-toggle"
install -m 0644 -o root -g wheel "$PLIST_SRC" "$PLIST_DST"

if [[ -d "$ROOT_DIR/macos-hud/build/Battery.app" ]]; then
  rm -rf "/Applications/Battery.app"
  cp -R "$ROOT_DIR/macos-hud/build/Battery.app" "/Applications/Battery.app"
  # Keep Battery.app owned by the invoking user so future UI rebuilds never need sudo.
  OWNER="${SUDO_USER:-$USER}"
  chown -R "$OWNER:staff" "/Applications/Battery.app"
  echo "Installed /Applications/Battery.app (owned by $OWNER — UI rebuilds need no sudo)."
fi

launchctl bootstrap system "$PLIST_DST"
launchctl enable system/com.mirko.battd

echo "Installed and started com.mirko.battd."
echo "Try: batt status   (or open Battery.app via Spotlight)"
