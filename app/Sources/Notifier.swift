import Foundation
import UserNotifications

struct LimitAlert: Equatable {
    let title: String
    let body: String
}

enum Notifier {
    static let sentLimit = 200
    private static let sentKey = "sentAlerts"
    private static let budgetPrefix = "budget|"

    static func requestAccess() {
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in }
    }

    static func check(_ bundle: LimitsBundle, defaults: UserDefaults = .standard, post: (LimitAlert) -> Void = deliver) {
        guard defaults.bool(forKey: "notifyLimits") else { return }
        let (alerts, sent) = plan(bundle, sent: defaults.stringArray(forKey: sentKey) ?? [])
        defaults.set(sent, forKey: sentKey)
        alerts.forEach(post)
    }

    static func plan(_ bundle: LimitsBundle, sent before: [String], now: Date = Date()) -> (alerts: [LimitAlert], sent: [String]) {
        var alerts: [LimitAlert] = []
        var sent = before
        for (tool, limits) in [("Claude", bundle.claude), ("Codex", bundle.codex)] {
            for w in limits?.windows ?? [] {
                let window = "\(tool)|\(w.label)"
                let period = w.resetsAtMs ?? 0
                for (level, text) in LimitAlerts.levels(for: w, now: now)
                where !wasSent(window: window, period: period, level: level, in: sent) {
                    sent.append("\(window)|\(period)|\(level)")
                    alerts.append(LimitAlert(title: "\(tool): “\(w.label)” limit", body: text))
                }
            }
        }
        return (alerts, trimmed(sent))
    }

    private static func wasSent(window: String, period: Int64, level: String, in sent: [String]) -> Bool {
        sent.contains { key in
            guard key.hasPrefix("\(window)|"), key.hasSuffix("|\(level)"),
                  let sentPeriod = Int64(key.dropFirst(window.count + 1).dropLast(level.count + 1)) else { return false }
            return LimitAlerts.isSamePeriod(sentPeriod, period)
        }
    }

    static func checkBudget(_ b: BudgetForecast, defaults: UserDefaults = .standard, post: (LimitAlert) -> Void = deliver) {
        guard defaults.bool(forKey: "notifyLimits"), b.status != "ok" else { return }
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM"
        let month = f.string(from: Date())
        let key = "\(budgetPrefix)\(month)|\(b.status)"
        let sent = defaults.stringArray(forKey: sentKey) ?? []
        guard !sent.contains(key) else { return }
        defaults.set(trimmed(sent + [key]), forKey: sentKey)
        post(LimitAlert(
            title: "Monthly budget",
            body: b.status == "exceeded"
                ? "Estimated spend \(Format.cost(b.spent)) is already over your budget of \(Format.cost(b.budget))."
                : "At this pace the month ends at \(Format.cost(b.projected ?? b.spent)) against a budget of \(Format.cost(b.budget))."))
    }

    private static func trimmed(_ sent: [String]) -> [String] {
        var surplus = sent.filter { !$0.hasPrefix(budgetPrefix) }.count - sentLimit
        return sent.filter { key in
            guard surplus > 0, !key.hasPrefix(budgetPrefix) else { return true }
            surplus -= 1
            return false
        }
    }

    static func deliver(_ alert: LimitAlert) {
        let content = UNMutableNotificationContent()
        content.title = alert.title
        content.body = alert.body
        content.sound = .default
        let request = UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request)
    }
}
