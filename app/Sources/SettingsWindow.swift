import AppKit
import SwiftUI

@MainActor
final class SettingsWindow {
    static let shared = SettingsWindow()

    private(set) weak var window: NSWindow?
    private var observers: [NSObjectProtocol] = []
    private let setPolicy: (NSApplication.ActivationPolicy) -> Void
    private let bringForward: (NSWindow) -> Void
    private let openTimeout: TimeInterval

    init(
        setPolicy: @escaping (NSApplication.ActivationPolicy) -> Void = { NSApp.setActivationPolicy($0) },
        bringForward: @escaping (NSWindow) -> Void = SettingsWindow.putInFront,
        openTimeout: TimeInterval = 2
    ) {
        self.setPolicy = setPolicy
        self.bringForward = bringForward
        self.openTimeout = openTimeout
    }

    func show(open: () -> Void) {
        setPolicy(.regular)
        open()
        raise()
        DispatchQueue.main.async { self.raise() }
        DispatchQueue.main.asyncAfter(deadline: .now() + openTimeout) { self.hideDockIconIfNothingOpened() }
    }

    func attach(_ newWindow: NSWindow) {
        guard newWindow !== window else { return }
        window = newWindow
        newWindow.collectionBehavior.remove(.canJoinAllSpaces)
        newWindow.collectionBehavior.insert(.moveToActiveSpace)
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = [
            observe(NSWindow.willCloseNotification, of: newWindow) { $0.setPolicy(.accessory) },
            observe(NSWindow.didBecomeKeyNotification, of: newWindow) { $0.setPolicy(.regular) },
        ]
        setPolicy(.regular)
        DispatchQueue.main.async { self.raise() }
    }

    private func observe(
        _ name: Notification.Name, of window: NSWindow, _ action: @escaping @MainActor (SettingsWindow) -> Void
    ) -> NSObjectProtocol {
        NotificationCenter.default.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                if let self { action(self) }
            }
        }
    }

    private func raise() {
        if let window { bringForward(window) }
    }

    private func hideDockIconIfNothingOpened() {
        if let window, window.isVisible || window.isMiniaturized { return }
        setPolicy(.accessory)
    }

    private static func putInFront(_ window: NSWindow) {
        NSApp.activate(ignoringOtherApps: true)
        if window.isMiniaturized { window.deminiaturize(nil) }
        window.makeKeyAndOrderFront(nil)
        window.orderFrontRegardless()
    }
}

struct SettingsWindowReader: NSViewRepresentable {
    final class Reader: NSView {
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let window { SettingsWindow.shared.attach(window) }
        }
    }

    func makeNSView(context: Context) -> Reader { Reader() }
    func updateNSView(_ view: Reader, context: Context) {}
}

struct MenuLabel: View {
    @ObservedObject var model: UsageModel
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        Text(model.menuTitle)
            .help("“Claude N%” is the share of your 5-hour subscription limit already used. The amount is the estimated cost today at API prices (Claude Code, Codex, OpenCode).")
            .task {
                if CommandLine.arguments.contains("--settings") {
                    SettingsWindow.shared.show { openSettings() }
                }
            }
    }
}
