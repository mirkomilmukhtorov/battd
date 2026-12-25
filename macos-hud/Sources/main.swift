import AppKit
import SwiftUI

final class FloatingHudWindow: NSWindow {
    var onEscape: (() -> Void)?

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }

    override func cancelOperation(_ sender: Any?) {
        onEscape?()
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private var window: FloatingHudWindow?
    private let vm: BatteryViewModel
    private let updater = UpdateManager()
    private let menuBar = MenuBarController()
    private var keyMonitor: Any?
    private var anchoredTopY: CGFloat?
    private var isAdjustingFrame = false

    init(socketPath: String) {
        self.vm = BatteryViewModel(socketPath: socketPath)
        super.init()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(vm.pinToMenuBar ? .accessory : .regular)
        installMainMenu()

        let rootView = BatteryHUDView(
            vm: vm,
            updater: updater,
            onClose: { [weak self] in self?.handleCloseWindow() },
            onTogglePinOnTop: { [weak self] in self?.togglePinOnTop() },
            onSetPinToMenuBar: { [weak self] enabled in self?.setPinToMenuBar(enabled) }
        )

        let hosting = NSHostingController(rootView: rootView)
        hosting.sizingOptions = [.preferredContentSize]
        hosting.view.wantsLayer = true
        hosting.view.layer?.backgroundColor = NSColor.clear.cgColor
        hosting.view.layer?.cornerRadius = AppleMetrics.radiusPanel
        hosting.view.layer?.masksToBounds = true

        let win = FloatingHudWindow(
            contentRect: NSRect(x: 0, y: 0, width: 356, height: 500),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        win.contentViewController = hosting
        win.isOpaque = false
        win.backgroundColor = .clear
        win.hasShadow = true
        win.isMovableByWindowBackground = true
        win.level = .normal
        win.collectionBehavior = [.moveToActiveSpace]
        win.delegate = self
        win.onEscape = { [weak self] in self?.handleCloseWindow() }

        self.window = win
        positionWindowCentered(win, hosting: hosting)

        // Wire MenuBarController callbacks & live status updates
        menuBar.onToggleWindow = { [weak self] in self?.toggleWindowFromMenuBar() }
        menuBar.onToggleTopUp = { [weak self] in self?.vm.runCommand("toggle") }
        menuBar.onToggleLowPower = { [weak self] in
            let next = !(self?.vm.status?.lowPowerMode ?? false)
            self?.vm.runCommand(next ? "lowpower on" : "lowpower off")
        }
        menuBar.onCheckForUpdates = { [weak self] in
            self?.showWindow()
            self?.updater.checkForUpdates(userInitiated: true)
        }
        menuBar.onUnpinFromMenuBar = { [weak self] in self?.setPinToMenuBar(false) }
        menuBar.onQuit = { [weak self] in self?.terminateCleanly() }
        vm.onStatusUpdated = { [weak self] status in
            self?.menuBar.update(status: status)
        }

        if vm.pinToMenuBar {
            menuBar.setEnabled(true, status: vm.status)
        }

        vm.isWindowVisible = true
        vm.startPolling()
        updater.checkIfStale()

        // Shortcuts while HUD is focused: Esc, ⌘W, ⌘Q, ⌘T, ⌘P, ⌘M, ⌘R, ⌘U
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self else { return event }
            if event.keyCode == 53 { // Escape
                self.handleCloseWindow()
                return nil
            }
            if event.modifierFlags.contains(.command) {
                switch event.charactersIgnoringModifiers?.lowercased() {
                case "w":
                    self.handleCloseWindow()
                    return nil
                case "q":
                    self.terminateCleanly()
                    return nil
                case "t":
                    self.vm.runCommand("toggle")
                    return nil
                case "p":
                    self.togglePinOnTop()
                    return nil
                case "m":
                    self.setPinToMenuBar(!self.vm.pinToMenuBar)
                    return nil
                case "r":
                    self.vm.refreshNow()
                    return nil
                case "u":
                    self.updater.checkForUpdates(userInitiated: true)
                    return nil
                default:
                    break
                }
            }
            return event
        }

        win.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag {
            showWindow()
        }
        return true
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        !vm.pinToMenuBar
    }

    func applicationWillTerminate(_ notification: Notification) {
        vm.stopPolling()
        menuBar.setEnabled(false, status: nil)
        if let monitor = keyMonitor {
            NSEvent.removeMonitor(monitor)
            keyMonitor = nil
        }
    }

    func windowDidMove(_ notification: Notification) {
        guard !isAdjustingFrame, let win = window else { return }
        anchoredTopY = win.frame.maxY
    }

    func windowDidResize(_ notification: Notification) {
        guard !isAdjustingFrame, let win = window else { return }
        clampWindowFrameToScreen(win, preserveTopY: true)
    }

    private func positionWindowCentered(_ win: NSWindow, hosting: NSHostingController<BatteryHUDView>) {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            let visible = screen.visibleFrame
            let maxHeight = min(720, max(480, visible.height - 80))
            let fit = hosting.sizeThatFits(in: NSSize(width: 356, height: maxHeight))
            let width: CGFloat = 356
            let height = min(fit.height, maxHeight)
            let x = round(visible.midX - width / 2)
            let y = round(visible.midY - height / 2)
            isAdjustingFrame = true
            win.setFrame(NSRect(x: x, y: y, width: width, height: height), display: true)
            isAdjustingFrame = false
            anchoredTopY = win.frame.maxY
            win.invalidateShadow()
        } else {
            win.center()
            anchoredTopY = win.frame.maxY
        }
    }

    private func clampWindowFrameToScreen(_ win: NSWindow, preserveTopY: Bool) {
        guard let screen = win.screen ?? NSScreen.main ?? NSScreen.screens.first else {
            win.invalidateShadow()
            return
        }
        let visible = screen.visibleFrame
        let margin: CGFloat = 16
        var frame = win.frame
        let maxHeight = max(360, visible.height - margin * 2)
        if frame.height > maxHeight {
            frame.size.height = maxHeight
        }
        if preserveTopY, let topY = anchoredTopY {
            frame.origin.y = topY - frame.height
        }
        let minY = visible.minY + margin
        let maxY = visible.maxY - frame.height - margin
        if maxY >= minY {
            frame.origin.y = min(max(frame.origin.y, minY), maxY)
        } else {
            frame.origin.y = minY
        }
        let minX = visible.minX + margin
        let maxX = visible.maxX - frame.width - margin
        if maxX >= minX {
            frame.origin.x = min(max(frame.origin.x, minX), maxX)
        }
        if frame != win.frame {
            isAdjustingFrame = true
            win.setFrame(frame, display: true)
            isAdjustingFrame = false
        }
        anchoredTopY = win.frame.maxY
        win.invalidateShadow()
    }

    private func toggleWindowFromMenuBar() {
        guard let win = window else { return }
        if win.isVisible && NSApp.isActive {
            hideWindowKeepMenuBar()
        } else {
            showWindow()
        }
    }

    private func showWindow() {
        guard let win = window else { return }
        if !win.isVisible, let screen = NSScreen.main ?? NSScreen.screens.first {
            let visible = screen.visibleFrame
            let size = win.frame.size
            let x = round(visible.midX - size.width / 2)
            let y = round(visible.midY - size.height / 2)
            isAdjustingFrame = true
            win.setFrameOrigin(NSPoint(x: x, y: y))
            isAdjustingFrame = false
            anchoredTopY = win.frame.maxY
            clampWindowFrameToScreen(win, preserveTopY: false)
        }
        vm.isWindowVisible = true
        vm.startPolling()
        win.makeKeyAndOrderFront(nil)
        win.invalidateShadow()
        NSApp.activate(ignoringOtherApps: true)
    }

    private func hideWindowKeepMenuBar() {
        vm.isWindowVisible = false
        window?.orderOut(nil)
        vm.startPolling() // drops to calm 10s interval when window is hidden
    }

    private func handleCloseWindow() {
        if vm.pinToMenuBar {
            hideWindowKeepMenuBar()
        } else {
            terminateCleanly()
        }
    }

    private func setPinToMenuBar(_ enabled: Bool) {
        vm.pinToMenuBar = enabled
        UserDefaults.standard.set(enabled, forKey: "battdPinToMenuBar")
        menuBar.setEnabled(enabled, status: vm.status)
        NSApp.setActivationPolicy(enabled ? .accessory : .regular)
        if enabled {
            vm.showToast("Pinned to menu bar")
        } else {
            vm.showToast("Unpinned — closing quits to 0 MB")
            // If window was hidden when unpinning from menu bar context menu, quit cleanly to 0 MB
            if window?.isVisible == false {
                terminateCleanly()
            }
        }
    }

    private func togglePinOnTop() {
        vm.isPinnedOnTop.toggle()
        window?.level = vm.isPinnedOnTop ? .floating : .normal
    }

    private func terminateCleanly() {
        vm.stopPolling()
        menuBar.setEnabled(false, status: nil)
        NSApp.terminate(nil)
    }

    private func installMainMenu() {
        let mainMenu = NSMenu()
        let appItem = NSMenuItem()
        mainMenu.addItem(appItem)

        let appMenu = NSMenu()
        appMenu.addItem(
            withTitle: "Toggle 80% / 100%",
            action: #selector(menuToggle),
            keyEquivalent: "t"
        )
        appMenu.addItem(
            withTitle: "Pin to Menu Bar",
            action: #selector(menuPinBar),
            keyEquivalent: "m"
        )
        appMenu.addItem(
            withTitle: "Float Window on Top",
            action: #selector(menuPinTop),
            keyEquivalent: "p"
        )
        appMenu.addItem(
            withTitle: "Refresh Now",
            action: #selector(menuRefresh),
            keyEquivalent: "r"
        )
        appMenu.addItem(
            withTitle: "Check for Updates…",
            action: #selector(menuCheckUpdates),
            keyEquivalent: "u"
        )
        appMenu.addItem(.separator())
        appMenu.addItem(
            withTitle: "Quit Battery",
            action: #selector(NSApplication.terminate(_:)),
            keyEquivalent: "q"
        )
        appItem.submenu = appMenu
        NSApp.mainMenu = mainMenu
    }

    @objc private func menuToggle() { vm.runCommand("toggle") }
    @objc private func menuPinBar() { setPinToMenuBar(!vm.pinToMenuBar) }
    @objc private func menuPinTop() { togglePinOnTop() }
    @objc private func menuRefresh() { vm.refreshNow() }
    @objc private func menuCheckUpdates() { updater.checkForUpdates(userInitiated: true) }
}

@main
@MainActor
enum BatteryHudMain {
    static func main() {
        var socketPath = "/var/run/battd.sock"
        let cliArgs = CommandLine.arguments
        var idx = 1
        while idx < cliArgs.count {
            if cliArgs[idx] == "--socket", idx + 1 < cliArgs.count {
                socketPath = cliArgs[idx + 1]
                idx += 1
            }
            idx += 1
        }

        let app = NSApplication.shared
        let delegate = AppDelegate(socketPath: socketPath)
        app.delegate = delegate
        app.run()
    }
}
