import AppKit
import Foundation
import SwiftUI

enum UpdatePhase: Equatable {
    case hidden
    case checking
    case available(version: String, downloadURL: URL, releaseURL: URL)
    case downloading(version: String, progress: Double)
    case installing(version: String)
    case readyToRelaunch(version: String)
    case upToDate(version: String)
    case error(message: String)

    var isVisible: Bool {
        self != .hidden
    }
}

private struct GitHubRelease: Decodable {
    struct Asset: Decodable {
        let name: String
        let browserDownloadURL: URL

        enum CodingKeys: String, CodingKey {
            case name
            case browserDownloadURL = "browser_download_url"
        }
    }

    let tagName: String
    let htmlURL: URL
    let assets: [Asset]

    enum CodingKeys: String, CodingKey {
        case tagName = "tag_name"
        case htmlURL = "html_url"
        case assets
    }
}

@MainActor
final class UpdateManager: ObservableObject {
    @Published private(set) var phase: UpdatePhase = .hidden

    private static let latestReleaseAPI = URL(
        string: "https://api.github.com/repos/mirkomilmukhtorov/battd/releases/latest"
    )!
    private static let lastCheckKey = "battdLastUpdateCheckUnix"

    private var dismissTask: Task<Void, Never>?

    var currentVersion: String {
        (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String) ?? "0.2.0"
    }

    func checkIfStale() {
        let now = Date().timeIntervalSince1970
        let last = UserDefaults.standard.double(forKey: Self.lastCheckKey)
        // Check lazily at most once every 6 hours on open (0 background network when closed).
        guard now - last >= 6 * 3600 else { return }
        checkForUpdates(userInitiated: false)
    }

