import AppKit
import Darwin
import Foundation

struct BatteryStatus: Codable, Sendable, Equatable {
    let daemonRunning: Bool
    let dryRun: Bool
    let socPct: Int
    let rawCapacityMah: Int
    let maxCapacityMah: Int
    let designCapacityMah: Int
    let healthPct: Double
    let cycleCount: Int
    let isCharging: Bool
    let fullyCharged: Bool
    let externalConnected: Bool
    let acPhysicallyConnected: Bool
    let clamshellClosed: Bool?
    let timeToFullMin: Int?
    let timeToEmptyMin: Int?
    let lowPowerMode: Bool?
    let autoLowPowerBelowPct: Int?
    let allowDischargeInClamshell: Bool?
    let preventSleepDuringCalibration: Bool?
    let sleepPrevented: Bool?
    let schedulesCount: Int?
    let voltageV: Double
    let amperageA: Double
    let tempC: Double?
    let systemWatts: Double?
    let adapterWatts: Double?
    let batteryWatts: Double?
    let adapterRatedWatts: Int?
    let adapterName: String
    let smcChargingEnabled: Bool?
    let smcAdapterEnabled: Bool?
    let smcChargeMode: String
    let smcMagsafeLed: String
    let mode: String
    let limit: Int
    let sailingEnabled: Bool
    let sailingLower: Int
    let autoDischarge: Bool
    let heatProtectionEnabled: Bool
    let maxTempC: Double
    let heatPaused: Bool
    let sailingHolding: Bool
    let dischargeTarget: Int?
    let calibrationPhase: String?
    let calibrationStep: String?
    let calibrationHoldRemainingSecs: Int?
    let reason: String

    enum CodingKeys: String, CodingKey {
        case daemonRunning = "daemon_running"
        case dryRun = "dry_run"
        case socPct = "soc_pct"
        case rawCapacityMah = "raw_capacity_mah"
        case maxCapacityMah = "max_capacity_mah"
        case designCapacityMah = "design_capacity_mah"
        case healthPct = "health_pct"
        case cycleCount = "cycle_count"
        case isCharging = "is_charging"
        case fullyCharged = "fully_charged"
        case externalConnected = "external_connected"
        case acPhysicallyConnected = "ac_physically_connected"
        case clamshellClosed = "clamshell_closed"
        case timeToFullMin = "time_to_full_min"
        case timeToEmptyMin = "time_to_empty_min"
        case lowPowerMode = "low_power_mode"
        case autoLowPowerBelowPct = "auto_low_power_below_pct"
        case allowDischargeInClamshell = "allow_discharge_in_clamshell"
        case preventSleepDuringCalibration = "prevent_sleep_during_calibration"
        case sleepPrevented = "sleep_prevented"
        case schedulesCount = "schedules_count"
        case voltageV = "voltage_v"
        case amperageA = "amperage_a"
        case tempC = "temp_c"
        case systemWatts = "system_watts"
        case adapterWatts = "adapter_watts"
        case batteryWatts = "battery_watts"
        case adapterRatedWatts = "adapter_rated_watts"
        case adapterName = "adapter_name"
        case smcChargingEnabled = "smc_charging_enabled"
        case smcAdapterEnabled = "smc_adapter_enabled"
        case smcChargeMode = "smc_charge_mode"
        case smcMagsafeLed = "smc_magsafe_led"
        case mode
        case limit
        case sailingEnabled = "sailing_enabled"
        case sailingLower = "sailing_lower"
        case autoDischarge = "auto_discharge"
        case heatProtectionEnabled = "heat_protection_enabled"
        case maxTempC = "max_temp_c"
        case heatPaused = "heat_paused"
        case sailingHolding = "sailing_holding"
        case dischargeTarget = "discharge_target"
        case calibrationPhase = "calibration_phase"
        case calibrationStep = "calibration_step"
        case calibrationHoldRemainingSecs = "calibration_hold_remaining_secs"
        case reason
    }

    var stateLabel: String {
        if heatPaused {
            return "Heat protection"
        }
        if isCharging {
            return "Charging"
        }
        if !acPhysicallyConnected {
            return "On battery"
        }
        if smcAdapterEnabled == false {
            return "Discharging on AC"
        }
        if fullyCharged {
            return "Fully charged"
        }
        if sailingHolding {
            return "Holding on AC"
        }
        return "Connected to AC"
    }

