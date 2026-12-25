import AppKit
import SwiftUI

// MARK: - WWDC Critically Damped Motion Grammar (Apple Craft)

enum AppleMotion {
    /// Immediate pointer-down press response (critically damped).
    static let press = Animation.spring(response: 0.22, dampingFraction: 1.0)
    /// Calm spring release after press.
    static let release = Animation.spring(response: 0.38, dampingFraction: 1.0)
    /// Standard UI transitions (disclosures, mode changes, gauge updates).
    static let standard = Animation.spring(response: 0.34, dampingFraction: 1.0)
    /// Reduce Motion fallback cross-fade.
    static let fade = Animation.easeOut(duration: 0.18)

    static func resolve(_ animation: Animation, reduceMotion: Bool) -> Animation {
        reduceMotion ? fade : animation
    }
}

// MARK: - Concentric Geometry & Spacing Scale (8pt rhythm)

enum AppleMetrics {
    static let spacingXS: CGFloat = 8
    static let spacingSM: CGFloat = 12
    static let spacingMD: CGFloat = 16
    static let spacingLG: CGFloat = 20

    static let radiusControl: CGFloat = 10
    static let radiusTrack: CGFloat = 6
    static let radiusPanel: CGFloat = 16

    /// Apple HIG minimum interactive hit target.
    static let minTarget: CGFloat = 44
}

// MARK: - Adaptive Semantic Brand Accent (macOS Light / Dark / High Contrast)

enum BatteryPalette {
    static func adaptive(
        light: UInt32,
        dark: UInt32,
        highContrastLight: UInt32? = nil,
        highContrastDark: UInt32? = nil
    ) -> Color {
        Color(nsColor: NSColor(name: nil) { appearance in
            let match = appearance.bestMatch(from: [
                .aqua,
                .darkAqua,
                .accessibilityHighContrastAqua,
                .accessibilityHighContrastDarkAqua,
            ])
            let hex: UInt32
            switch match {
            case .accessibilityHighContrastDarkAqua:
                hex = highContrastDark ?? dark
            case .darkAqua:
                hex = dark
            case .accessibilityHighContrastAqua:
                hex = highContrastLight ?? light
            default:
                hex = light
            }
            return NSColor(
                srgbRed: CGFloat((hex >> 16) & 0xFF) / 255.0,
                green: CGFloat((hex >> 8) & 0xFF) / 255.0,
                blue: CGFloat(hex & 0xFF) / 255.0,
                alpha: 1.0
            )
        })
    }

    /// Single primary action & healthy charge accent (WCAG >= 4.5:1 with white text).
    static let actionAccent = adaptive(
        light: 0x1D7A38,
        dark: 0x1E7D37,
        highContrastLight: 0x145E2A,
        highContrastDark: 0x186E2F
    )

    /// Semantic indicator tints (always paired with SF Symbol + label).
    static let chargeGreen = adaptive(
        light: 0x177231,
        dark: 0x30D158,
        highContrastLight: 0x115E27,
        highContrastDark: 0x4CE473
    )

    static let dischargeAmber = adaptive(
        light: 0x995300,
        dark: 0xFFB340,
        highContrastLight: 0x7A4200,
        highContrastDark: 0xFFC466
    )

    static let heatOrange = adaptive(
        light: 0xBF3200,
        dark: 0xFF6961,
        highContrastLight: 0x992600,
        highContrastDark: 0xFF8A84
    )

    static let surfaceSolid = adaptive(
        light: 0xF5F5F7,
        dark: 0x1C1C1E
    )

    static let hairline = Color(nsColor: NSColor(name: nil) { appearance in
        let isDark = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        return isDark
            ? NSColor(white: 1.0, alpha: 0.11)
            : NSColor(white: 0.0, alpha: 0.09)
    })

    static let trackFill = Color(nsColor: NSColor(name: nil) { appearance in
        let isDark = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        return isDark
            ? NSColor(white: 1.0, alpha: 0.10)
            : NSColor(white: 0.0, alpha: 0.08)
    })
}

