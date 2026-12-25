import AppKit
import Foundation

/// Optional macOS menu bar (`NSStatusItem`) with custom CoreGraphics animated battery gauge.
/// Mirrors the HUD's charging sheen sweep (`updSheen`) while actively charging, and pauses all
/// timers completely (0% CPU) when holding at limit or running on battery.
@MainActor
final class MenuBarController: NSObject {
    private var statusItem: NSStatusItem?
    private var animTimer: Timer?
    private var animPhase: CGFloat = 0.0
    private var latestStatus: BatteryStatus?

    var onToggleWindow: (() -> Void)?
    var onToggleTopUp: (() -> Void)?
    var onToggleLowPower: (() -> Void)?
    var onCheckForUpdates: (() -> Void)?
    var onUnpinFromMenuBar: (() -> Void)?
    var onQuit: (() -> Void)?

    var isInstalled: Bool { statusItem != nil }

    var buttonScreenFrame: NSRect? {
        guard let btn = statusItem?.button, let win = btn.window else { return nil }
        return win.convertToScreen(btn.frame)
    }

    func setEnabled(_ enabled: Bool, status: BatteryStatus?) {
        if enabled {
            if statusItem == nil {
                let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
                if let btn = item.button {
                    btn.imagePosition = .imageLeading
                    btn.target = self
                    btn.action = #selector(handleStatusClick(_:))
                    btn.sendAction(on: [.leftMouseUp, .rightMouseUp])
                    btn.toolTip = "Battery — Left-click to toggle HUD, Right-click for quick actions"
                }
                statusItem = item
            }
            if let status {
                update(status: status)
            } else {
                renderIcon()
            }
        } else {
            stopAnimationTimer()
            if let item = statusItem {
                NSStatusBar.system.removeStatusItem(item)
                statusItem = nil
            }
        }
    }

    func update(status: BatteryStatus) {
        latestStatus = status
        guard statusItem != nil else { return }

        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        let shouldAnimate = !reduceMotion
            && (status.isCharging || status.mode == "calibration" || status.smcAdapterEnabled == false)

        if shouldAnimate {
            startAnimationTimer()
        } else {
            stopAnimationTimer()
            animPhase = 0
        }
        renderIcon()
    }

    private func startAnimationTimer() {
        guard animTimer == nil else { return }
        // Gentle 6 Hz update strictly while charging/discharging/calibrating (~0.1% CPU).
        let timer = Timer(timeInterval: 1.0 / 6.0, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.animPhase += 0.09
                if self.animPhase > 1.5 {
                    self.animPhase = -0.35
                }
                self.renderIcon()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        animTimer = timer
    }

    private func stopAnimationTimer() {
        animTimer?.invalidate()
        animTimer = nil
    }

    private func renderIcon() {
        guard let btn = statusItem?.button else { return }
        let s = latestStatus
        let soc = s?.socPct ?? 0
        let limit = s?.limit ?? 80
        let isCharging = s?.isCharging ?? false
        let isDischargingAC = (s?.acPhysicallyConnected == true) && (s?.smcAdapterEnabled == false)
        let isCalibrating = s?.mode == "calibration"
        let isHolding = (s?.acPhysicallyConnected == true) && !isCharging && !isDischargingAC

        let image = drawBatteryMenuBarImage(
            soc: soc,
            limit: limit,
            isCharging: isCharging,
            isDischargingAC: isDischargingAC,
            isCalibrating: isCalibrating,
            isHolding: isHolding,
            phase: animPhase
        )
        btn.image = image

        let title = s != nil ? " \(soc)%" : ""
        let font = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium)
        btn.attributedTitle = NSAttributedString(string: title, attributes: [.font: font])

        if let s {
            let watts = s.systemWatts.map { String(format: "%.1fW", $0) } ?? "n/a"
            btn.toolTip = "Battery \(s.socPct)% · \(s.stateLabel) · \(watts) · Health \(String(format: "%.1f%%", s.healthPct))"
        }
    }