    var stateSymbol: String {
        if heatPaused {
            return "thermometer.high"
        }
        if mode == "calibration" {
            return "arrow.trianglehead.2.clockwise.rotate.90"
        }
        if isCharging {
            return "bolt.fill"
        }
        if !acPhysicallyConnected {
            return socPct <= 20 ? "battery.25percent" : "battery.75percent"
        }
        if smcAdapterEnabled == false {
            return "arrow.down.circle.fill"
        }
        return "powerplug.fill"
    }

    var etaLabel: String? {
        if isCharging, let mins = timeToFullMin, mins > 0 {
            return "\(mins / 60)h \(String(format: "%02d", mins % 60))m to full"
        }
        if !acPhysicallyConnected, let mins = timeToEmptyMin, mins > 0 {
            return "\(mins / 60)h \(String(format: "%02d", mins % 60))m remaining"
        }
        return nil
    }
}

struct ScheduleItem: Codable, Sendable, Identifiable, Equatable {
    let id: Int
    let days: String
    let time: String
    let action: String
    let label: String
    let enabled: Bool
}

struct EnergyAppItem: Sendable, Identifiable, Equatable {
    let id: String
    let name: String
    let bundleIdentifier: String?
    let pid: Int32
    let cpuPct: Double
    let memoryMB: Int
}

enum BattClientError: LocalizedError {
    case daemonUnavailable(String)
    case commandFailed(String)

    var errorDescription: String? {
        switch self {
        case .daemonUnavailable(let msg): return msg
        case .commandFailed(let msg): return msg
        }
    }
}

/// Zero-dependency POSIX AF_UNIX client for battd, with read-only CLI fallback when daemon is stopped.
struct BattClient: Sendable {
    let socketPath: String
    let fallbackCliPaths: [String]

    init(socketPath: String = "/var/run/battd.sock") {
        self.socketPath = socketPath
        let bundleDir = Bundle.main.bundleURL.deletingLastPathComponent().path
        self.fallbackCliPaths = [
            "/usr/local/bin/batt",
            "/opt/homebrew/bin/batt",
            bundleDir + "/../../target/release/batt",
            bundleDir + "/../target/release/batt",
        ]
    }