// MARK: - Tactile Button Styles (44pt Hit Targets, 0.96 Press Scale, Reduce Motion Safe)

struct CraftPrimaryButtonStyle: ButtonStyle {
    var accent: Color = BatteryPalette.actionAccent

    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let shape = RoundedRectangle(cornerRadius: AppleMetrics.radiusControl, style: .continuous)
        configuration.label
            .font(.headline)
            .tracking(-0.2)
            .lineLimit(2)
            .minimumScaleFactor(0.85)
            .padding(.horizontal, AppleMetrics.spacingMD)
            .frame(maxWidth: .infinity, minHeight: AppleMetrics.minTarget)
            .foregroundStyle(enabled ? Color.white : Color.secondary)
            .background {
                shape.fill(
                    enabled
                        ? accent.opacity(configuration.isPressed ? 0.85 : 1.0)
                        : Color.secondary.opacity(0.16)
                )
            }
            .contentShape(shape)
            .scaleEffect(configuration.isPressed && enabled && !reduceMotion ? 0.96 : 1.0)
            .animation(
                reduceMotion
                    ? AppleMotion.fade
                    : (configuration.isPressed ? AppleMotion.press : AppleMotion.release),
                value: configuration.isPressed
            )
    }
}

struct CraftSecondaryButtonStyle: ButtonStyle {
    var active: Bool = false

    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let shape = RoundedRectangle(cornerRadius: AppleMetrics.radiusControl, style: .continuous)
        configuration.label
            .font(.subheadline.bold())
            .lineLimit(1)
            .minimumScaleFactor(0.85)
            .padding(.horizontal, AppleMetrics.spacingSM)
            .frame(maxWidth: .infinity, minHeight: AppleMetrics.minTarget)
            .foregroundStyle(
                !enabled
                    ? Color.secondary
                    : (active ? BatteryPalette.chargeGreen : Color.primary)
            )
            .background(
                active
                    ? BatteryPalette.chargeGreen.opacity(configuration.isPressed ? 0.18 : 0.12)
                    : Color.primary.opacity(configuration.isPressed ? 0.09 : 0.045),
                in: shape
            )
            .overlay {
                shape.strokeBorder(
                    active ? BatteryPalette.chargeGreen.opacity(0.35) : BatteryPalette.hairline,
                    lineWidth: 1
                )
            }
            .contentShape(shape)
            .scaleEffect(configuration.isPressed && enabled && !reduceMotion ? 0.96 : 1.0)
            .animation(
                reduceMotion
                    ? AppleMotion.fade
                    : (configuration.isPressed ? AppleMotion.press : AppleMotion.release),
                value: configuration.isPressed
            )
    }
}

struct CraftIconButtonStyle: ButtonStyle {
    var active: Bool = false

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let shape = RoundedRectangle(cornerRadius: AppleMetrics.radiusControl, style: .continuous)
        configuration.label
            .frame(minWidth: AppleMetrics.minTarget, minHeight: AppleMetrics.minTarget)
            .foregroundStyle(active ? BatteryPalette.chargeGreen : Color.secondary)
            .background(
                Color.primary.opacity(configuration.isPressed ? 0.10 : (active ? 0.06 : 0.0)),
                in: shape
            )
            .contentShape(shape)
            .scaleEffect(configuration.isPressed && !reduceMotion ? 0.96 : 1.0)
            .animation(
                reduceMotion
                    ? AppleMotion.fade
                    : (configuration.isPressed ? AppleMotion.press : AppleMotion.release),
                value: configuration.isPressed
            )
    }
}

// MARK: - Native Vibrancy Window Material (Honors Reduce Transparency)

struct NativeHudBackground: NSViewRepresentable {
    var reduceTransparency: Bool

    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = .popover
        view.blendingMode = .behindWindow
        view.state = reduceTransparency ? .inactive : .active
        return view
    }

    func updateNSView(_ nsView: NSVisualEffectView, context: Context) {
        nsView.state = reduceTransparency ? .inactive : .active
    }
}