    private func drawBatteryMenuBarImage(
        soc: Int,
        limit: Int,
        isCharging: Bool,
        isDischargingAC: Bool,
        isCalibrating: Bool,
        isHolding: Bool,
        phase: CGFloat
    ) -> NSImage {
        let size = NSSize(width: 27, height: 14)
        let img = NSImage(size: size, flipped: false) { rect in
            let bodyRect = NSRect(x: 1.0, y: 2.0, width: 22.0, height: 10.0)
            let bodyPath = NSBezierPath(roundedRect: bodyRect, xRadius: 2.8, yRadius: 2.8)

            // Outer capsule outline
            NSColor.labelColor.withAlphaComponent(0.88).setStroke()
            bodyPath.lineWidth = 1.2
            bodyPath.stroke()

            // Positive terminal nub
            let nubRect = NSRect(x: 24.0, y: 5.0, width: 2.0, height: 4.0)
            let nubPath = NSBezierPath(roundedRect: nubRect, xRadius: 1.0, yRadius: 1.0)
            NSColor.labelColor.withAlphaComponent(0.75).setFill()
            nubPath.fill()

            // Inner charge fill
            let inner = bodyRect.insetBy(dx: 2.0, dy: 2.0)
            let ratio = max(0.06, min(1.0, CGFloat(soc) / 100.0))
            let fillRect = NSRect(x: inner.minX, y: inner.minY, width: inner.width * ratio, height: inner.height)
            let fillPath = NSBezierPath(roundedRect: fillRect, xRadius: 1.4, yRadius: 1.4)

            let fillColor: NSColor
            if isCharging {
                fillColor = NSColor(srgbRed: 0.19, green: 0.82, blue: 0.35, alpha: 1.0)
            } else if isDischargingAC || isCalibrating {
                fillColor = NSColor(srgbRed: 1.0, green: 0.68, blue: 0.22, alpha: 1.0)
            } else if soc <= 20 {
                fillColor = NSColor(srgbRed: 1.0, green: 0.36, blue: 0.32, alpha: 1.0)
            } else if isHolding {
                fillColor = NSColor(srgbRed: 0.19, green: 0.82, blue: 0.35, alpha: 0.90)
            } else {
                fillColor = NSColor.labelColor.withAlphaComponent(0.85)
            }
            fillColor.setFill()
            fillPath.fill()

            // Subtle charging sheen sweep (mirrors HUD's xmum-attendance `updSheen`)
            if isCharging || isDischargingAC || isCalibrating {
                NSGraphicsContext.saveGraphicsState()
                fillPath.addClip()
                let sweepW: CGFloat = 7.0
                let sweepX: CGFloat
                if isDischargingAC {
                    // Reverse sweep right-to-left when actively discharging
                    sweepX = fillRect.maxX - phase * (fillRect.width + sweepW)
                } else {
                    sweepX = fillRect.minX + phase * (fillRect.width + sweepW) - sweepW
                }
                let sheenRect = NSRect(x: sweepX, y: fillRect.minY, width: sweepW, height: fillRect.height)
                if let grad = NSGradient(colors: [
                    NSColor.white.withAlphaComponent(0.0),
                    NSColor.white.withAlphaComponent(0.62),
                    NSColor.white.withAlphaComponent(0.0),
                ]) {
                    grad.draw(in: sheenRect, angle: 0)
                }
                NSGraphicsContext.restoreGraphicsState()
            }

            // Limit tick mark when holding below 100%
            if limit < 100 && !isCalibrating {
                let tickX = inner.minX + inner.width * (CGFloat(limit) / 100.0)
                let tickRect = NSRect(x: tickX - 0.5, y: bodyRect.minY + 1.0, width: 1.0, height: bodyRect.height - 2.0)
                NSColor.labelColor.withAlphaComponent(0.45).setFill()
                tickRect.fill()
            }

            return true
        }
        img.isTemplate = false
        return img
    }

    @objc private func handleStatusClick(_ sender: NSStatusBarButton) {
        if let event = NSApp.currentEvent, event.type == .rightMouseUp {
            showContextMenu()
        } else {
            onToggleWindow?()
        }
    }

    private func showContextMenu() {
        guard let item = statusItem, let btn = item.button else { return }
        let menu = NSMenu()

        if let s = latestStatus {
            let summary = NSMenuItem(
                title: "\(s.socPct)% · \(s.stateLabel) · Health \(String(format: "%.1f%%", s.healthPct))",
                action: nil,
                keyEquivalent: ""
            )
            summary.isEnabled = false
            menu.addItem(summary)
            menu.addItem(.separator())
        }

        let openItem = NSMenuItem(title: "Show / Hide Battery", action: #selector(menuToggleWindow), keyEquivalent: "")
        openItem.target = self
        menu.addItem(openItem)

        let topUpTitle = (latestStatus?.mode == "topup")
            ? "Return to \(latestStatus?.limit ?? 80)% Limit"
            : "Top Up to 100%"
        let topUpItem = NSMenuItem(title: topUpTitle, action: #selector(menuToggleTopUp), keyEquivalent: "")
        topUpItem.target = self
        menu.addItem(topUpItem)

        let lpmTitle = (latestStatus?.lowPowerMode == true)
            ? "Turn Off Low Power Mode"
            : "Turn On Low Power Mode"
        let lpmItem = NSMenuItem(title: lpmTitle, action: #selector(menuToggleLowPower), keyEquivalent: "")
        lpmItem.target = self
        menu.addItem(lpmItem)

        menu.addItem(.separator())

        let updateItem = NSMenuItem(title: "Check for Updates…", action: #selector(menuCheckUpdates), keyEquivalent: "")
        updateItem.target = self
        menu.addItem(updateItem)

        let unpinItem = NSMenuItem(title: "Unpin from Menu Bar", action: #selector(menuUnpin), keyEquivalent: "")
        unpinItem.target = self
        menu.addItem(unpinItem)

        let quitItem = NSMenuItem(title: "Quit Battery (0 MB)", action: #selector(menuQuit), keyEquivalent: "q")
        quitItem.target = self
        menu.addItem(quitItem)

        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: btn.bounds.height + 4), in: btn)
    }

    @objc private func menuToggleWindow() { onToggleWindow?() }
    @objc private func menuToggleTopUp() { onToggleTopUp?() }
    @objc private func menuToggleLowPower() { onToggleLowPower?() }
    @objc private func menuCheckUpdates() { onCheckForUpdates?() }
    @objc private func menuUnpin() { onUnpinFromMenuBar?() }
    @objc private func menuQuit() { onQuit?() }
}
