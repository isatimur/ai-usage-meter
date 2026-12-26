import XCTest
@testable import AIUsageMeter

final class LimitStreakTests: XCTestCase {
    private var calendar: Calendar = {
        var c = Calendar(identifier: .gregorian)
        c.timeZone = TimeZone(identifier: "Europe/Lisbon")!
        return c
    }()

    private func noon(_ day: Int, month: Int = 12) -> Date {
        calendar.date(from: DateComponents(year: 2026, month: month, day: day, hour: 12))!
    }

    private func bundle(claude: [(String, Double)] = [], codex: [(String, Double)] = [], resetsAt: Date? = nil) -> LimitsBundle {
        func limits(_ windows: [(String, Double)]) -> ToolLimits? {
            guard !windows.isEmpty else { return nil }
            let resets = resetsAt.map { Int64($0.timeIntervalSince1970 * 1000) }
            return ToolLimits(
                plan: nil,
                windows: windows.map { LimitWindow(label: $0.0, percent: $0.1, resetsAtMs: resets, pace: nil) },
                error: nil, kind: nil, source: nil)
        }
        return LimitsBundle(claude: limits(claude), codex: limits(codex))
    }

    private func history(claudePeaks: [(Int, Double)]) -> LimitPeaks {
        claudePeaks.reduce(LimitPeaks()) { peaks, entry in
            peaks.recording(bundle(claude: [("5 hours", entry.1)]), now: noon(entry.0), calendar: calendar)
        }
    }

    private func claudeStreak(_ peaks: LimitPeaks, today: Int) -> Int {
        peaks.streak(tool: "Claude", now: noon(today), calendar: calendar)
    }

    func testRecordingKeepsTheHighestPercentOfTheDay() {
        let peaks = history(claudePeaks: [(20, 40), (20, 85), (20, 10)])
        XCTAssertEqual(peaks.days, ["2026-12-20": ["Claude|5 hours": 85]])
    }

    func testRecordingKeepsWindowsAndToolsApart() {
        let peaks = LimitPeaks().recording(
            bundle(claude: [("5 hours", 40), ("Week", 20)], codex: [("Week", 60)]), now: noon(20), calendar: calendar)
        XCTAssertEqual(peaks.days["2026-12-20"], ["Claude|5 hours": 40, "Claude|Week": 20, "Codex|Week": 60])
    }

    func testRecordingSkipsAWindowThatAlreadyReset() {
        let peaks = LimitPeaks().recording(
            bundle(claude: [("5 hours", 100)], resetsAt: noon(19)), now: noon(20), calendar: calendar)
        XCTAssertTrue(peaks.days.isEmpty)
    }

    func testRecordingDropsTheOldestDaysOverTheCap() {
        var peaks = LimitPeaks()
        for i in 0..<(LimitPeaks.keptDays + 5) {
            peaks.days[String(format: "2020-%05d", i)] = ["Claude|Week": 1]
        }
        let next = peaks.recording(bundle(claude: [("Week", 5)]), now: noon(20), calendar: calendar)
        XCTAssertEqual(next.days.count, LimitPeaks.keptDays)
        XCTAssertNotNil(next.days["2026-12-20"])
        XCTAssertNil(next.days["2020-00000"])
    }

    func testStreakCountsDaysInARowIncludingToday() {
        XCTAssertEqual(claudeStreak(history(claudePeaks: [(18, 99), (19, 50), (20, 20)]), today: 20), 3)
    }

    func testStreakStopsAtADayThatHitTheLimit() {
        XCTAssertEqual(claudeStreak(history(claudePeaks: [(17, 10), (18, 100), (19, 50), (20, 20)]), today: 20), 2)
    }

    func testAPercentShownAs100CountsAsAHit() {
        XCTAssertEqual(claudeStreak(history(claudePeaks: [(19, 99.6), (20, 20)]), today: 20), 1)
    }

    func testAnyWindowAtTheLimitEndsTheStreak() {
        let peaks = LimitPeaks().recording(
            bundle(claude: [("5 hours", 10), ("Week", 100)]), now: noon(20), calendar: calendar)
        XCTAssertEqual(claudeStreak(peaks, today: 20), 0)
    }

