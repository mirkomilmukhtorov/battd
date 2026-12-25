import AppKit
import SwiftUI

private enum HudSection: Hashable {
    case controls
    case energy
    case schedules
}

struct BatteryHUDView: View {
    @ObservedObject var vm: BatteryViewModel
    @ObservedObject var updater: UpdateManager
    let onClose: () -> Void
    let onTogglePinOnTop: () -> Void
    let onSetPinToMenuBar: (Bool) -> Void

    @State private var expandedSection: HudSection? = nil
    @State private var draftLimit: Double = 80
    @State private var customLimitText: String = "80"
    @State private var isDraggingLimit: Bool = false
    @State private var sliderDetentBucket: Int = 16
    @State private var showCalibrationConfirm = false
    @State private var appeared = false
    @State private var scrollContentHeight: CGFloat = 380
    @Namespace private var presetNamespace
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

    private var maxScrollAreaHeight: CGFloat {
        let visibleH = (NSScreen.main ?? NSScreen.screens.first)?.visibleFrame.height ?? 800
        let maxWindowH = min(720, max(480, floor(visibleH - 80)))
        return max(320, maxWindowH - 110)
    }

    var body: some View {
        let popAnim = AppleMotion.resolve(
            Animation.timingCurve(0.33, 1, 0.68, 1, duration: 0.18),
            reduceMotion: reduceMotion
        )
        let drawerAnim = AppleMotion.resolve(AppleMotion.drawer, reduceMotion: reduceMotion)
        let stdAnim = AppleMotion.resolve(AppleMotion.standard, reduceMotion: reduceMotion)

        ZStack {
            // Static rounded backing layer (flush with NSVisualEffectView mask so corners stay razor-clean)
            if reduceTransparency {
                BatteryPalette.surfaceSolid
            } else {
                NativeHudBackground(reduceTransparency: false)
            }

            // Main HUD shell with xmum-attendance backdrop recess (`scale 0.982`) on modal open
            VStack(alignment: .leading, spacing: 0) {
                VStack(alignment: .leading, spacing: AppleMetrics.spacingSM) {
                    headerRow

                    if updater.phase.isVisible {
                        UpdateBannerView(
                            phase: updater.phase,
                            onApply: { updater.installAvailableUpdate() },
                            onRelaunch: { updater.relaunchApp() },
                            onDismiss: { updater.dismiss() }
                        )
                        .transition(
                            .opacity.combined(with: .scale(scale: 0.985, anchor: .top))
                        )
                    }
                }
                .padding(.horizontal, AppleMetrics.spacingLG)
                .padding(.top, AppleMetrics.spacingLG)
                .padding(.bottom, AppleMetrics.spacingSM)

                ScrollViewReader { scrollProxy in
                    ScrollView(.vertical) {
                        VStack(alignment: .leading, spacing: AppleMetrics.spacingMD) {
                            if let s = vm.status {
                                heroChargeBand(s)
                                hairline
                                powerFlowBand(s)
                                hairline
                                healthAndElectricalBand(s)
                                hairline
                                actionBand(s)
                                disclosuresBand(s)
                            } else if let err = vm.errorMessage {
                                ContentUnavailableView(
                                    "Battery telemetry unavailable",
                                    systemImage: "battery.0percent",
                                    description: Text(err)
                                )
                                .frame(maxWidth: .infinity, minHeight: 180)
                            } else {
                                HStack(spacing: AppleMetrics.spacingSM) {
                                    ProgressView()
                                        .controlSize(.small)
                                    Text("Reading battery telemetry…")
                                        .font(.subheadline)
                                        .foregroundStyle(.secondary)
                                }
                                .frame(maxWidth: .infinity, minHeight: 160)
                            }
                        }
                        .padding(.horizontal, AppleMetrics.spacingLG)
                        .padding(.vertical, 2)
                        .onGeometryChange(for: CGFloat.self) { proxy in
                            ceil(proxy.size.height)
                        } action: { newHeight in
                            if newHeight > 40 {
                                scrollContentHeight = newHeight
                            }
                        }
                    }
                    .scrollIndicators(.hidden)
                    .scrollBounceBehavior(.basedOnSize)
                    .frame(height: min(max(scrollContentHeight, 180), maxScrollAreaHeight))
                    .overlay(alignment: .bottom) {
                        if scrollContentHeight > maxScrollAreaHeight + 4 {
                            LinearGradient(
                                colors: [Color.clear, Color.black.opacity(0.14)],
                                startPoint: .top,
                                endPoint: .bottom
                            )
                            .frame(height: 18)
                            .allowsHitTesting(false)
                        }
                    }
                    .onChange(of: expandedSection) { _, newSection in
                        guard let newSection else { return }
                        Task { @MainActor in
                            try? await Task.sleep(for: .milliseconds(70))
                            withAnimation(stdAnim) {
                                scrollProxy.scrollTo(newSection, anchor: .top)
                            }
                        }
                    }
                }

                if let s = vm.status {
                    hairline
                        .padding(.horizontal, AppleMetrics.spacingLG)
                        .padding(.top, AppleMetrics.spacingXS)

                    footerRow(s)
                        .padding(.horizontal, AppleMetrics.spacingLG)
                        .padding(.top, AppleMetrics.spacingXS)
                        .padding(.bottom, AppleMetrics.spacingMD)
                }
            }
            .scaleEffect(showCalibrationConfirm && !reduceMotion ? 0.982 : 1.0)
            .scaleEffect(appeared || reduceMotion ? 1.0 : 0.975, anchor: .center)
            .opacity(appeared || reduceMotion ? 1.0 : 0.0)
            .animation(popAnim, value: appeared)
            .animation(drawerAnim, value: showCalibrationConfirm)

            // Self-drawing checkmark / error-shake floating toast pill
            if let toast = vm.toastMessage {
                VStack {
                    Spacer()
                    ToastBannerView(message: toast, isError: vm.toastIsError, id: vm.toastID)
                        .padding(.bottom, 16)
                }
                .allowsHitTesting(false)
                .transition(.opacity.combined(with: .scale(scale: 0.95)))
            }

            // Custom calibration confirmation card (triggers backdrop recess cleanly)
            if showCalibrationConfirm {
                calibrationConfirmOverlay
                    .transition(.opacity)
            }
        }
        .frame(width: 356)
        .fixedSize(horizontal: true, vertical: true)
        .clipShape(RoundedRectangle(cornerRadius: AppleMetrics.radiusPanel, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: AppleMetrics.radiusPanel, style: .continuous)
                .strokeBorder(BatteryPalette.hairline, lineWidth: 1)
        }
        .animation(stdAnim, value: vm.toastMessage)
        .animation(drawerAnim, value: showCalibrationConfirm)
        .animation(drawerAnim, value: updater.phase.isVisible)
        .sensoryFeedback(.success, trigger: vm.commandSuccessTick)
        .sensoryFeedback(.selection, trigger: sliderDetentBucket)
        .onChange(of: vm.status?.limit) { _, newLimit in
            guard let newLimit, !isDraggingLimit else { return }
            draftLimit = Double(newLimit)
            customLimitText = "\(newLimit)"
        }
        .onChange(of: vm.isWindowVisible) { _, visible in
            if visible {
                appeared = false
                withAnimation(popAnim) {
                    appeared = true
                }
            } else {
                appeared = false
            }
        }
        .onAppear {
            if let limit = vm.status?.limit {
                draftLimit = Double(limit)
                customLimitText = "\(limit)"
                sliderDetentBucket = limit / 5
            }
            appeared = true
        }
    }

