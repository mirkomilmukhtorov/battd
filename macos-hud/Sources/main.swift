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
    private let autoQuitOnResign: Bool
    private var keyMonitor: Any?

    init(socketPath: String, autoQuitOnResign: Bool) {
        self.vm = BatteryViewModel(socketPath: socketPath)
        self.autoQuitOnResign = autoQuitOnResign
        super.init()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        installMainMenu()

        let rootView = BatteryHUDView(
            vm: vm,
            onClose: { [weak self] in self?.terminateCleanly() },
            onTogglePin: { [weak self] in self?.togglePin() }
        )

        let hosting = NSHostingController(rootView: rootView)
        let win = FloatingHudWindow(
            contentRect: NSRect(x: 0, y: 0, width: 348, height: 420),
            styleMask: [.borderless, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        win.contentViewController = hosting
        win.isOpaque = false
        win.backgroundColor = .clear
        win.hasShadow = true
        win.isMovableByWindowBackground = true
        win.level = .floating
        win.collectionBehavior = [.moveToActiveSpace, .transient]
        win.delegate = self
        win.onEscape = { [weak self] in self?.terminateCleanly() }

        // Position near top-right (menu bar area) with comfortable margin, or center fallback.
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            let visible = screen.visibleFrame
            let size = hosting.sizeThatFits(in: NSSize(width: 348, height: 640))
            let x = visible.maxX - size.width - 16
            let y = visible.maxY - size.height - 16
            win.setFrame(NSRect(x: x, y: y, width: size.width, height: size.height), display: true)
        } else {
            win.center()
        }

        self.window = win
        vm.startPolling()

        // Global shortcuts while HUD is focused: Esc, ⌘W, ⌘T, ⌘P, ⌘R
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self else { return event }
            if event.keyCode == 53 { // Escape
                self.terminateCleanly()
                return nil
            }
            if event.modifierFlags.contains(.command) {
                switch event.charactersIgnoringModifiers?.lowercased() {
                case "w", "q":
                    self.terminateCleanly()
                    return nil
                case "t":
                    self.vm.runCommand("toggle")
                    return nil
                case "p":
                    self.togglePin()
                    return nil
                case "r":
                    self.vm.refreshNow()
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

    func applicationDidResignActive(_ notification: Notification) {
        guard autoQuitOnResign, !vm.isPinned else { return }
        // Don't quit while a confirmation sheet is attached to the window.
        if window?.attachedSheet != nil {
            return
        }
        terminateCleanly()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    func applicationWillTerminate(_ notification: Notification) {
        vm.stopPolling()
        if let monitor = keyMonitor {
            NSEvent.removeMonitor(monitor)
            keyMonitor = nil
        }
    }

    private func togglePin() {
        vm.isPinned.toggle()
        window?.level = vm.isPinned ? .floating : .normal
    }

    private func terminateCleanly() {
        vm.stopPolling()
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
            withTitle: "Pin Window",
            action: #selector(menuPin),
            keyEquivalent: "p"
        )
        appMenu.addItem(
            withTitle: "Refresh Now",
            action: #selector(menuRefresh),
            keyEquivalent: "r"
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

    @objc private func menuToggle() {
        vm.runCommand("toggle")
    }

    @objc private func menuPin() {
        togglePin()
    }

    @objc private func menuRefresh() {
        vm.refreshNow()
    }
}

@main
@MainActor
enum BatteryHudMain {
    static func main() {
        var socketPath = "/var/run/battd.sock"
        var autoQuit = true
        let cliArgs = CommandLine.arguments
        var idx = 1
        while idx < cliArgs.count {
            switch cliArgs[idx] {
            case "--socket":
                if idx + 1 < cliArgs.count {
                    socketPath = cliArgs[idx + 1]
                    idx += 1
                }
            case "--no-auto-quit":
                autoQuit = false
            default:
                break
            }
            idx += 1
        }

        let app = NSApplication.shared
        let delegate = AppDelegate(socketPath: socketPath, autoQuitOnResign: autoQuit)
        app.delegate = delegate
        app.run()
    }
}