    func testStreakStopsAtADayWithNoReading() {
        XCTAssertEqual(claudeStreak(history(claudePeaks: [(17, 10), (19, 50), (20, 20)]), today: 20), 2)
    }

    func testStreakStandsBeforeTheFirstReadingOfToday() {
        XCTAssertEqual(claudeStreak(history(claudePeaks: [(18, 50), (19, 50)]), today: 20), 2)
    }

    func testToolsHaveSeparateStreaks() {
        var peaks = history(claudePeaks: [(19, 50)])
        peaks = peaks.recording(
            bundle(claude: [("5 hours", 50)], codex: [("Week", 100)]), now: noon(20), calendar: calendar)
        XCTAssertEqual(claudeStreak(peaks, today: 20), 2)
        XCTAssertEqual(peaks.streak(tool: "Codex", now: noon(20), calendar: calendar), 0)
    }

    func testALongDayIsNotCountedTwice() {
        var peaks = LimitPeaks()
        for day in 23...25 {
            peaks = peaks.recording(bundle(claude: [("Week", 5)]), now: noon(day, month: 10), calendar: calendar)
        }
        let lateOnTheLongDay = calendar.date(from: DateComponents(year: 2026, month: 10, day: 25, hour: 23, minute: 30))!
        XCTAssertEqual(peaks.streak(tool: "Claude", now: lateOnTheLongDay, calendar: calendar), 3)
    }

    func testAShortDayIsNotSkipped() {
        var peaks = LimitPeaks()
        for (day, percent) in [(28, 5.0), (29, 100), (30, 5)] {
            peaks = peaks.recording(bundle(claude: [("Week", percent)]), now: noon(day, month: 3), calendar: calendar)
        }
        let earlyAfterTheShortDay = calendar.date(from: DateComponents(year: 2026, month: 3, day: 30, hour: 0, minute: 30))!
        XCTAssertEqual(peaks.streak(tool: "Claude", now: earlyAfterTheShortDay, calendar: calendar), 1)
    }

    func testRecordingKeepsAWindowThatResetsLater() {
        let peaks = LimitPeaks().recording(
            bundle(claude: [("5 hours", 40)], resetsAt: noon(21)), now: noon(20), calendar: calendar)
        XCTAssertEqual(peaks.days, ["2026-12-20": ["Claude|5 hours": 40]])
    }

    func testAnOldStreakEndsAfterADayWithNoReading() {
        XCTAssertEqual(claudeStreak(history(claudePeaks: [(17, 10), (18, 10)]), today: 20), 0)
    }

    func testHittingTheLimitTodayEndsTheStreakAtOnce() {
        XCTAssertEqual(claudeStreak(history(claudePeaks: [(18, 10), (19, 10), (20, 100)]), today: 20), 0)
    }

    func testDaysUseTheGregorianCalendarOnEveryMac() {
        XCTAssertEqual(LimitPeaks.localCalendar.identifier, .gregorian)
        XCTAssertEqual(LimitPeaks.localCalendar.timeZone, .current)
    }

    func testTheStoredFormatStaysReadable() throws {
        let name = "LimitStreakFormatTests"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        defaults.set(Data(#"{"days":{"2026-12-20":{"Claude|5 hours":85}}}"#.utf8), forKey: "limitPeaks")
        XCTAssertEqual(LimitPeaks.load(from: defaults).days, ["2026-12-20": ["Claude|5 hours": 85]])
    }

    func testLineStartsAtTwoDays() {
        XCTAssertNil(LimitPeaks.line(streak: 0))
        XCTAssertNil(LimitPeaks.line(streak: 1))
        XCTAssertEqual(LimitPeaks.line(streak: 2), "2 days in a row under your limit")
    }

    func testStoreSurvivesARestart() throws {
        let name = "LimitStreakTests"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        defaults.removePersistentDomain(forName: name)
        defer { defaults.removePersistentDomain(forName: name) }
        LimitPeaks.record(bundle(claude: [("Week", 5)]), in: defaults, now: noon(19), calendar: calendar)
        LimitPeaks.record(bundle(claude: [("Week", 7)]), in: defaults, now: noon(20), calendar: calendar)
        XCTAssertEqual(claudeStreak(LimitPeaks.load(from: defaults), today: 20), 2)
    }
}