    func sendRaw(_ command: String) throws -> String {
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else {
            throw BattClientError.daemonUnavailable("Unable to create Unix socket.")
        }
        defer { Darwin.close(fd) }

        var timeout = timeval(tv_sec: 2, tv_usec: 0)
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let pathBytes = Array(socketPath.utf8)
        let maxLen = MemoryLayout.size(ofValue: addr.sun_path)
        guard pathBytes.count < maxLen else {
            throw BattClientError.daemonUnavailable("Socket path too long.")
        }
        withUnsafeMutablePointer(to: &addr.sun_path) { ptr in
            ptr.withMemoryRebound(to: UInt8.self, capacity: maxLen) { dst in
                for i in 0..<pathBytes.count {
                    dst[i] = pathBytes[i]
                }
                dst[pathBytes.count] = 0
            }
        }

        let connectResult = withUnsafePointer(to: &addr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockPtr in
                Darwin.connect(fd, sockPtr, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard connectResult == 0 else {
            throw BattClientError.daemonUnavailable("battd daemon is not running.")
        }

        let payload = Array((command + "\n").utf8)
        let written = payload.withUnsafeBytes { buf in
            Darwin.write(fd, buf.baseAddress, buf.count)
        }
        guard written == payload.count else {
            throw BattClientError.commandFailed("Failed sending command to battd.")
        }

        var response = Data()
        var buffer = [UInt8](repeating: 0, count: 4096)
        while true {
            let n = Darwin.read(fd, &buffer, buffer.count)
            if n > 0 {
                response.append(buffer, count: n)
            } else {
                break
            }
        }

        guard let text = String(data: response, encoding: .utf8), !text.isEmpty else {
            throw BattClientError.commandFailed("Empty response from battd.")
        }
        return text
    }

    func fetchStatus() throws -> BatteryStatus {
        if let resp = try? sendRaw("status"), resp.hasPrefix("OK ") {
            let json = String(resp.dropFirst(3)).trimmingCharacters(in: .whitespacesAndNewlines)
            if let data = json.data(using: .utf8),
               let decoded = try? JSONDecoder().decode(BatteryStatus.self, from: data)
            {
                return decoded
            }
        }
        return try fetchReadOnlyFallback()
    }

    func fetchSchedules() -> [ScheduleItem] {
        guard let resp = try? sendRaw("schedule list"), resp.hasPrefix("OK ") else {
            return []
        }
        let json = String(resp.dropFirst(3)).trimmingCharacters(in: .whitespacesAndNewlines)
        guard let data = json.data(using: .utf8),
              let decoded = try? JSONDecoder().decode([ScheduleItem].self, from: data)
        else {
            return []
        }
        return decoded
    }

    func sendCommand(_ command: String) throws -> String {
        let resp = try sendRaw(command).trimmingCharacters(in: .whitespacesAndNewlines)
        if resp.hasPrefix("OK") {
            return resp.dropFirst(2).trimmingCharacters(in: .whitespaces)
        }
        if resp.hasPrefix("ERR ") {
            throw BattClientError.commandFailed(String(resp.dropFirst(4)))
        }
        return resp
    }

    private func fetchReadOnlyFallback() throws -> BatteryStatus {
        for path in fallbackCliPaths where FileManager.default.isExecutableFile(atPath: path) {
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: path)
            proc.arguments = ["--socket", socketPath, "status", "--json"]
            let pipe = Pipe()
            proc.standardOutput = pipe
            proc.standardError = FileHandle.nullDevice
            try proc.run()
            let data = pipe.fileHandleForReading.readDataToEndOfFile()
            proc.waitUntilExit()
            if proc.terminationStatus == 0,
               let decoded = try? JSONDecoder().decode(BatteryStatus.self, from: data)
            {
                return decoded
            }
        }
        throw BattClientError.daemonUnavailable("battd is not running and batt CLI was not found.")
    }

    static func scanTopEnergyApps(
        regularApps: [(name: String, bundleID: String, pid: Int32, path: String)],
        limit: Int = 5
    ) -> [EnergyAppItem] {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/bin/ps")
        proc.arguments = ["-axo", "pid,%cpu,rss,comm"]
        let pipe = Pipe()
        proc.standardOutput = pipe
        proc.standardError = FileHandle.nullDevice
        do {
            try proc.run()
        } catch {
            return []
        }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        proc.waitUntilExit()
        guard let output = String(data: data, encoding: .utf8) else { return [] }

        var byApp: [String: (name: String, bundleID: String, pid: Int32, cpu: Double, rssKB: Int)] = [:]
        for app in regularApps where app.bundleID != Bundle.main.bundleIdentifier {
            byApp[app.path] = (app.name, app.bundleID, app.pid, 0.0, 0)
        }

        for line in output.split(separator: "\n").dropFirst() {
            let parts = line.trimmingCharacters(in: .whitespaces)
                .split(maxSplits: 3, whereSeparator: { $0.isWhitespace })
            guard parts.count == 4,
                  let cpu = Double(parts[1]),
                  let rssKB = Int(parts[2])
            else { continue }
            let comm = String(parts[3])

            // Attribute process + child helpers to their owning .app bundle
            for app in regularApps where comm.hasPrefix(app.path) {
                if var entry = byApp[app.path] {
                    entry.cpu += cpu
                    entry.rssKB += rssKB
                    byApp[app.path] = entry
                }
                break
            }
        }

        return byApp.values
            .filter { $0.cpu >= 0.1 || $0.rssKB >= 64 * 1024 }
            .sorted { lhs, rhs in
                if abs(lhs.cpu - rhs.cpu) > 0.2 {
                    return lhs.cpu > rhs.cpu
                }
                return lhs.rssKB > rhs.rssKB
            }
            .prefix(limit)
            .map {
                EnergyAppItem(
                    id: $0.bundleID,
                    name: $0.name,
                    bundleIdentifier: $0.bundleID,
                    pid: $0.pid,
                    cpuPct: $0.cpu,
                    memoryMB: $0.rssKB / 1024
                )
            }
    }
}

@MainActor
final class BatteryViewModel: ObservableObject {
    @Published private(set) var status: BatteryStatus?
    @Published private(set) var schedules: [ScheduleItem] = []
    @Published private(set) var topEnergyApps: [EnergyAppItem] = []
    @Published private(set) var errorMessage: String?
    @Published private(set) var toastMessage: String?
    @Published private(set) var toastIsError: Bool = false
    @Published private(set) var toastID: Int = 0
    @Published private(set) var isBusy: Bool = false
    @Published private(set) var commandSuccessTick: Int = 0
    @Published var isPinnedOnTop: Bool = false
    @Published var pinToMenuBar: Bool = UserDefaults.standard.bool(forKey: "battdPinToMenuBar")
    @Published var isWindowVisible: Bool = true
    @Published var energyExpanded: Bool = false
    @Published var schedulesExpanded: Bool = false

    var onStatusUpdated: ((BatteryStatus) -> Void)?

    private let client: BattClient
    private var pollTask: Task<Void, Never>?
    private var toastTask: Task<Void, Never>?

    init(socketPath: String) {
        self.client = BattClient(socketPath: socketPath)
    }

