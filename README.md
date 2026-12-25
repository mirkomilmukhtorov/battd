# battd

[![CI](https://github.com/mirkomilmukhtorov/battd/actions/workflows/ci.yml/badge.svg)](https://github.com/mirkomilmukhtorov/battd/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

Ultra-low-RAM Apple Silicon battery charge limiter, power telemetry, scheduler, and calibration daemon written in pure Rust with **zero external crate dependencies**, paired with an on-demand native macOS SwiftUI HUD (`Battery.app`) that uses **0 MB RAM** when closed.

## Why `battd`?

| Feature | **`battd`** | AlDente Free | AlDente Pro | `batt` (Go) | macOS Native (26.4+) |
|---|:---:|:---:|:---:|:---:|:---:|
| **24/7 Background RAM** | **~2.5 MB** | ~85 MB | ~85 MB | ~10–15 MB | Built-in |
| **Idle GUI RAM** | **0 MB** *(on-demand HUD)* | ~78 MB | ~78 MB | Optional GUI | 0 MB |
| **Price & License** | **Free (MIT)** | Free | Paid | Free (GPL-2) | Free |
| **Custom Limit (20–100%)** | Yes | Yes | Yes | Yes | 80–100% only |
| **Auto-Discharge & Force Discharge** | Yes | Manual only | Yes | Yes | No |
| **Clamshell Discharge Control** | Yes | No | Yes | Partial | No |
| **Sailing Mode (hysteresis band)** | Yes | No | Yes | Yes | Partial |
| **Heat Protection** | Yes | No | Yes | No | No |
| **Top Up to 100% (resets on unplug)** | Yes | No | Yes | CLI | Temporary |
| **5-Phase Calibration + Keep-Awake** | Yes | No | Yes | No | Auto only |
| **Low Power Mode + Auto-LPM** | Yes *(no sudo prompt)* | No | Yes | No | Manual |
| **Built-in Schedules** | Yes *(0 polling)* | No | Yes | No | No |
| **Top Energy Apps + 1-Click Quit** | Yes *(0 MB idle)* | No | Yes | No | Activity Monitor |
| **Live Watts + Health + ETA** | Yes | Basic | Yes | CLI | Basic |
| **MagSafe LED Control** | Yes | No | Yes | Yes | Auto |

## Architecture

- **Single-threaded Rust root daemon (`battd`, ~415 KB binary, ~2.5 MB footprint):**
  - Event-driven `CFRunLoop` listening to `IOPSNotification` (battery/charger changes), `IORegisterForSystemPower` (sleep/wake), `CFSocket` (Unix domain socket `/var/run/battd.sock`), and an adaptive `CFRunLoopTimer` (**0 timer wakeups on battery** when no schedules are pending).
  - Direct `IOKit` FFI to `AppleSMC`, `AppleSmartBattery`, `IOPMrootDomain` (`AppleClamshellState`), and `IOPMAssertionCreateWithName` (`PreventUserIdleSystemSleep` during calibration/discharge).
  - Zero external Rust crates — fast clean builds, tiny memory footprint, failsafe SMC reset on exit/sleep.
- **On-demand CLI (`batt`) & native SwiftUI HUD (`Battery.app`, 0 MB idle):**
  - Open **Battery** via Spotlight (`⌘Space` → `Battery`) or pin its animated icon to the menu bar (`⌘M`) to inspect live 1-second System / Adapter / Battery watts, health %, ETA, calibration progress, schedules, and top energy apps — press `Esc` or `⌘Q` when unpinned to exit back to **0 MB**.

## Requirements & Compatibility

- **Hardware:** Apple Silicon MacBook (verified on Apple M3 Pro / macOS 15.6.1 Sequoia).
- **SMC keys:** `CH0B`/`CH0C` (with `CHTE` fallback) for charge control, `CH0I`/`CH0J`/`CHIE` for adapter inhibit, `AC-W` for physical AC detection, `ACLC` for MagSafe LED, `PSTR`/`PDTR`/`PPBR` & `TB0T`–`TB2T` for power/temp telemetry.
  - *Note:* Some newer macOS Tahoe (26.4+) firmware updates restrict direct SMC writes; test read-only telemetry with `--dry-run` first.
- **Build from source:** Rust toolchain (`rustc` / `cargo`) + Xcode Command Line Tools (`swiftc` for `Battery.app`).

## Install

### Option 1: Prebuilt Release (Apple Silicon)

Download `battd-v0.2.0-macos-arm64.tar.gz` from [Releases](https://github.com/mirkomilmukhtorov/battd/releases), extract it, quit any competing battery app (and disable macOS **Optimized Battery Charging**), then run:

```bash
tar -xzf battd-v0.2.0-macos-arm64.tar.gz
cd battd-v0.2.0-macos-arm64
sudo ./scripts/install.sh
```

### Option 2: Build from Source

```bash
git clone https://github.com/mirkomilmukhtorov/battd.git
cd battd
cargo test
cargo build --release
./macos-hud/build_app.sh
sudo ./scripts/install.sh
```

This installs `/usr/local/bin/battd`, `/usr/local/bin/batt`, `/usr/local/bin/batt-toggle`, `/Applications/Battery.app`, and `/Library/LaunchDaemons/com.mirko.battd.plist`.

### Safe Dry-Run Test (No `sudo`, Does Not Write SMC)

```bash
./target/release/battd --dry-run --socket /tmp/battd-test.sock --config /tmp/battd-test.conf &
./target/release/batt --socket /tmp/battd-test.sock status
./target/release/batt --socket /tmp/battd-test.sock toggle
```

## Usage

### On-demand `Battery.app` HUD (`0 MB` idle)
Open via Spotlight (`⌘Space` → `Battery`) or `/Applications/Battery.app`:
- Custom charge limit (`20–100%`) via presets, live-preview slider, `-`/`+` steppers, or direct `%` input
- `⌘T` — Toggle between normal limit and Top Up (100%)
- `⌘M` — Pin animated battery icon to the menu bar (clicking toggles the HUD)
- `⌘P` — Pin window above other apps while watching live watts
- `⌘U` — Check GitHub Releases for updates (downloads & swaps `Battery.app` in place)
- `⌘R` — Refresh immediately
- `Esc` / `⌘W` — Hide (if pinned to menu bar) or quit cleanly back to **0 MB**

### CLI (`0 MB` idle)

```bash
batt status                              # Charge %, health %, ETA, live watts, temp, Low Power, mode
batt status --compact                    # One-line summary
batt status --json                       # Machine-readable JSON
batt watch                               # Live power consumption monitor (Ctrl+C to exit)
batt energy [limit]                      # Top energy-consuming apps right now
batt topup [cancel]                      # Charge to 100% (auto-resets on unplug)
batt toggle                              # Flip between normal limit and Top Up 100%
batt limit 80                            # Set normal charge limit (20..100)
batt discharge [target|stop]             # Force discharge while plugged in
batt discharge auto <on|off>             # Auto-discharge when plugged in above limit
batt sailing <on|off|1..30>              # Sailing band delta (default: 5% -> 75–80%)
batt heat <on|off|25..50>                # Heat protection max °C (default: 35°C)
batt lowpower [on|off|auto <5..80|off>]  # macOS Low Power Mode (no sudo prompt) + auto threshold
batt clamshell <on|off>                  # Allow/block discharging while lid is closed
batt preventsleep <on|off>               # Keep awake during calibration/discharge
batt magsafe <on|off>                    # Toggle MagSafe LED control
batt schedule list                       # List scheduled rules
batt schedule add weekdays 07:30 topup   # Add schedule (topup, limit:N, discharge:N, calibrate, lowpower:on|off)
batt schedule remove <id> | clear        # Remove schedule or clear all
batt calibrate <start [low%]|stop>       # 5-phase calibration cycle (100→15→100→1h→limit)
batt config                              # Show persisted config
batt reset                               # Reset settings to defaults
```

### Zero-RAM macOS Shortcut Toggle
In Apple **Shortcuts**, add **Run Shell Script** → `/usr/local/bin/batt-toggle` and assign a global keyboard shortcut or pin it to the Shortcuts menu bar.

## Uninstall

```bash
sudo ./scripts/uninstall.sh
```

Unloading `battd` sends `SIGTERM`, releasing any sleep assertion and restoring default macOS charging and MagSafe LED behavior.

## Safety & Disclaimer

This tool writes to undocumented AppleSMC keys as `root`. While it includes strict safety guards (minimum `15%` discharge floor, sleep-time AC re-enable, and failsafe SMC reset on exit), use at your own risk.

## License

MIT — see [LICENSE](LICENSE).
