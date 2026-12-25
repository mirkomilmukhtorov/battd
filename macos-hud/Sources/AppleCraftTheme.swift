import AppKit
import SwiftUI

// MARK: - WWDC Critically Damped Motion Grammar (Apple Craft + xmum-attendance)

enum AppleMotion {
    /// Immediate pointer-down press response (critically damped).
    static let press = Animation.spring(response: 0.20, dampingFraction: 1.0)
    /// Calm spring release after press.
    static let release = Animation.spring(response: 0.34, dampingFraction: 1.0)
    /// Standard UI transitions (disclosures, switches, presets, gauge updates).
    static let standard = Animation.spring(response: 0.32, dampingFraction: 1.0)
    /// Drawer / modal backdrop settle.
    static let drawer = Animation.timingCurve(0.32, 0.72, 0, 1, duration: 0.24)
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

    static let modalSurface = adaptive(
        light: 0xFFFFFF,
        dark: 0x242529
    )

    static let switchOff = adaptive(
        light: 0xC6C6CC,
        dark: 0x3A3C46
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

// MARK: - 1. Charging Sheen Sweep (xmum-attendance `updSheen`)

struct ChargingSheenOverlay: View {
    let active: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var phase: CGFloat = -1.3

    var body: some View {
        GeometryReader { geo in
            if active && !reduceMotion {
                LinearGradient(
                    colors: [
                        Color.white.opacity(0.0),
                        Color.white.opacity(0.38),
                        Color.white.opacity(0.0),
                    ],
                    startPoint: .leading,
                    endPoint: .trailing
                )
                .frame(width: max(36, geo.size.width * 0.36))
                .offset(x: phase * geo.size.width)
                .onAppear {
                    phase = -0.5
                    withAnimation(
                        .easeInOut(duration: 1.85).repeatForever(autoreverses: false)
                    ) {
                        phase = 1.35
                    }
                }
                .onDisappear {
                    phase = -0.5
                }
            }
        }
        .allowsHitTesting(false)
    }
}

// MARK: - 2. Sonar Status Beacon Dot (xmum-attendance `statusBeacon`)

struct StatusBeaconDot: View {
    let color: Color
    let active: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var pulse = false

    var body: some View {
        ZStack {
            if active && !reduceMotion {
                Circle()
                    .fill(color)
                    .frame(width: 7, height: 7)
                    .scaleEffect(pulse ? 2.55 : 1.0)
                    .opacity(pulse ? 0.0 : 0.55)
                    .animation(
                        .timingCurve(0.16, 1, 0.3, 1, duration: 2.4)
                            .repeatForever(autoreverses: false),
                        value: pulse
                    )
            }
            Circle()
                .fill(color)
                .frame(width: 7, height: 7)
        }
        .frame(width: 14, height: 14)
        .accessibilityHidden(true)
        .onAppear {
            if active && !reduceMotion {
                pulse = true
            }
        }
        .onChange(of: active) { _, nowActive in
            pulse = nowActive && !reduceMotion
        }
    }
}

// MARK: - 3. Self-Drawing Checkmark & Error Shake (xmum-attendance `updCheckDraw` / `updErrorShake`)

struct AnimatedCheckmarkShape: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.move(to: CGPoint(x: rect.minX + rect.width * 0.18, y: rect.minY + rect.height * 0.52))
        path.addLine(to: CGPoint(x: rect.minX + rect.width * 0.42, y: rect.minY + rect.height * 0.76))
        path.addLine(to: CGPoint(x: rect.minX + rect.width * 0.84, y: rect.minY + rect.height * 0.26))
        return path
    }
}

struct ToastBannerView: View {
    let message: String
    let isError: Bool
    let id: Int

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var drawProgress: CGFloat = 0
    @State private var shakePhase: CGFloat = 0

    var body: some View {
        let tint = isError ? BatteryPalette.heatOrange : BatteryPalette.chargeGreen
        HStack(spacing: 8) {
            ZStack {
                Circle()
                    .fill(tint.opacity(0.16))
                    .frame(width: 20, height: 20)
                if isError {
                    Image(systemName: "exclamationmark")
                        .font(.caption.bold())
                        .foregroundStyle(tint)
                } else {
                    AnimatedCheckmarkShape()
                        .trim(from: 0, to: reduceMotion ? 1.0 : drawProgress)
                        .stroke(
                            tint,
                            style: StrokeStyle(lineWidth: 2.0, lineCap: .round, lineJoin: .round)
                        )
                        .frame(width: 10, height: 10)
                }
            }
            Text(message)
                .font(.footnote.bold())
                .foregroundStyle(.primary)
                .lineLimit(1)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 7)
        .background(BatteryPalette.modalSurface.opacity(0.96), in: Capsule())
        .overlay {
            Capsule().strokeBorder(tint.opacity(0.32), lineWidth: 1)
        }
        .shadow(color: Color.black.opacity(0.24), radius: 10, x: 0, y: 4)
        .modifier(HorizontalShakeEffect(animatableData: shakePhase))
        .onAppear { triggerAnimation() }
        .onChange(of: id) { _, _ in triggerAnimation() }
    }

