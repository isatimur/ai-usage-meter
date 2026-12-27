import AppKit
import SwiftUI

enum UpdateCheck {
    static let enabledKey = "checkUpdates"
    private static let latestKey = "latestVersion"
    private static let checkedAtKey = "latestVersionCheckedAt"
    private static let every: TimeInterval = 24 * 3600
    private static let retryAfter: TimeInterval = 3600

    static var currentVersion: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    }

    static func isEnabled(in defaults: UserDefaults) -> Bool {
        defaults.bool(forKey: enabledKey)
    }

    static func isDue(lastAttempt: Date?, now: Date, in defaults: UserDefaults) -> Bool {
        let lastSuccess = defaults.object(forKey: checkedAtKey) as? Date
        return !isRecent(lastAttempt, within: retryAfter, now: now) && !isRecent(lastSuccess, within: every, now: now)
    }

    private static func isRecent(_ date: Date?, within interval: TimeInterval, now: Date) -> Bool {
        guard let date else { return false }
        return (0..<interval).contains(now.timeIntervalSince(date))
    }

    static func save(version: String, at date: Date, in defaults: UserDefaults) {
        defaults.set(version, forKey: latestKey)
        defaults.set(date, forKey: checkedAtKey)
    }

    static func known(current: String = currentVersion, in defaults: UserDefaults) -> AppUpdate? {
        guard let latest = defaults.string(forKey: latestKey) else { return nil }
        return CoreBridge.update(current: current, latest: latest)
    }

    static func homebrewCommand(
        exists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }
    ) -> String? {
        let casks = ["/opt/homebrew", "/usr/local"].map { "\($0)/Caskroom/ai-usage-meter" }
        return casks.contains(where: exists) ? "brew update && brew upgrade --cask ai-usage-meter" : nil
    }
}

struct UpdateLine: View {
    let update: AppUpdate
    let homebrewCommand: String?
    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Label("Version \(update.version) is available. You have \(UpdateCheck.currentVersion).",
                  systemImage: "arrow.down.circle.fill")
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 12) {
                if let homebrewCommand {
                    Button(copied ? "Copied" : "Copy Homebrew command") {
                        NSPasteboard.general.clearContents()
                        copied = NSPasteboard.general.setString(homebrewCommand, forType: .string)
                    }
                    .buttonStyle(.link)
                    .help(homebrewCommand)
                }
                Link("Open release page", destination: update.url)
            }
            if copied {
                Text("Run the command in a terminal, then quit and reopen the app.")
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .font(.caption)
    }
}
