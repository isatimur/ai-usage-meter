import XCTest
@testable import AIUsageMeter

final class NotifierTests: XCTestCase {
    private let resets: Int64 = 2_000_000_000_000

    private func bundle(percent: Double, resetsAtMs: Int64?, codex: Bool = false) -> LimitsBundle {
        let limits = ToolLimits(
            plan: nil, windows: [LimitWindow(label: "5 hours", percent: percent, resetsAtMs: resetsAtMs, pace: nil)],
            error: nil, kind: nil, source: nil)
        return LimitsBundle(claude: codex ? nil : limits, codex: codex ? limits : nil)
    }

    func testAlertFiresOncePerWindow() {
        let first = Notifier.plan(bundle(percent: 92, resetsAtMs: resets), sent: [])
        XCTAssertEqual(first.alerts, [LimitAlert(title: "Claude: “5 hours” limit", body: "92% used")])
        XCTAssertTrue(Notifier.plan(bundle(percent: 93, resetsAtMs: resets), sent: first.sent).alerts.isEmpty)
    }

    func testAResetTimeThatMovesByAMinuteDoesNotRepeatTheAlert() {
        var sent = Notifier.plan(bundle(percent: 92, resetsAtMs: resets), sent: []).sent
        for jitter in [Int64(-60_000), -900, 5_000, 60_000] {
            let next = Notifier.plan(bundle(percent: 92, resetsAtMs: resets + jitter), sent: sent)
            XCTAssertTrue(next.alerts.isEmpty, "repeated at \(jitter) ms")
            sent = next.sent
        }
    }

    func testANewWindowAlertsAgain() {
        let sent = Notifier.plan(bundle(percent: 92, resetsAtMs: resets), sent: []).sent
        XCTAssertEqual(Notifier.plan(bundle(percent: 92, resetsAtMs: resets + 18_000_000), sent: sent).alerts.count, 1)
    }

    func testAHigherLevelAndAnotherToolStillAlert() {
        let sent = Notifier.plan(bundle(percent: 80, resetsAtMs: resets), sent: []).sent
        XCTAssertEqual(Notifier.plan(bundle(percent: 95, resetsAtMs: resets + 5_000), sent: sent).alerts.count, 1)
        XCTAssertEqual(Notifier.plan(bundle(percent: 80, resetsAtMs: resets, codex: true), sent: sent).alerts.count, 1)
    }

    func testAWindowWithNoResetTimeAlertsOnce() {
        let sent = Notifier.plan(bundle(percent: 92, resetsAtMs: nil), sent: []).sent
        XCTAssertTrue(Notifier.plan(bundle(percent: 92, resetsAtMs: nil), sent: sent).alerts.isEmpty)
    }

    func testKeysStoredByAnOlderVersionStillCount() {
        let sent = ["Claude|5 hours|\(resets)|90"]
        XCTAssertTrue(Notifier.plan(bundle(percent: 92, resetsAtMs: resets + 5_000), sent: sent).alerts.isEmpty)
    }

    func testAFullListDropsTheOldestKeyFirst() {
        let old = fullListOfLimitKeys()
        let sent = Notifier.plan(bundle(percent: 92, resetsAtMs: resets), sent: old).sent
        XCTAssertEqual(sent, Array(old.dropFirst()) + ["Claude|5 hours|\(resets)|90"])
    }

    func testAResetTimeOverAMinuteAwayIsANewWindow() {
        let sent = Notifier.plan(bundle(percent: 92, resetsAtMs: resets), sent: []).sent
        XCTAssertEqual(Notifier.plan(bundle(percent: 92, resetsAtMs: resets + 60_001), sent: sent).alerts.count, 1)
    }

    func testAPaceAlertDoesNotRepeatWhenTheResetTimeMoves() {
        let now = Date(timeIntervalSince1970: Double(resets) / 1000 - 7_200)
        func onPaceToRunOut(resetsAtMs: Int64) -> LimitsBundle {
            let pace = Pace(status: "runs_out", expectedPercent: 30, runsOutAtMs: resets - 3_600_000)
            return claude([LimitWindow(label: "5 hours", percent: 50, resetsAtMs: resetsAtMs, pace: pace)])
        }
        let first = Notifier.plan(onPaceToRunOut(resetsAtMs: resets), sent: [], now: now)
        XCTAssertEqual(first.alerts.map(\.body), ["at this pace the limit runs out in 1 h 0 min"])
        XCTAssertTrue(Notifier.plan(onPaceToRunOut(resetsAtMs: resets + 5_000), sent: first.sent, now: now).alerts.isEmpty)
    }

    func testTwoWindowsOfOneToolAlertSeparately() {
        let both = claude(["5 hours", "Week"].map { LimitWindow(label: $0, percent: 92, resetsAtMs: resets, pace: nil) })
        XCTAssertEqual(Notifier.plan(both, sent: []).alerts.map(\.title), ["Claude: “5 hours” limit", "Claude: “Week” limit"])
    }

    func testCheckRemembersWhatItSent() throws {
        try withDefaults { defaults in
            var posted: [LimitAlert] = []
            for jitter in [Int64(0), 5_000] {
                Notifier.check(bundle(percent: 92, resetsAtMs: resets + jitter), defaults: defaults) { posted.append($0) }
            }
            XCTAssertEqual(posted.count, 1)
        }
    }

    func testCheckStaysQuietWhenAlertsAreOff() throws {
        try withDefaults { defaults in
            defaults.set(false, forKey: "notifyLimits")
            Notifier.check(bundle(percent: 92, resetsAtMs: resets), defaults: defaults) { _ in XCTFail("posted") }
        }
    }

    func testManyLimitAlertsDoNotRepeatTheBudgetAlert() throws {
        try withDefaults { defaults in
            let budget = BudgetForecast(status: "over", spent: 300, budget: 500, projected: 640)
            var posted: [LimitAlert] = []
            Notifier.checkBudget(budget, defaults: defaults) { posted.append($0) }
            let budgetKeys = try XCTUnwrap(defaults.stringArray(forKey: "sentAlerts"))
            defaults.set(budgetKeys + fullListOfLimitKeys(), forKey: "sentAlerts")
            Notifier.check(bundle(percent: 92, resetsAtMs: resets), defaults: defaults) { _ in }
            Notifier.checkBudget(budget, defaults: defaults) { posted.append($0) }
            XCTAssertEqual(posted.map(\.title), ["Monthly budget"])
            XCTAssertEqual(defaults.stringArray(forKey: "sentAlerts")?.count, Notifier.sentLimit + 1)
        }
    }

    private func claude(_ windows: [LimitWindow]) -> LimitsBundle {
        LimitsBundle(claude: ToolLimits(plan: nil, windows: windows, error: nil, kind: nil, source: nil), codex: nil)
    }

    private func fullListOfLimitKeys() -> [String] {
        (0..<Notifier.sentLimit).map { "Codex|Week|\($0 * 1_000_000)|75" }
    }

    private func withDefaults(_ body: (UserDefaults) throws -> Void) throws {
        let name = "NotifierTests"
        let defaults = try XCTUnwrap(UserDefaults(suiteName: name))
        defaults.removePersistentDomain(forName: name)
        defer { defaults.removePersistentDomain(forName: name) }
        defaults.set(true, forKey: "notifyLimits")
        try body(defaults)
    }
}
