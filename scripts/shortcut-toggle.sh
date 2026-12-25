#!/usr/bin/env bash
set -euo pipefail

# Flips between normal 80% cap and Top-Up 100%, then pops a macOS notification
# with current charge %, max capacity, live watts, and mode.
# Bind this in macOS Shortcuts ("Run Shell Script" -> /usr/local/bin/batt-toggle).

BATT_BIN="${BATT_BIN:-/usr/local/bin/batt}"
if [[ ! -x "$BATT_BIN" ]]; then
  BATT_BIN="$(cd "$(dirname "$0")/.." && pwd)/target/release/batt"
fi

"$BATT_BIN" toggle >/dev/null
SUMMARY="$("$BATT_BIN" status --compact)"

osascript -e "display notification \"${SUMMARY}\" with title \"Battery Manager\""
echo "$SUMMARY"
