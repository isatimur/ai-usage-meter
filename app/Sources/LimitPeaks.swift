import Foundation

struct LimitPeaks: Codable, Equatable {
    static let keptDays = 400
    static let shortestStreakShown = 2
    static let storeKey = "limitPeaks"

    static var localCalendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        return calendar
    }

    var days: [String: [String: Double]] = [:]

    func recording(_ bundle: LimitsBundle, now: Date = Date(), calendar: Calendar = localCalendar) -> LimitPeaks {
        var today = days[Self.dayKey(now, calendar)] ?? [:]
        for (tool, limits) in [("Claude", bundle.claude), ("Codex", bundle.codex)] {
            for w in limits?.windows ?? [] {
                if let resets = w.resetsAt, resets <= now { continue }
                let key = "\(tool)|\(w.label)"
                today[key] = max(today[key] ?? 0, w.percent)
            }
        }
        guard !today.isEmpty else { return self }
        var next = self
        next.days[Self.dayKey(now, calendar)] = today
        for old in next.days.keys.sorted().dropLast(Self.keptDays) {
            next.days[old] = nil
        }
        return next
    }

    func streak(tool: String, now: Date = Date(), calendar: Calendar = localCalendar) -> Int {
        var day = now
        if peak(tool: tool, on: day, calendar) == nil {
            day = Self.dayBefore(day, calendar)
        }
        var count = 0
        while let peak = peak(tool: tool, on: day, calendar), peak.rounded() < 100 {
            count += 1
            day = Self.dayBefore(day, calendar)
        }
        return count
    }

    static func line(streak: Int) -> String? {
        streak >= shortestStreakShown ? "\(streak) days in a row under your limit" : nil
    }

    static func load(from defaults: UserDefaults) -> LimitPeaks {
        defaults.data(forKey: storeKey).flatMap { try? JSONDecoder().decode(LimitPeaks.self, from: $0) } ?? LimitPeaks()
    }

    @discardableResult
    static func record(_ bundle: LimitsBundle, in defaults: UserDefaults, now: Date = Date(), calendar: Calendar = localCalendar) -> LimitPeaks {
        let next = load(from: defaults).recording(bundle, now: now, calendar: calendar)
        if let encoded = try? JSONEncoder().encode(next) {
            defaults.set(encoded, forKey: storeKey)
        }
        return next
    }

    private func peak(tool: String, on day: Date, _ calendar: Calendar) -> Double? {
        days[Self.dayKey(day, calendar)]?.filter { $0.key.hasPrefix("\(tool)|") }.values.max()
    }

    private static func dayBefore(_ day: Date, _ calendar: Calendar) -> Date {
        calendar.date(byAdding: .day, value: -1, to: day) ?? .distantPast
    }

    private static func dayKey(_ date: Date, _ calendar: Calendar) -> String {
        let c = calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", c.year ?? 0, c.month ?? 0, c.day ?? 0)
    }
}