    private var calibrationConfirmOverlay: some View {
        ZStack {
            Color.black.opacity(0.45)
                .onTapGesture { showCalibrationConfirm = false }

            VStack(alignment: .leading, spacing: AppleMetrics.spacingSM) {
                Label("Start battery calibration?", systemImage: "gauge.with.dots.needle.67percent")
                    .font(.headline)
                    .foregroundStyle(.primary)

                Text(
                    "Runs a 5-step cycle: charge to 100%, discharge to 15%, recharge to 100%, hold 1 hour, then return to your charge limit. Keep your charger plugged in."
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

                HStack(spacing: AppleMetrics.spacingXS) {
                    Button("Cancel") {
                        showCalibrationConfirm = false
                    }
                    .buttonStyle(CraftSecondaryButtonStyle())

                    Button("Start calibration") {
                        showCalibrationConfirm = false
                        vm.runCommand("calibrate start")
                    }
                    .buttonStyle(CraftPrimaryButtonStyle())
                }
                .padding(.top, 4)
            }
            .padding(AppleMetrics.spacingMD)
            .background(BatteryPalette.modalSurface, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .strokeBorder(BatteryPalette.hairline, lineWidth: 1)
            }
            .shadow(color: Color.black.opacity(0.32), radius: 22, x: 0, y: 10)
            .padding(AppleMetrics.spacingLG)
        }
    }

    private func toggleSection(_ section: HudSection) {
        let next: HudSection? = (expandedSection == section) ? nil : section
        withAnimation(AppleMotion.resolve(AppleMotion.standard, reduceMotion: reduceMotion)) {
            expandedSection = next
        }
        vm.energyExpanded = (next == .energy)
        vm.schedulesExpanded = (next == .schedules)
        if next == .energy {
            vm.refreshEnergyApps()
        } else if next == .schedules {
            vm.refreshSchedules()
        } else if next == .controls, let limit = vm.status?.limit {
            draftLimit = Double(limit)
            customLimitText = "\(limit)"
        }
    }

    private func commitCustomLimit(_ raw: Int) {
        let clamped = min(max(raw, 20), 100)
        draftLimit = Double(clamped)
        customLimitText = "\(clamped)"
        vm.runCommand("limit \(clamped)")
    }

    // MARK: - Header

    private var headerRow: some View {
        HStack(spacing: AppleMetrics.spacingXS) {
            Label("Battery", systemImage: "bolt.batteryblock.fill")
                .font(.headline)
                .tracking(-0.2)
                .foregroundStyle(.primary)

            Spacer()

            Button {
                onSetPinToMenuBar(!vm.pinToMenuBar)
            } label: {
                Image(systemName: vm.pinToMenuBar ? "menubar.dock.rectangle.badge.record" : "menubar.dock.rectangle")
                    .contentTransition(.symbolEffect(.replace))
            }
            .buttonStyle(CraftIconButtonStyle(active: vm.pinToMenuBar))
            .accessibilityLabel(vm.pinToMenuBar ? "Unpin from menu bar" : "Pin to menu bar")
            .help(vm.pinToMenuBar ? "Unpin from menu bar (⌘M)" : "Pin animated battery icon to menu bar (⌘M)")

            Button {
                onTogglePinOnTop()
            } label: {
                Image(systemName: vm.isPinnedOnTop ? "pin.fill" : "pin")
                    .contentTransition(.symbolEffect(.replace))
            }
            .buttonStyle(CraftIconButtonStyle(active: vm.isPinnedOnTop))
            .accessibilityLabel(vm.isPinnedOnTop ? "Unpin from top" : "Float window on top")
            .help(vm.isPinnedOnTop ? "Disable always-on-top (⌘P)" : "Keep window floating on top (⌘P)")

            Button {
                onClose()
            } label: {
                Image(systemName: "xmark")
            }
            .buttonStyle(CraftIconButtonStyle())
            .accessibilityLabel(vm.pinToMenuBar ? "Hide Battery window" : "Close Battery")
            .help(vm.pinToMenuBar ? "Hide window (menu bar stays active)" : "Close and free RAM (Esc)")
        }
        .padding(.vertical, -8)
    }

    // MARK: - Hero Charge & Precision Limit Gauge

    private func heroChargeBand(_ s: BatteryStatus) -> some View {
        VStack(alignment: .leading, spacing: AppleMetrics.spacingSM) {
            HStack(alignment: .firstTextBaseline, spacing: AppleMetrics.spacingSM) {
                Text("\(s.socPct)%")
                    .font(.largeTitle.bold())
                    .tracking(-0.5)
                    .monospacedDigit()
                    .contentTransition(.numericText())
                    .foregroundStyle(.primary)

                VStack(alignment: .leading, spacing: 2) {
                    Label(s.stateLabel, systemImage: s.stateSymbol)
                        .font(.subheadline.bold())
                        .foregroundStyle(stateTint(s))
                        .contentTransition(.symbolEffect(.replace))

                    Text(heroSubtitle(s))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }

                Spacer(minLength: 0)
            }

            chargeGaugeBar(s)
        }
    }

    private func chargeGaugeBar(_ s: BatteryStatus) -> some View {
        let previewLimit = isDraggingLimit ? Int(draftLimit.rounded()) : s.limit
        let sailingDelta = max(0, s.limit - s.sailingLower)
        let previewSailLower = max(20, previewLimit - sailingDelta)
        let socRatio = min(max(Double(s.socPct) / 100.0, 0.0), 1.0)
        let limitRatio = min(max(Double(previewLimit) / 100.0, 0.0), 1.0)
        let sailLowerRatio = min(max(Double(previewSailLower) / 100.0, 0.0), limitRatio)
        let barColor = stateTint(s)
        let gaugeAnim = AppleMotion.resolve(AppleMotion.standard, reduceMotion: reduceMotion)

        return GeometryReader { geo in
            let w = geo.size.width
            ZStack(alignment: .leading) {
                RoundedRectangle(cornerRadius: AppleMetrics.radiusTrack, style: .continuous)
                    .fill(BatteryPalette.trackFill)

                if s.mode == "normal" && s.sailingEnabled && previewSailLower < previewLimit {
                    Rectangle()
                        .fill(BatteryPalette.chargeGreen.opacity(isDraggingLimit ? 0.28 : 0.18))
                        .frame(width: max(0, (limitRatio - sailLowerRatio) * w))
                        .offset(x: sailLowerRatio * w)
                        .animation(gaugeAnim, value: previewLimit)
                }

                RoundedRectangle(cornerRadius: AppleMetrics.radiusTrack, style: .continuous)
                    .fill(barColor)
                    .overlay {
                        ChargingSheenOverlay(active: s.isCharging && vm.isWindowVisible)
                    }
                    .clipShape(RoundedRectangle(cornerRadius: AppleMetrics.radiusTrack, style: .continuous))
                    .frame(width: max(8, socRatio * w))
                    .animation(gaugeAnim, value: s.socPct)

                if previewLimit < 100 && s.mode == "normal" {
                    Rectangle()
                        .fill(isDraggingLimit ? BatteryPalette.chargeGreen : Color.primary.opacity(0.60))
                        .frame(width: isDraggingLimit ? 3 : 2, height: 14)
                        .offset(x: max(0, min(w - 3, limitRatio * w - 1)))
                        .animation(gaugeAnim, value: previewLimit)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: AppleMetrics.radiusTrack, style: .continuous))
        }
        .frame(height: 10)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Battery charge \(s.socPct) percent, charge limit \(previewLimit) percent")
    }

    // MARK: - Live Power Flow (1-second tabular updates + animated direction pulse)

    private func powerFlowBand(_ s: BatteryStatus) -> some View {
        let direction: PowerFlowDirection
        if s.isCharging {
            direction = .charging
        } else if !s.acPhysicallyConnected || s.smcAdapterEnabled == false {
            direction = .discharging
        } else if s.acPhysicallyConnected {
            direction = .bypassAC
        } else {
            direction = .idle
        }

        return VStack(alignment: .leading, spacing: AppleMetrics.spacingXS) {
            HStack(spacing: AppleMetrics.spacingSM) {
                metricColumn(
                    title: "System",
                    value: formatWatts(s.systemWatts),
                    symbol: "cpu",
                    tint: .primary
                )

                verticalHairline

                metricColumn(
                    title: "Adapter",
                    value: formatWatts(s.adapterWatts),
                    symbol: "powerplug",
                    tint: s.acPhysicallyConnected ? .primary : .secondary
                )

                verticalHairline

                metricColumn(
                    title: "Battery",
                    value: formatSignedWatts(s.batteryWatts),
                    symbol: (s.batteryWatts ?? 0) > 0.1
                        ? "arrow.up.right"
                        : ((s.batteryWatts ?? 0) < -0.1 ? "arrow.down.right" : "minus"),
                    tint: batteryFlowTint(s.batteryWatts)
                )
            }

            PowerFlowDirectionPill(direction: direction, active: vm.isWindowVisible)
        }
    }

    private func metricColumn(title: String, value: String, symbol: String, tint: Color) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Label(title, systemImage: symbol)
                .font(.footnote)
                .foregroundStyle(.secondary)
                .labelStyle(.titleAndIcon)

            Text(value)
                .font(.title3.bold())
                .tracking(-0.2)
                .monospacedDigit()
                .contentTransition(.numericText())
                .foregroundStyle(tint)
                .lineLimit(1)
                .minimumScaleFactor(0.85)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    // MARK: - Maximum Capacity & Electrical Specs

    private func healthAndElectricalBand(_ s: BatteryStatus) -> some View {
        VStack(alignment: .leading, spacing: AppleMetrics.spacingXS) {
            HStack {
                Label("Maximum capacity", systemImage: "heart.fill")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                Spacer()
                Text(String(format: "%.1f%%", s.healthPct))
                    .font(.subheadline.bold())
                    .monospacedDigit()
                    .foregroundStyle(.primary)
                Text("(\(s.maxCapacityMah) / \(s.designCapacityMah) mAh)")
                    .font(.footnote)
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }

            HStack {
                Label("Cycle count", systemImage: "arrow.2.squarepath")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                Spacer()
                Text("\(s.cycleCount)")
                    .font(.subheadline.bold())
                    .monospacedDigit()
                    .foregroundStyle(.primary)
            }

            HStack {
                Label("Temperature", systemImage: "thermometer.medium")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                Spacer()
                Text(s.tempC.map { String(format: "%.1f °C", $0) } ?? "n/a")
                    .font(.subheadline.bold())
                    .monospacedDigit()
                    .foregroundStyle(s.heatPaused ? BatteryPalette.heatOrange : .primary)
                Text(String(format: "· %.2f V", s.voltageV))
                    .font(.footnote)
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }

            if !s.adapterName.trimmingCharacters(in: .whitespaces).isEmpty {
                HStack {
                    Label("Power adapter", systemImage: "cable.connector")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                    Spacer()
                    Text(adapterSummary(s))
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
            }
        }
    }

    // MARK: - Actions (Single Primary Commit + Secondary Controls)

    private func actionBand(_ s: BatteryStatus) -> some View {
        let canControl = s.daemonRunning && !vm.isBusy

        return VStack(alignment: .leading, spacing: AppleMetrics.spacingXS) {
            if s.mode == "calibration" {
                CalibrationStepperView(
                    phaseKey: s.calibrationPhase,
                    remainingSecs: s.calibrationHoldRemainingSecs,
                    active: vm.isWindowVisible
                )

                Button("Stop calibration", systemImage: "stop.fill") {
                    vm.runCommand("calibrate stop")
                }
                .buttonStyle(CraftPrimaryButtonStyle(accent: BatteryPalette.heatOrange))
                .disabled(!canControl)
            } else {
                if s.mode == "topup" {
                    Button("Return to \(s.limit)% limit", systemImage: "checkmark.shield.fill") {
                        vm.runCommand("topup cancel")
                    }
                    .buttonStyle(CraftPrimaryButtonStyle())
                    .disabled(!canControl)
                } else {
                    Button("Top up to 100%", systemImage: "bolt.fill") {
                        vm.runCommand("topup")
                    }
                    .buttonStyle(CraftPrimaryButtonStyle())
                    .disabled(!canControl)
                }

                HStack(spacing: AppleMetrics.spacingXS) {
                    if s.mode == "discharge" {
                        Button("Stop discharge", systemImage: "pause.circle") {
                            vm.runCommand("discharge stop")
                        }
                        .buttonStyle(CraftSecondaryButtonStyle(active: true))
                        .disabled(!canControl)
                    } else {
                        Button("Discharge to \(s.limit)%", systemImage: "arrow.down.circle") {
                            vm.runCommand("discharge \(s.limit)")
                        }
                        .buttonStyle(CraftSecondaryButtonStyle())
                        .disabled(!canControl || !s.acPhysicallyConnected || s.socPct <= s.limit)
                    }

                    Button("Calibrate…", systemImage: "gauge.with.dots.needle.67percent") {
                        showCalibrationConfirm = true
                    }
                    .buttonStyle(CraftSecondaryButtonStyle())
                    .disabled(!canControl || !s.acPhysicallyConnected)
                }
            }
        }
    }

    // MARK: - Collapsible Pro Disclosures (0 CPU/RAM cost when collapsed)

    private func disclosuresBand(_ s: BatteryStatus) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            controlsDisclosure(s)
                .id(HudSection.controls)
            hairline
            energyAppsDisclosure()
                .id(HudSection.energy)
            hairline
            schedulesDisclosure(s)
                .id(HudSection.schedules)
        }
    }

