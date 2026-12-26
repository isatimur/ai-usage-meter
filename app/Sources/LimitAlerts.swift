import Foundation

enum LimitAlerts {
    static let warnPercent = 75.0
    static let criticalPercent = 90.0
    static let resetJitterMs: Int64 = 60_000

    static func isSamePeriod(_ a: Int64, _ b: Int64) -> Bool {
        abs(a - b) <= resetJitterMs
    }

    static func levels(for window: LimitWindow, now: Date = Date()) -> [(level: String, text: String)] {
        var found: [(level: String, text: String)] = []
        let used = "\(Int(window.percent.rounded()))% used"
        if window.percent >= criticalPercent {
            found.append(("90", used))
        } else if window.percent >= warnPercent {
            found.append(("75", used))
        }
        if let pace = window.pace, pace.status == "runs_out", window.percent < criticalPercent, let at = pace.runsOutAt {
            let left = Format.duration(max(0, at.timeIntervalSince(now)))
            found.append(("pace", "at this pace the limit runs out in \(left)"))
        }
        return found
    }
}