    func checkForUpdates(userInitiated: Bool) {
        dismissTask?.cancel()
        if userInitiated {
            phase = .checking
        }

        let current = currentVersion
        let startedAt = ContinuousClock.now
        Task { [weak self] in
            var req = URLRequest(url: Self.latestReleaseAPI)
            req.timeoutInterval = 8
            req.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
            req.setValue("battd-hud/\(current)", forHTTPHeaderField: "User-Agent")

            do {
                let (data, response) = try await URLSession.shared.data(for: req)
                if let http = response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
                    throw URLError(.badServerResponse)
                }
                let release = try JSONDecoder().decode(GitHubRelease.self, from: data)
                UserDefaults.standard.set(Date().timeIntervalSince1970, forKey: Self.lastCheckKey)

                if userInitiated {
                    let elapsed = ContinuousClock.now - startedAt
                    if elapsed < .milliseconds(420) {
                        try? await Task.sleep(for: .milliseconds(420) - elapsed)
                    }
                }

                guard let self else { return }
                let latest = release.tagName.trimmingCharacters(in: CharacterSet(charactersIn: "vV"))
                if Self.isNewer(latest: latest, current: current),
                   let asset = release.assets.first(where: { $0.name.hasSuffix(".tar.gz") })
                {
                    self.phase = .available(
                        version: latest,
                        downloadURL: asset.browserDownloadURL,
                        releaseURL: release.htmlURL
                    )
                } else if userInitiated {
                    self.phase = .upToDate(version: current)
                    self.scheduleAutoDismiss(after: 2.6)
                }
            } catch {
                guard let self else { return }
                if userInitiated {
                    self.phase = .error(message: "Update check failed")
                    self.scheduleAutoDismiss(after: 3.2)
                }
            }
        }
    }

    func installAvailableUpdate() {
        guard case .available(let version, let downloadURL, let releaseURL) = phase else { return }
        dismissTask?.cancel()
        phase = .downloading(version: version, progress: 0.0)

        Task { [weak self] in
            guard let manager = self else { return }
            do {
                let archiveURL = try await Self.downloadWithProgress(from: downloadURL) { [weak manager] frac in
                    Task { @MainActor [weak manager] in
                        manager?.phase = .downloading(version: version, progress: frac)
                    }
                }
                manager.phase = .installing(version: version)

                let installedSelf = try await Task.detached(priority: .userInitiated) {
                    try Self.extractAndSwapBatteryApp(archiveURL: archiveURL)
                }.value

                if installedSelf {
                    manager.phase = .readyToRelaunch(version: version)
                } else {
                    NSWorkspace.shared.open(releaseURL)
                    manager.phase = .error(message: "Opened release page (run sudo install.sh)")
                    manager.scheduleAutoDismiss(after: 4.0)
                }
            } catch {
                manager.phase = .error(message: "Download failed")
                manager.scheduleAutoDismiss(after: 3.5)
            }
        }
    }

    func relaunchApp() {
        let appURL = Bundle.main.bundleURL
        let config = NSWorkspace.OpenConfiguration()
        config.createsNewApplicationInstance = true
        NSWorkspace.shared.openApplication(at: appURL, configuration: config) { _, _ in
            Task { @MainActor in
                NSApp.terminate(nil)
            }
        }
    }

    func dismiss() {
        dismissTask?.cancel()
        phase = .hidden
    }

    private func scheduleAutoDismiss(after seconds: Double) {
        dismissTask?.cancel()
        dismissTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(seconds))
            guard let self, !Task.isCancelled else { return }
            self.phase = .hidden
        }
    }

    static func isNewer(latest: String, current: String) -> Bool {
        let l = latest.split(separator: ".").compactMap { Int($0) }
        let c = current.split(separator: ".").compactMap { Int($0) }
        let count = max(l.count, c.count)
        for i in 0..<count {
            let lv = i < l.count ? l[i] : 0
            let cv = i < c.count ? c[i] : 0
            if lv != cv { return lv > cv }
        }
        return false
    }

    private nonisolated static func downloadWithProgress(
        from url: URL,
        onProgress: @escaping @Sendable (Double) -> Void
    ) async throws -> URL {
        let (bytes, response) = try await URLSession.shared.bytes(from: url)
        let expected = max(1, response.expectedContentLength)
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("battd-update-\(UUID().uuidString).tar.gz")
        FileManager.default.createFile(atPath: tmp.path, contents: nil)
        let handle = try FileHandle(forWritingTo: tmp)
        defer { try? handle.close() }

        var chunk = Data()
        chunk.reserveCapacity(32_768)
        var received: Int64 = 0

        for try await byte in bytes {
            chunk.append(byte)
            received += 1
            if chunk.count >= 32_768 {
                try handle.write(contentsOf: chunk)
                chunk.removeAll(keepingCapacity: true)
                onProgress(min(1.0, Double(received) / Double(expected)))
            }
        }
        if !chunk.isEmpty {
            try handle.write(contentsOf: chunk)
            onProgress(1.0)
        }
        return tmp
    }

    private nonisolated static func extractAndSwapBatteryApp(archiveURL: URL) throws -> Bool {
        let fm = FileManager.default
        let extractDir = fm.temporaryDirectory
            .appendingPathComponent("battd-extract-\(UUID().uuidString)", isDirectory: true)
        defer {
            try? fm.removeItem(at: archiveURL)
            try? fm.removeItem(at: extractDir)
        }
        try fm.createDirectory(at: extractDir, withIntermediateDirectories: true)

        let tar = Process()
        tar.executableURL = URL(fileURLWithPath: "/usr/bin/tar")
        tar.arguments = ["-xzf", archiveURL.path, "-C", extractDir.path]
        try tar.run()
        tar.waitUntilExit()
        guard tar.terminationStatus == 0 else { return false }

        guard let topEntries = try? fm.contentsOfDirectory(at: extractDir, includingPropertiesForKeys: nil),
              let pkgDir = topEntries.first
        else { return false }

        let candidates = [
            pkgDir.appendingPathComponent("Battery.app"),
            pkgDir.appendingPathComponent("macos-hud/build/Battery.app"),
            extractDir.appendingPathComponent("Battery.app"),
        ]
        guard let newApp = candidates.first(where: { fm.fileExists(atPath: $0.path) }) else {
            return false
        }

        let destApp = URL(fileURLWithPath: "/Applications/Battery.app")
        guard fm.isWritableFile(atPath: destApp.path) || fm.isWritableFile(atPath: "/Applications") else {
            return false
        }

        if fm.fileExists(atPath: destApp.path) {
            _ = try fm.replaceItemAt(destApp, withItemAt: newApp)
        } else {
            try fm.copyItem(at: newApp, to: destApp)
        }
        return true
    }
}

// MARK: - xmum-attendance Concentric Animated Update Disc & Banner

struct UpdateBannerView: View {
    let phase: UpdatePhase
    let onApply: () -> Void
    let onRelaunch: () -> Void
    let onDismiss: () -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var ringAngle: Double = 0
    @State private var arrowFloat = false
    @State private var installBreathe = false
    @State private var rippleExpanded = false
    @State private var checkDraw: CGFloat = 0
    @State private var errorShake: CGFloat = 0

