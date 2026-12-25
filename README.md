# battd

Ultra-low-RAM Apple Silicon battery charge limiter, power telemetry, and calibration daemon written in pure Rust with **zero external crate dependencies**, paired with an on-demand native macOS SwiftUI HUD (`Battery.app`) that uses **0 MB RAM** when closed.

## Highlights

- **~2–3.5 MB 24/7 background RAM:** single-threaded `CFRunLoop` daemon (`battd`) with `MallocNanoZone=0` (vs ~85 MB for typical menu-bar battery apps).
- **~0.0% idle CPU:** event-driven `IOPSNotification` + `IORegisterForSystemPower` (0 timer wakeups on battery).
- **Zero-dependency Rust core:** direct `IOKit` + `CoreFoundation` FFI; ~380 KB release binaries.
- **AlDente Pro–style controls:**
  - Default **80% charge limit** (`20..100%` configurable) + **Top Up to 100%** (auto-resets on unplug).
  - **Auto-discharge** back down to limit while plugged in (SMC `CH0I` / `CH0J` / `CHIE`).
  - **Sailing Mode** (default `75–80%` hysteresis band to avoid micro-cycling).
  - **Heat Protection** (pauses charging at `≥ 35 °C`, resumes at `≤ 33 °C`).
  - **5-phase Calibration Mode** (`100% → 15% → 100% → 1h balance hold → limit`) with safe unplug, low-battery (`15%` floor), and sleep rollbacks.
  - **Maximum Capacity (Health %)**, cycle count, and live **System / Adapter / Battery wattage** (`AppleSmartBattery` + `AppleSMC` `PSTR`/`PDTR`/`PPBR`).
  - **MagSafe LED control** (`ACLC`: orange charging, green holding at limit; resets to system default on exit).
- **On-demand `Battery.app` HUD (0 MB idle):** Spotlight-launchable native macOS floating card showing live 1-second watts, health, gauge, and one-click controls — auto-quits completely on `Esc`, `⌘W`, or clicking away (pin with `⌘P` when watching live power).

## Requirements & Compatibility

- **Hardware:** Apple Silicon MacBook (verified on Apple M3 Pro / macOS 15.6.1 Sequoia).
- **SMC keys:** uses `CH0B`/`CH0C` (with `CHTE` fallback) for charge control, `CH0I`/`CH0J`/`CHIE` for adapter inhibit, `AC-W` for physical AC detection, and `ACLC` for MagSafe LED.
  - *Note:* Newer macOS Tahoe (26.4+) firmware updates may restrict direct SMC writes on some models; test read-only telemetry with `--dry-run` first.
- **Build tools:** Rust toolchain (`rustc` / `cargo`) and Xcode Command Line Tools (`swiftc` for `Battery.app`).

## Build & Test

```bash
cargo test
cargo build --release
./macos-hud/build_app.sh
```

## Safe Dry-Run Test (No `sudo`, Does Not Write SMC)

```bash
./target/release/battd --dry-run --socket /tmp/battd-test.sock --config /tmp/battd-test.conf &
./target/release/batt --socket /tmp/battd-test.sock status
./target/release/batt --socket /tmp/battd-test.sock toggle
```

## Install

1. Quit any other battery charge-limiting app (e.g., AlDente) and disable macOS **Optimized Battery Charging** in **System Settings → Battery** so nothing conflicts with `battd`.
2. Build and install:
   ```bash
   cargo build --release
   ./macos-hud/build_app.sh
   sudo ./scripts/install.sh
   ```
   This installs `/usr/local/bin/battd`, `/usr/local/bin/batt`, `/usr/local/bin/batt-toggle`, `/Applications/Battery.app`, and `/Library/LaunchDaemons/com.mirko.battd.plist`.

## Usage

### On-demand GUI (`0 MB` when closed)
Open **Battery** via Spotlight (`⌘Space` → `Battery`) or `/Applications/Battery.app`:
- `⌘T` — Toggle between normal limit (80%) and Top Up (100%)
- `⌘P` — Pin window open while watching live watts
- `⌘R` — Refresh immediately
- `Esc` / `⌘W` / click away — Quit cleanly back to **0 MB**

### CLI (`0 MB` idle)

```bash
batt status                  # Charge %, max capacity/health %, live watts, temp, mode
batt status --compact        # One-line summary
batt status --json           # Machine-readable JSON
batt watch                   # Live power consumption monitor (Ctrl+C to exit)
batt topup                   # Charge to 100% (resets to normal limit on unplug)
batt toggle                  # Flip between normal limit and Top Up 100%
batt limit 80                # Set normal charge limit (20..100)
batt discharge               # Force discharge to current limit while plugged in
batt discharge auto on|off   # Toggle auto-discharge when plugged in above limit
batt sailing 5               # Set sailing band delta (75–80%) or `sailing off`
batt heat 35                 # Set max temp °C or `heat off`
batt magsafe on|off          # Toggle MagSafe LED control
batt calibrate start         # Run 5-phase calibration cycle
batt calibrate stop          # Abort calibration safely
batt config                  # Show persisted config
batt reset                   # Reset config to defaults
```

### Zero-RAM macOS Shortcut Toggle
In Apple **Shortcuts**, add **Run Shell Script** → `/usr/local/bin/batt-toggle` and bind a global hotkey or pin to the Shortcuts menu bar.

## Uninstall

```bash
sudo ./scripts/uninstall.sh
```

Unloading `battd` sends `SIGTERM`, which runs a clean failsafe reset restoring default macOS charging and MagSafe LED behavior.

## Safety & Disclaimer

This tool writes to undocumented AppleSMC keys as `root`. While it includes strict safety guards (minimum discharge floor, sleep-time AC re-enable, and failsafe SMC reset on exit), use at your own risk.

## License

MIT — see [LICENSE](LICENSE).