    func showToast(_ message: String, isError: Bool = false) {
        toastTask?.cancel()
        toastID += 1
        toastIsError = isError
        toastMessage = message
        toastTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(2.2))
            guard let self, !Task.isCancelled else { return }
            self.toastMessage = nil
        }
    }

    func startPolling() {
        stopPolling()
        let client = self.client
        pollTask = Task { [weak self] in
            var tick = 0
            while !Task.isCancelled {
                let result = await Task.detached(priority: .userInitiated) {
                    Result { try client.fetchStatus() }
                }.value
                guard let self, !Task.isCancelled else { break }
                switch result {
                case .success(let snapshot):
                    self.status = snapshot
                    self.errorMessage = nil
                    self.onStatusUpdated?(snapshot)
                case .failure(let err):
                    self.errorMessage = err.localizedDescription
                }

                if self.isWindowVisible {
                    if self.energyExpanded && tick % 2 == 0 {
                        self.refreshEnergyApps()
                    }
                    if self.schedulesExpanded && tick % 5 == 0 {
                        self.refreshSchedules()
                    }
                }

                tick += 1
                // Live 1s watts while HUD window is visible; calm 10s interval when menu-bar-only.
                let interval: Duration = self.isWindowVisible ? .seconds(1) : .seconds(10)
                try? await Task.sleep(for: interval)
            }
        }
    }

    func stopPolling() {
        pollTask?.cancel()
        pollTask = nil
    }

    func refreshNow() {
        let client = self.client
        Task { [weak self] in
            let result = await Task.detached(priority: .userInitiated) {
                Result { try client.fetchStatus() }
            }.value
            guard let self else { return }
            switch result {
            case .success(let snapshot):
                self.status = snapshot
                self.errorMessage = nil
                self.onStatusUpdated?(snapshot)
            case .failure(let err):
                self.errorMessage = err.localizedDescription
            }
            if self.isWindowVisible && self.energyExpanded {
                self.refreshEnergyApps()
            }
            if self.isWindowVisible && self.schedulesExpanded {
                self.refreshSchedules()
            }
        }
    }

    func refreshSchedules() {
        let client = self.client
        Task { [weak self] in
            let list = await Task.detached(priority: .userInitiated) {
                client.fetchSchedules()
            }.value
            self?.schedules = list
        }
    }

    func refreshEnergyApps() {
        let regularApps: [(name: String, bundleID: String, pid: Int32, path: String)] = NSWorkspace.shared.runningApplications
            .compactMap { app in
                guard app.activationPolicy == .regular,
                      let bid = app.bundleIdentifier,
                      let url = app.bundleURL
                else { return nil }
                return (app.localizedName ?? bid, bid, app.processIdentifier, url.path)
            }
        Task { [weak self] in
            let items = await Task.detached(priority: .utility) {
                BattClient.scanTopEnergyApps(regularApps: regularApps, limit: 5)
            }.value
            self?.topEnergyApps = items
        }
    }

    func quitApp(_ item: EnergyAppItem) {
        if let bid = item.bundleIdentifier,
           let app = NSWorkspace.shared.runningApplications.first(where: { $0.bundleIdentifier == bid })
        {
            if app.terminate() {
                showToast("Quit \(item.name)")
                commandSuccessTick += 1
                Task { [weak self] in
                    try? await Task.sleep(for: .milliseconds(600))
                    self?.refreshEnergyApps()
                }
            } else {
                showToast("\(item.name) declined quit", isError: true)
            }
        }
    }

    func runCommand(_ command: String) {
        guard !isBusy else { return }
        isBusy = true
        let client = self.client
        Task { [weak self] in
            let outcome = await Task.detached(priority: .userInitiated) {
                do {
                    let msg = try client.sendCommand(command)
                    let updated = try? client.fetchStatus()
                    let scheds = client.fetchSchedules()
                    return Result<(String, BatteryStatus?, [ScheduleItem]), Error>.success((msg, updated, scheds))
                } catch {
                    return Result<(String, BatteryStatus?, [ScheduleItem]), Error>.failure(error)
                }
            }.value
            guard let self else { return }
            self.isBusy = false
            switch outcome {
            case .success(let (msg, updated, scheds)):
                if let updated {
                    self.status = updated
                    self.onStatusUpdated?(updated)
                }
                self.schedules = scheds
                self.errorMessage = nil
                if !msg.isEmpty {
                    self.showToast(msg, isError: false)
                }
                self.commandSuccessTick += 1
            case .failure(let err):
                self.showToast(err.localizedDescription, isError: true)
            }
        }
    }
}