    private func controlsDisclosure(_ s: BatteryStatus) -> some View {
        let canControl = s.daemonRunning && !vm.isBusy
        let isOpen = expandedSection == .controls
        let shownLimit = isDraggingLimit ? Int(draftLimit.rounded()) : s.limit

        return VStack(alignment: .leading, spacing: AppleMetrics.spacingXS) {
            disclosureHeader(
                title: "Limit, Low Power & protections",
                symbol: "slider.horizontal.3",
                badge: s.lowPowerMode == true ? "LPM" : "\(s.limit)%",
                isExpanded: isOpen
            ) {
                toggleSection(.controls)
            }

            if isOpen {
                VStack(alignment: .leading, spacing: AppleMetrics.spacingXS) {
                    // Custom charge limit (20%–100%): slider + direct numeric input + 1% stepper
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: AppleMetrics.spacingXS) {
                            Text("Charge limit")
                                .font(.subheadline.bold())
                                .foregroundStyle(.primary)

                            Spacer()

                            Button("Decrease limit", systemImage: "minus") {
                                commitCustomLimit(shownLimit - 1)
                            }
                            .labelStyle(.iconOnly)
                            .buttonStyle(CraftIconButtonStyle())
                            .disabled(!canControl || shownLimit <= 20)

                            TextField("80", text: $customLimitText)
                                .textFieldStyle(.roundedBorder)
                                .font(.subheadline.bold())
                                .monospacedDigit()
                                .multilineTextAlignment(.center)
                                .frame(width: 48)
                                .disabled(!canControl)
                                .accessibilityLabel("Custom charge limit percentage")
                                .onSubmit {
                                    if let val = Int(customLimitText.trimmingCharacters(in: .whitespaces)) {
                                        commitCustomLimit(val)
                                    } else {
                                        customLimitText = "\(s.limit)"
                                    }
                                }

                            Text("%")
                                .font(.subheadline)
                                .foregroundStyle(.secondary)

                            Button("Increase limit", systemImage: "plus") {
                                commitCustomLimit(shownLimit + 1)
                            }
                            .labelStyle(.iconOnly)
                            .buttonStyle(CraftIconButtonStyle())
                            .disabled(!canControl || shownLimit >= 100)
                        }

                        Slider(
                            value: $draftLimit,
                            in: 20...100,
                            step: 1,
                            onEditingChanged: { editing in
                                isDraggingLimit = editing
                                let rounded = Int(draftLimit.rounded())
                                customLimitText = "\(rounded)"
                                if !editing && rounded != s.limit {
                                    commitCustomLimit(rounded)
                                }
                            }
                        )
                        .onChange(of: draftLimit) { _, newVal in
                            guard isDraggingLimit else { return }
                            let rounded = Int(newVal.rounded())
                            customLimitText = "\(rounded)"
                            let bucket = rounded / 5
                            if bucket != sliderDetentBucket {
                                sliderDetentBucket = bucket
                            }
                        }
                        .tint(BatteryPalette.actionAccent)
                        .disabled(!canControl)
                        .accessibilityLabel("Charge limit slider")
                    }

                    // Quick presets with sliding matchedGeometryEffect thumb
                    HStack(spacing: 4) {
                        ForEach([60, 70, 80, 90], id: \.self) { pct in
                            let isActive = s.limit == pct && s.mode == "normal"
                            Button {
                                commitCustomLimit(pct)
                            } label: {
                                Text("\(pct)%")
                                    .font(.subheadline.bold())
                                    .monospacedDigit()
                                    .frame(maxWidth: .infinity, minHeight: AppleMetrics.minTarget)
                                    .foregroundStyle(isActive ? BatteryPalette.chargeGreen : .primary)
                                    .background {
                                        if isActive {
                                            RoundedRectangle(cornerRadius: AppleMetrics.radiusControl, style: .continuous)
                                                .fill(BatteryPalette.chargeGreen.opacity(0.14))
                                                .overlay {
                                                    RoundedRectangle(cornerRadius: AppleMetrics.radiusControl, style: .continuous)
                                                        .strokeBorder(BatteryPalette.chargeGreen.opacity(0.35), lineWidth: 1)
                                                }
                                                .matchedGeometryEffect(id: "limitPresetThumb", in: presetNamespace)
                                        }
                                    }
                                    .contentShape(RoundedRectangle(cornerRadius: AppleMetrics.radiusControl, style: .continuous))
                            }
                            .buttonStyle(.plain)
                            .disabled(!canControl)
                        }
                    }
                    .padding(3)
                    .background(BatteryPalette.trackFill, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .animation(
                        AppleMotion.resolve(AppleMotion.standard, reduceMotion: reduceMotion),
                        value: s.limit
                    )

                    VStack(alignment: .leading, spacing: 2) {
                        toggleRow(
                            title: "Pin animated icon to menu bar",
                            isOn: vm.pinToMenuBar,
                            enabled: true
                        ) { next in
                            onSetPinToMenuBar(next)
                        }

                        toggleRow(
                            title: "Low Power Mode",
                            isOn: s.lowPowerMode ?? false,
                            enabled: canControl
                        ) { next in
                            vm.runCommand(next ? "lowpower on" : "lowpower off")
                        }

                        toggleRow(
                            title: "Auto-discharge above limit",
                            isOn: s.autoDischarge,
                            enabled: canControl
                        ) { next in
                            vm.runCommand(next ? "discharge auto on" : "discharge auto off")
                        }

                        toggleRow(
                            title: "Sailing mode (\(s.sailingLower)–\(s.limit)%)",
                            isOn: s.sailingEnabled,
                            enabled: canControl
                        ) { next in
                            vm.runCommand(next ? "sailing on" : "sailing off")
                        }

                        toggleRow(
                            title: String(format: "Heat protection (%.0f °C)", s.maxTempC),
                            isOn: s.heatProtectionEnabled,
                            enabled: canControl
                        ) { next in
                            vm.runCommand(next ? "heat on" : "heat off")
                        }

                        toggleRow(
                            title: "Allow clamshell discharge",
                            isOn: s.allowDischargeInClamshell ?? true,
                            enabled: canControl
                        ) { next in
                            vm.runCommand(next ? "clamshell on" : "clamshell off")
                        }

                        toggleRow(
                            title: "Keep awake during calibration",
                            isOn: s.preventSleepDuringCalibration ?? true,
                            enabled: canControl
                        ) { next in
                            vm.runCommand(next ? "preventsleep on" : "preventsleep off")
                        }
                    }
                }
                .padding(.bottom, AppleMetrics.spacingSM)
                .transition(.opacity.combined(with: .scale(scale: 0.985, anchor: .top)))
            }
        }
    }

    private func energyAppsDisclosure() -> some View {
        let isOpen = expandedSection == .energy
        return VStack(alignment: .leading, spacing: AppleMetrics.spacingXS) {
            disclosureHeader(
                title: "Apps using significant energy",
                symbol: "flame",
                badge: isOpen && !vm.topEnergyApps.isEmpty ? "\(vm.topEnergyApps.count)" : nil,
                isExpanded: isOpen
            ) {
                toggleSection(.energy)
            }

            if isOpen {
                VStack(alignment: .leading, spacing: 6) {
                    if vm.topEnergyApps.isEmpty {
                        Text("No high-energy apps detected.")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(vm.topEnergyApps) { app in
                            HStack(spacing: AppleMetrics.spacingXS) {
                                Text(app.name)
                                    .font(.subheadline)
                                    .foregroundStyle(.primary)
                                    .lineLimit(1)
                                Spacer()
                                Text(String(format: "%.1f%% · %d MB", app.cpuPct, app.memoryMB))
                                    .font(.footnote)
                                    .monospacedDigit()
                                    .foregroundStyle(.secondary)
                                Button("Quit") {
                                    vm.quitApp(app)
                                }
                                .buttonStyle(.bordered)
                                .controlSize(.small)
                                .accessibilityLabel("Quit \(app.name)")
                            }
                        }
                    }
                }
                .padding(.bottom, AppleMetrics.spacingSM)
                .transition(.opacity.combined(with: .scale(scale: 0.985, anchor: .top)))
            }
        }
    }

    private func schedulesDisclosure(_ s: BatteryStatus) -> some View {
        let canControl = s.daemonRunning && !vm.isBusy
        let count = s.schedulesCount ?? vm.schedules.count
        let isOpen = expandedSection == .schedules
        return VStack(alignment: .leading, spacing: AppleMetrics.spacingXS) {
            disclosureHeader(
                title: "Schedules",
                symbol: "calendar.badge.clock",
                badge: count > 0 ? "\(count)" : nil,
                isExpanded: isOpen
            ) {
                toggleSection(.schedules)
            }

            if isOpen {
                VStack(alignment: .leading, spacing: AppleMetrics.spacingXS) {
                    if vm.schedules.isEmpty {
                        Text("No schedules configured yet.")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                    } else {
                        ForEach(vm.schedules) { sched in
                            HStack(spacing: AppleMetrics.spacingXS) {
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(sched.label)
                                        .font(.subheadline)
                                        .foregroundStyle(.primary)
                                    Text("\(sched.days) · \(sched.time)")
                                        .font(.footnote)
                                        .monospacedDigit()
                                        .foregroundStyle(.secondary)
                                }
                                Spacer()
                                Button("Remove schedule", systemImage: "trash") {
                                    vm.runCommand("schedule remove \(sched.id)")
                                }
                                .labelStyle(.iconOnly)
                                .buttonStyle(CraftIconButtonStyle())
                                .disabled(!canControl)
                            }
                        }
                    }

                    HStack(spacing: AppleMetrics.spacingXS) {
                        Button("Weekdays 07:30 Top up", systemImage: "plus") {
                            vm.runCommand("schedule add weekdays 07:30 topup")
                        }
                        .buttonStyle(CraftSecondaryButtonStyle())
                        .disabled(!canControl)

                        Button("Daily 22:00 80%", systemImage: "plus") {
                            vm.runCommand("schedule add daily 22:00 limit:80")
                        }
                        .buttonStyle(CraftSecondaryButtonStyle())
                        .disabled(!canControl)
                    }
                }
                .padding(.bottom, AppleMetrics.spacingSM)
                .transition(.opacity.combined(with: .scale(scale: 0.985, anchor: .top)))
            }
        }
    }

    private func disclosureHeader(
        title: String,
        symbol: String,
        badge: String?,
        isExpanded: Bool,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: AppleMetrics.spacingXS) {
                Label(title, systemImage: symbol)
                    .font(.subheadline.bold())
                    .foregroundStyle(.primary)
                Spacer()
                if let badge {
                    Text(badge)
                        .font(.caption.bold())
                        .monospacedDigit()
                        .foregroundStyle(BatteryPalette.chargeGreen)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(BatteryPalette.chargeGreen.opacity(0.14), in: Capsule())
                }
                Image(systemName: isExpanded ? "chevron.up" : "chevron.down")
                    .font(.footnote.bold())
                    .foregroundStyle(.secondary)
            }
            .frame(minHeight: AppleMetrics.minTarget)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func toggleRow(
        title: String,
        isOn: Bool,
        enabled: Bool,
        onChange: @escaping (Bool) -> Void
    ) -> some View {
        CraftToggleSwitch(
            title: title,
            isOn: Binding(
                get: { isOn },
                set: { onChange($0) }
            ),
            isEnabled: enabled
        )
    }

    // MARK: - Footer

    private func footerRow(_ s: BatteryStatus) -> some View {
        HStack(spacing: 4) {
            StatusBeaconDot(
                color: s.daemonRunning ? BatteryPalette.chargeGreen : BatteryPalette.dischargeAmber,
                active: s.daemonRunning && vm.isWindowVisible
            )

            Text(
                s.daemonRunning
                    ? (s.dryRun
                        ? "battd dry-run · \(s.smcChargeMode)"
                        : "battd active · \(s.smcChargeMode)")
                    : "Read-only preview — run sudo install.sh"
            )
            .font(.footnote)
            .foregroundStyle(.secondary)
            .lineLimit(1)

            Spacer()

            Button("Check for updates") {
                updater.checkForUpdates(userInitiated: true)
            }
            .buttonStyle(.plain)
            .font(.footnote)
            .foregroundStyle(.secondary)
            .help("Check GitHub Releases for a newer version (⌘U)")
        }
    }

    // MARK: - Helpers

    private var hairline: some View {
        Rectangle()
            .fill(BatteryPalette.hairline)
            .frame(height: 1)
    }

    private var verticalHairline: some View {
        Rectangle()
            .fill(BatteryPalette.hairline)
            .frame(width: 1, height: 34)
    }

    private func stateTint(_ s: BatteryStatus) -> Color {
        if s.heatPaused {
            return BatteryPalette.heatOrange
        }
        if s.mode == "calibration" || s.smcAdapterEnabled == false {
            return BatteryPalette.dischargeAmber
        }
        if s.isCharging || s.acPhysicallyConnected {
            return BatteryPalette.chargeGreen
        }
        return s.socPct <= 20 ? BatteryPalette.heatOrange : .primary
    }

    private func batteryFlowTint(_ watts: Double?) -> Color {
        guard let w = watts else { return .secondary }
        if w > 0.1 { return BatteryPalette.chargeGreen }
        if w < -0.1 { return BatteryPalette.dischargeAmber }
        return .secondary
    }

    private func heroSubtitle(_ s: BatteryStatus) -> String {
        if let eta = s.etaLabel {
            return eta
        }
        switch s.mode {
        case "topup":
            return "Top up to 100% · resets on unplug"
        case "discharge":
            return "Discharging toward \(s.dischargeTarget ?? s.limit)%"
        case "calibration":
            return s.calibrationStep ?? "Calibrating battery"
        default:
            if s.sailingEnabled {
                return "Limit \(s.limit)% · sailing \(s.sailingLower)–\(s.limit)%"
            }
            return "Charge limit \(s.limit)%"
        }
    }

    private func adapterSummary(_ s: BatteryStatus) -> String {
        let clean = s.adapterName.trimmingCharacters(in: .whitespacesAndNewlines)
        if let rated = s.adapterRatedWatts {
            return "\(clean) (\(rated)W)"
        }
        return clean
    }

    private func formatWatts(_ w: Double?) -> String {
        guard let w else { return "n/a" }
        return String(format: "%.1f W", w)
    }

    private func formatSignedWatts(_ w: Double?) -> String {
        guard let w else { return "n/a" }
        if abs(w) < 0.05 { return "0.0 W" }
        return String(format: "%+.1f W", w)
    }
}