    private func triggerAnimation() {
        if reduceMotion {
            drawProgress = 1.0
            return
        }
        if isError {
            shakePhase = 0
            withAnimation(.easeOut(duration: 0.32)) {
                shakePhase = 1
            }
        } else {
            drawProgress = 0
            withAnimation(.easeOut(duration: 0.32).delay(0.04)) {
                drawProgress = 1.0
            }
        }
    }
}

struct HorizontalShakeEffect: GeometryEffect {
    var animatableData: CGFloat

    func effectValue(size: CGSize) -> ProjectionTransform {
        let shift = sin(animatableData * .pi * 3.0) * (1.0 - animatableData) * 3.5
        return ProjectionTransform(CGAffineTransform(translationX: shift, y: 0))
    }
}

// MARK: - 4. Stretchy Tactile Switch (xmum-attendance `MinimalToggleSwitch`)

struct CraftToggleSwitch: View {
    let title: String
    @Binding var isOn: Bool
    var isEnabled: Bool = true

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var isPressing = false

    var body: some View {
        let toggleAnim = AppleMotion.resolve(AppleMotion.standard, reduceMotion: reduceMotion)
        Button {
            withAnimation(toggleAnim) {
                isOn.toggle()
            }
        } label: {
            HStack(spacing: AppleMetrics.spacingSM) {
                Text(title)
                    .font(.subheadline)
                    .foregroundStyle(isEnabled ? .primary : .secondary)
                    .lineLimit(1)

                Spacer(minLength: 8)

                ZStack(alignment: isOn ? .trailing : .leading) {
                    Capsule()
                        .fill(isOn ? BatteryPalette.chargeGreen : BatteryPalette.switchOff)
                        .frame(width: 36, height: 20)

                    Capsule()
                        .fill(Color.white)
                        .frame(width: isPressing && !reduceMotion ? 18 : 14, height: 14)
                        .shadow(color: Color.black.opacity(0.24), radius: 1.5, x: 0, y: 1)
                        .padding(3)
                }
                .animation(toggleAnim, value: isOn)
                .animation(reduceMotion ? nil : AppleMotion.press, value: isPressing)
            }
            .frame(minHeight: AppleMetrics.minTarget)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!isEnabled)
        .opacity(isEnabled ? 1.0 : 0.48)
        .accessibilityLabel(title)
        .accessibilityValue(isOn ? "On" : "Off")
        .onLongPressGesture(minimumDuration: 0, maximumDistance: 24, pressing: { pressing in
            isPressing = pressing
        }, perform: {})
    }
}

// MARK: - 5. Power-Flow Direction Pulse (Adapter <-> System <-> Battery)

enum PowerFlowDirection: Equatable {
    case charging
    case discharging
    case bypassAC
    case idle
}

struct PowerFlowDirectionPill: View {
    let direction: PowerFlowDirection
    let active: Bool

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var step = 0

    var body: some View {
        let tint: Color
        let symbol: String
        let text: String
        switch direction {
        case .charging:
            tint = BatteryPalette.chargeGreen
            symbol = "chevron.right"
            text = "AC → Battery"
        case .discharging:
            tint = BatteryPalette.dischargeAmber
            symbol = "chevron.left"
            text = "Battery → Mac"
        case .bypassAC:
            tint = BatteryPalette.chargeGreen
            symbol = "chevron.right"
            text = "AC → Mac (bypass)"
        case .idle:
            tint = .secondary
            symbol = "minus"
            text = "Idle"
        }

        let stepAnim = AppleMotion.resolve(Animation.easeOut(duration: 0.22), reduceMotion: reduceMotion)

        return HStack(spacing: 6) {
            Text(text)
                .font(.footnote)
                .foregroundStyle(.secondary)

            Spacer(minLength: 0)

            if direction != .idle {
                HStack(spacing: 1.5) {
                    ForEach(0..<3, id: \.self) { idx in
                        let activeIdx = direction == .discharging ? (2 - step) : step
                        let lit = !reduceMotion && active && (idx == activeIdx)
                        Image(systemName: symbol)
                            .font(.caption.bold())
                            .foregroundStyle(tint.opacity(lit ? 1.0 : 0.28))
                            .scaleEffect(lit ? 1.08 : 0.94)
                            .animation(stepAnim, value: step)
                    }
                }
                .accessibilityHidden(true)
            }
        }
        .task(id: "\(direction)-\(active)-\(reduceMotion)") {
            guard active, !reduceMotion, direction == .charging || direction == .discharging else {
                step = 1
                return
            }
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(380))
                if Task.isCancelled { break }
                step = (step + 1) % 3
            }
        }
    }
}

