#!/usr/bin/env bash
set -euo pipefail

HUD_DIR="$(cd "$(dirname "$0")" && pwd)"
APP_DIR="$HUD_DIR/build/Battery.app"
CONTENTS="$APP_DIR/Contents"
MACOS_DIR="$CONTENTS/MacOS"
RES_DIR="$CONTENTS/Resources"

rm -rf "$APP_DIR"
mkdir -p "$MACOS_DIR" "$RES_DIR"

echo "Compiling Battery.app (arm64 macOS 15+)..."
swiftc \
  -O \
  -parse-as-library \
  -target arm64-apple-macosx15.0 \
  -framework AppKit \
  -framework SwiftUI \
  -framework Foundation \
  "$HUD_DIR/Sources/AppleCraftTheme.swift" \
  "$HUD_DIR/Sources/BattClient.swift" \
  "$HUD_DIR/Sources/UpdateManager.swift" \
  "$HUD_DIR/Sources/MenuBarController.swift" \
  "$HUD_DIR/Sources/BatteryHUDView.swift" \
  "$HUD_DIR/Sources/main.swift" \
  -o "$MACOS_DIR/Battery"

cp "$HUD_DIR/Info.plist" "$CONTENTS/Info.plist"

# Generate a clean native squircle AppIcon.icns using AppKit + iconutil.
ICONSET="$HUD_DIR/build/AppIcon.iconset"
rm -rf "$ICONSET"
mkdir -p "$ICONSET"

swift - "$ICONSET" <<'SWIFT'
import AppKit
import Foundation

let iconsetPath = CommandLine.arguments[1]
let sizes: [(Int, String)] = [
    (16, "icon_16x16.png"),
    (32, "icon_16x16@2x.png"),
    (32, "icon_32x32.png"),
    (64, "icon_32x32@2x.png"),
    (128, "icon_128x128.png"),
    (256, "icon_128x128@2x.png"),
    (256, "icon_256x256.png"),
    (512, "icon_256x256@2x.png"),
    (512, "icon_512x512.png"),
    (1024, "icon_512x512@2x.png"),
]

for (px, name) in sizes {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: px,
        pixelsHigh: px,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .deviceRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    )!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let rect = NSRect(x: 0, y: 0, width: px, height: px)
    let inset = CGFloat(px) * 0.08
    let card = rect.insetBy(dx: inset, dy: inset)
    let radius = card.width * 0.225
    let path = NSBezierPath(roundedRect: card, xRadius: radius, yRadius: radius)

    let grad = NSGradient(
        starting: NSColor(srgbRed: 0.14, green: 0.15, blue: 0.16, alpha: 1.0),
        ending: NSColor(srgbRed: 0.06, green: 0.07, blue: 0.08, alpha: 1.0)
    )!
    grad.draw(in: path, angle: -90)

    NSColor(white: 1.0, alpha: 0.14).setStroke()
    path.lineWidth = max(1.0, CGFloat(px) * 0.012)
    path.stroke()

    let cfg = NSImage.SymbolConfiguration(pointSize: CGFloat(px) * 0.44, weight: .semibold)
    if let sym = NSImage(systemSymbolName: "bolt.batteryblock.fill", accessibilityDescription: nil)?
        .withSymbolConfiguration(cfg)
    {
        let tinted = NSImage(size: sym.size, flipped: false) { r in
            sym.draw(in: r)
            NSColor(srgbRed: 0.19, green: 0.82, blue: 0.35, alpha: 1.0).setFill()
            r.fill(using: .sourceAtop)
            return true
        }
        let drawRect = NSRect(
            x: (CGFloat(px) - sym.size.width) / 2.0,
            y: (CGFloat(px) - sym.size.height) / 2.0,
            width: sym.size.width,
            height: sym.size.height
        )
        tinted.draw(in: drawRect)
    }

    NSGraphicsContext.restoreGraphicsState()
    if let png = rep.representation(using: .png, properties: [:]) {
        try png.write(to: URL(fileURLWithPath: iconsetPath + "/" + name))
    }
}
SWIFT

iconutil -c icns "$ICONSET" -o "$RES_DIR/AppIcon.icns"
rm -rf "$ICONSET"

codesign --force --deep --sign - "$APP_DIR" >/dev/null 2>&1 || true

echo "Built: $APP_DIR"
ls -lh "$MACOS_DIR/Battery"

# Auto-sync /Applications/Battery.app without sudo whenever user-writable
if [[ -w "/Applications" && ( ! -e "/Applications/Battery.app" || -w "/Applications/Battery.app" ) ]]; then
  rm -rf "/Applications/Battery.app"
  cp -R "$APP_DIR" "/Applications/Battery.app"
  echo "Synced to /Applications/Battery.app (no sudo needed)."
fi
