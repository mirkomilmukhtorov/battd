#!/usr/bin/env bash
set -euo pipefail

PLIST_DST="/Library/LaunchDaemons/com.mirko.battd.plist"

if [[ "$(id -u)" -ne 0 ]]; then
  echo "Run with sudo: sudo $0" >&2
  exit 1
fi

# Bootout sends SIGTERM, triggering battd's failsafe SMC reset (re-enables normal charging & LED).
launchctl bootout system/com.mirko.battd 2>/dev/null || true
pkill -x Battery 2>/dev/null || true
rm -rf /Applications/Battery.app
rm -f "$PLIST_DST" /usr/local/bin/battd /usr/local/bin/batt /usr/local/bin/batt-toggle /var/run/battd.sock

echo "Uninstalled battd and restored default macOS charging control."
echo "Config kept at /Library/Application Support/battd/config.conf (remove manually if desired)."
