import AppKit
import SwiftUI

@MainActor
final class SettingsWindow {
    static let shared = SettingsWindow()

    private(set) weak var window: NSWindow?
    private var closeObserver: NSObjectProtocol?
    private let setPolicy: (NSApplication.ActivationPolicy) -> Void

    init(setPolicy: @escaping (NSApplication.ActivationPolicy) -> Void = { NSApp.setActivationPolicy($0) }) {
        self.setPolicy = setPolicy
    }

    func show(open: () -> Void) {
        setPolicy(.regular)
        open()
        bringToFront()
        DispatchQueue.main.async { self.bringToFront() }
    }

    func attach(_ newWindow: NSWindow) {
        guard newWindow !== window else { return }
        window = newWindow
        newWindow.collectionBehavior.remove(.canJoinAllSpaces)
        newWindow.collectionBehavior.insert(.moveToActiveSpace)
        if let closeObserver { NotificationCenter.default.removeObserver(closeObserver) }
        closeObserver = NotificationCenter.default.addObserver(
            forName: NSWindow.willCloseNotification, object: newWindow, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.setPolicy(.accessory) }
        }
        setPolicy(.regular)
        DispatchQueue.main.async { self.bringToFront() }
    }

    private func bringToFront() {
        NSApp.activate(ignoringOtherApps: true)
        guard let window else { return }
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