    var body: some View {
        let isError: Bool = {
            if case .error = phase { return true }
            return false
        }()
        let accent = isError ? BatteryPalette.heatOrange : BatteryPalette.chargeGreen

        VStack(alignment: .leading, spacing: AppleMetrics.spacingXS) {
            HStack(spacing: 10) {
                updateDisc(accent: accent, isError: isError)

                VStack(alignment: .leading, spacing: 1) {
                    Text(titleText)
                        .font(.subheadline.bold())
                        .monospacedDigit()
                        .foregroundStyle(accent)
                        .lineLimit(1)

                    if let sub = subtitleText {
                        Text(sub)
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                trailingAction
            }

            if case .downloading(_, let progress) = phase {
                GeometryReader { geo in
                    ZStack(alignment: .leading) {
                        Capsule().fill(BatteryPalette.trackFill)
                        Capsule()
                            .fill(BatteryPalette.chargeGreen)
                            .overlay {
                                ChargingSheenOverlay(active: true)
                            }
                            .clipShape(Capsule())
                            .frame(width: max(8, geo.size.width * min(1, max(0, progress))))
                            .animation(
                                AppleMotion.resolve(AppleMotion.standard, reduceMotion: reduceMotion),
                                value: progress
                            )
                    }
                }
                .frame(height: 5)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .background(accent.opacity(0.09), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(accent.opacity(0.24), lineWidth: 1)
        }
        .modifier(HorizontalShakeEffect(animatableData: errorShake))
        .onAppear { syncAnimations() }
        .onChange(of: animationKind) { _, _ in syncAnimations() }
    }

    private enum AnimKind: Equatable {
        case idle, checkingOrDownloading, installing, done, error
    }

    private var animationKind: AnimKind {
        switch phase {
        case .checking, .downloading: return .checkingOrDownloading
        case .installing: return .installing
        case .upToDate, .readyToRelaunch: return .done
        case .error: return .error
        case .hidden, .available: return .idle
        }
    }

    private func updateDisc(accent: Color, isError: Bool) -> some View {
        let showRing: Bool
        let indeterminate: Bool
        let progress: Double
        switch phase {
        case .checking, .installing:
            showRing = true
            indeterminate = true
            progress = 0.28
        case .downloading(_, let p):
            showRing = true
            indeterminate = p <= 0.02
            progress = max(0.08, p)
        default:
            showRing = false
            indeterminate = false
            progress = 0
        }

        let isDone: Bool = {
            switch phase {
            case .upToDate, .readyToRelaunch: return true
            default: return false
            }
        }()
        let isDownload: Bool = {
            switch phase {
            case .checking, .downloading: return true
            default: return false
            }
        }()
        let isInstall: Bool = {
            if case .installing = phase { return true }
            return false
        }()
        let isAvailable: Bool = {
            if case .available = phase { return true }
            return false
        }()

        let blurAnim = AppleMotion.resolve(AppleMotion.standard, reduceMotion: reduceMotion)
        let rippleAnim = Animation.timingCurve(0.33, 1, 0.68, 1, duration: 0.56)

        return ZStack {
            // Completion ripple (`updRippleOut`: scale 0.92 -> 1.32, opacity 0.45 -> 0)
            if isDone && !reduceMotion {
                Circle()
                    .strokeBorder(accent, lineWidth: 1.5)
                    .scaleEffect(rippleExpanded ? 1.34 : 0.92)
                    .opacity(rippleExpanded ? 0.0 : 0.48)
                    .animation(rippleAnim, value: rippleExpanded)
            }

            // Concentric circular disc
            Circle()
                .fill(BatteryPalette.modalSurface.opacity(0.92))
                .overlay {
                    Circle().strokeBorder(accent.opacity(showRing ? 0.16 : 0.30), lineWidth: 1)
                }

            // Progress / spinning ring (`updRingSpin`)
            if showRing {
                Circle()
                    .stroke(accent.opacity(0.18), lineWidth: 2)
                Circle()
                    .trim(from: 0, to: indeterminate ? 0.28 : progress)
                    .stroke(accent, style: StrokeStyle(lineWidth: 2.2, lineCap: .round))
                    .rotationEffect(.degrees(indeterminate && !reduceMotion ? ringAngle : -90))
            }

            // Contextual Apple-Craft blur-scale icon crossfades
            Image(systemName: "arrow.down.circle")
                .font(.subheadline.bold())
                .foregroundStyle(accent)
                .opacity(isAvailable ? 1 : 0)
                .scaleEffect(isAvailable ? 1 : 0.35)
                .blur(radius: isAvailable ? 0 : 3)
                .animation(blurAnim, value: isAvailable)

            Image(systemName: "arrow.down")
                .font(.subheadline.bold())
                .foregroundStyle(accent)
                .offset(y: isDownload && !reduceMotion ? (arrowFloat ? 1.8 : -1.5) : 0)
                .opacity(isDownload ? (arrowFloat ? 1.0 : 0.78) : 0)
                .scaleEffect(isDownload ? 1 : 0.35)
                .blur(radius: isDownload ? 0 : 3)
                .animation(blurAnim, value: isDownload)

            Image(systemName: "shippingbox.fill")
                .font(.footnote.bold())
                .foregroundStyle(accent)
                .scaleEffect(isInstall ? (installBreathe && !reduceMotion ? 1.05 : 0.95) : 0.35)
                .opacity(isInstall ? 1 : 0)
                .blur(radius: isInstall ? 0 : 3)
                .animation(blurAnim, value: isInstall)

            AnimatedCheckmarkShape()
                .trim(from: 0, to: isDone ? (reduceMotion ? 1.0 : checkDraw) : 0)
                .stroke(accent, style: StrokeStyle(lineWidth: 2.2, lineCap: .round, lineJoin: .round))
                .frame(width: 13, height: 13)
                .opacity(isDone ? 1 : 0)
                .animation(blurAnim, value: isDone)

            Image(systemName: "exclamationmark")
                .font(.subheadline.bold())
                .foregroundStyle(accent)
                .opacity(isError ? 1 : 0)
                .scaleEffect(isError ? 1 : 0.35)
                .blur(radius: isError ? 0 : 3)
                .animation(blurAnim, value: isError)
        }
        .frame(width: 34, height: 34)
    }

    @ViewBuilder
    private var trailingAction: some View {
        switch phase {
        case .available:
            Button("Update") {
                onApply()
            }
            .buttonStyle(.borderedProminent)
            .tint(BatteryPalette.actionAccent)
            .controlSize(.small)
        case .readyToRelaunch:
            Button("Relaunch") {
                onRelaunch()
            }
            .buttonStyle(.borderedProminent)
            .tint(BatteryPalette.actionAccent)
            .controlSize(.small)
        case .error:
            Button("Dismiss", systemImage: "xmark") {
                onDismiss()
            }
            .labelStyle(.iconOnly)
            .buttonStyle(CraftIconButtonStyle())
        default:
            EmptyView()
        }
    }

    private var titleText: String {
        switch phase {
        case .hidden: return ""
        case .checking: return "Checking for updates…"
        case .available(let v, _, _): return "Update v\(v) available"
        case .downloading(let v, let p): return "Downloading v\(v) · \(Int((p * 100).rounded()))%"
        case .installing(let v): return "Installing v\(v)…"
        case .readyToRelaunch(let v): return "Updated to v\(v)"
        case .upToDate(let v): return "Up to date · v\(v)"
        case .error(let msg): return msg
        }
    }

    private var subtitleText: String? {
        switch phase {
        case .available: return "Includes Battery.app & battd release"
        case .readyToRelaunch: return "Relaunch Battery.app to apply"
        default: return nil
        }
    }

    private func syncAnimations() {
        if reduceMotion {
            checkDraw = 1.0
            return
        }
        switch animationKind {
        case .checkingOrDownloading:
            ringAngle = -90
            withAnimation(.linear(duration: 1.15).repeatForever(autoreverses: false)) {
                ringAngle = 270
            }
            arrowFloat = false
            withAnimation(.timingCurve(0.4, 0, 0.6, 1, duration: 1.35).repeatForever(autoreverses: true)) {
                arrowFloat = true
            }
        case .installing:
            ringAngle = -90
            withAnimation(.linear(duration: 1.15).repeatForever(autoreverses: false)) {
                ringAngle = 270
            }
            installBreathe = false
            withAnimation(.timingCurve(0.4, 0, 0.6, 1, duration: 1.7).repeatForever(autoreverses: true)) {
                installBreathe = true
            }
        case .done:
            withAnimation(nil) {
                ringAngle = -90
                arrowFloat = false
                installBreathe = false
            }
            rippleExpanded = false
            checkDraw = 0
            withAnimation(.timingCurve(0.33, 1, 0.68, 1, duration: 0.56).delay(0.04)) {
                rippleExpanded = true
            }
            withAnimation(.easeOut(duration: 0.36).delay(0.06)) {
                checkDraw = 1.0
            }
        case .error:
            withAnimation(nil) {
                ringAngle = -90
                arrowFloat = false
                installBreathe = false
            }
            errorShake = 0
            withAnimation(.easeOut(duration: 0.32)) {
                errorShake = 1.0
            }
        case .idle:
            withAnimation(nil) {
                ringAngle = -90
                arrowFloat = false
                installBreathe = false
            }
        }
    }
}