// MARK: - 6. 5-Step Calibration Progress Stepper

struct CalibrationStepperView: View {
    let phaseKey: String?
    let remainingSecs: Int?
    let active: Bool

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private static let steps: [(key: String, label: String)] = [
        ("charging_to_100_initial", "100%"),
        ("discharging_to_low", "15%"),
        ("charging_to_100_final", "100%"),
        ("holding_at_100", "1h"),
        ("discharging_to_limit", "Limit"),
    ]

    private var currentIndex: Int {
        guard let phaseKey else { return 0 }
        return Self.steps.firstIndex(where: { $0.key == phaseKey }) ?? 0
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 0) {
                ForEach(Array(Self.steps.enumerated()), id: \.offset) { idx, item in
                    let completed = idx < currentIndex
                    let isCurrent = idx == currentIndex

                    VStack(spacing: 4) {
                        ZStack {
                            if isCurrent {
                                StatusBeaconDot(color: BatteryPalette.dischargeAmber, active: active)
                            } else if completed {
                                Circle()
                                    .fill(BatteryPalette.chargeGreen.opacity(0.18))
                                    .frame(width: 14, height: 14)
                                AnimatedCheckmarkShape()
                                    .stroke(
                                        BatteryPalette.chargeGreen,
                                        style: StrokeStyle(lineWidth: 1.8, lineCap: .round, lineJoin: .round)
                                    )
                                    .frame(width: 7, height: 7)
                            } else {
                                Circle()
                                    .fill(BatteryPalette.trackFill)
                                    .frame(width: 10, height: 10)
                            }
                        }
                        .frame(width: 18, height: 18)

                        Text(item.label)
                            .font(.caption)
                            .monospacedDigit()
                            .foregroundStyle(
                                isCurrent
                                    ? BatteryPalette.dischargeAmber
                                    : (completed ? BatteryPalette.chargeGreen : .secondary)
                            )
                    }

                    if idx < Self.steps.count - 1 {
                        Rectangle()
                            .fill(completed ? BatteryPalette.chargeGreen.opacity(0.55) : BatteryPalette.hairline)
                            .frame(height: 1.5)
                            .frame(maxWidth: .infinity)
                            .padding(.bottom, 16)
                            .animation(
                                AppleMotion.resolve(AppleMotion.standard, reduceMotion: reduceMotion),
                                value: currentIndex
                            )
                    }
                }
            }

            if let rem = remainingSecs, rem > 0 {
                Text("\(Int(ceil(Double(rem) / 60.0))) min remaining in balance hold")
                    .font(.footnote)
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 4)
    }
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
        view.wantsLayer = true
        view.layer?.cornerRadius = AppleMetrics.radiusPanel
        view.layer?.masksToBounds = true
        view.maskImage = Self.roundedMaskImage(cornerRadius: AppleMetrics.radiusPanel)
        return view
    }

    func updateNSView(_ nsView: NSVisualEffectView, context: Context) {
        nsView.state = reduceTransparency ? .inactive : .active
        if nsView.maskImage == nil {
            nsView.maskImage = Self.roundedMaskImage(cornerRadius: AppleMetrics.radiusPanel)
        }
    }

    private static func roundedMaskImage(cornerRadius: CGFloat) -> NSImage {
        let edge = cornerRadius * 2 + 2
        let size = NSSize(width: edge, height: edge)
        let image = NSImage(size: size, flipped: false) { rect in
            NSColor.black.setFill()
            NSBezierPath(roundedRect: rect, xRadius: cornerRadius, yRadius: cornerRadius).fill()
            return true
        }
        image.capInsets = NSEdgeInsets(
            top: cornerRadius,
            left: cornerRadius,
            bottom: cornerRadius,
            right: cornerRadius
        )
        image.resizingMode = .stretch
        return image
    }
}
