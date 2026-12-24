import XCTest
@testable import AIUsageMeter

final class HooksTests: XCTestCase {
    private func decode<T: Decodable>(_ json: String) throws -> T {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        return try d.decode(T.self, from: Data(json.utf8))
    }

    private func bundle(percent: Double, resetsAtMs: Int64, claudeError: String? = nil, kind: String? = nil) throws -> LimitsBundle {
        if let claudeError {
            let k = kind.map { #","kind":"\#($0)""# } ?? ""
            return try decode(#"{"claude":{"error":"\#(claudeError)"\#(k)}}"#)
        }
        return try decode(
            #"{"claude":{"windows":[{"label":"5 hours","percent":\#(percent),"resets_at_ms":\#(resetsAtMs)}]}}"#)
    }

    func testConfigKeepsOnlyRunnableHooksForKnownEvents() {
        let json = """
        {"hooks":[
          {"event":"quota_low","command":["/usr/bin/true"]},
          {"event":"quota_low","command":["true"]},
          {"event":"quota_low","command":["/no/such/program"]},
          {"event":"quota_low","command":[]},
          {"event":"other","command":["/usr/bin/true"]}
        ]}
        """
        let hooks = HookRunner.parse(Data(json.utf8))
        XCTAssertEqual(hooks, [HookCommand(event: "quota_low", command: ["/usr/bin/true"])])
    }

    func testBrokenConfigGivesNoHooks() {
        XCTAssertTrue(HookRunner.parse(Data("not json".utf8)).isEmpty)
        XCTAssertTrue(HookRunner.parse(Data(#"{"hooks":"x"}"#.utf8)).isEmpty)
    }

    func testQuotaLowFiresOncePerLevelAndWindow() throws {
        let b = try bundle(percent: 92, resetsAtMs: 2_000_000_000_000)
        let first = HookPlanner.plan(bundle: b, state: HookState())
        XCTAssertEqual(first.events.map(\.name), [HookEvent.quotaLow])
        XCTAssertEqual(first.events.first?.level, "90")
        XCTAssertEqual(first.events.first?.percent, 92)
        let second = HookPlanner.plan(bundle: b, state: first.state)
        XCTAssertTrue(second.events.isEmpty)
    }

    func testCrossingFromWarnToCriticalFiresBothLevels() throws {
        var state = HookState()
        let warn = HookPlanner.plan(bundle: try bundle(percent: 80, resetsAtMs: 2_000_000_000_000), state: state)
        state = warn.state
        XCTAssertEqual(warn.events.map(\.level), ["75"])
        let critical = HookPlanner.plan(bundle: try bundle(percent: 95, resetsAtMs: 2_000_000_000_000), state: state)
        XCTAssertEqual(critical.events.map(\.level), ["90"])
    }

    func testBelowWarningFiresNothing() throws {
        let r = HookPlanner.plan(bundle: try bundle(percent: 40, resetsAtMs: 2_000_000_000_000), state: HookState())
        XCTAssertTrue(r.events.isEmpty)
    }

    func testResetFiresWhenAHighWindowRollsOver() throws {
        var state = HookState()
        state = HookPlanner.plan(bundle: try bundle(percent: 91, resetsAtMs: 2_000_000_000_000), state: state).state
        let after = HookPlanner.plan(bundle: try bundle(percent: 3, resetsAtMs: 2_000_018_000_000), state: state)
        XCTAssertEqual(after.events.map(\.name), [HookEvent.quotaReset])
        XCTAssertEqual(after.events.first?.percent, 3)
        let again = HookPlanner.plan(bundle: try bundle(percent: 4, resetsAtMs: 2_000_018_000_000), state: after.state)
        XCTAssertTrue(again.events.isEmpty)
    }

    func testResetIgnoresJitterAndLowWindows() throws {
        var state = HookState()
        state = HookPlanner.plan(bundle: try bundle(percent: 91, resetsAtMs: 2_000_000_000_000), state: state).state
        let jitter = HookPlanner.plan(bundle: try bundle(percent: 91, resetsAtMs: 2_000_000_005_000), state: state)
        XCTAssertTrue(jitter.events.isEmpty)
        var low = HookPlanner.plan(bundle: try bundle(percent: 20, resetsAtMs: 2_000_000_000_000), state: HookState()).state
        low = HookPlanner.plan(bundle: try bundle(percent: 1, resetsAtMs: 2_000_018_000_000), state: low).state
        XCTAssertTrue(HookPlanner.plan(bundle: try bundle(percent: 1, resetsAtMs: 2_000_036_000_000), state: low).events.isEmpty)
    }

    func testRefreshFailedFiresOncePerFailureStreak() throws {
        let failing = try bundle(percent: 0, resetsAtMs: 0, claudeError: "HTTP 401", kind: "expired")
        let first = HookPlanner.plan(bundle: failing, state: HookState())
        XCTAssertEqual(first.events.map(\.name), [HookEvent.refreshFailed])
        XCTAssertEqual(first.events.first?.level, "expired")
        XCTAssertEqual(first.events.first?.tool, "Claude")
        XCTAssertTrue(HookPlanner.plan(bundle: failing, state: first.state).events.isEmpty)
        let healthy = HookPlanner.plan(bundle: try bundle(percent: 10, resetsAtMs: 2_000_000_000_000), state: first.state)
        XCTAssertTrue(healthy.state.failing.isEmpty)
        let again = HookPlanner.plan(bundle: failing, state: healthy.state)
        XCTAssertEqual(again.events.map(\.name), [HookEvent.refreshFailed])
    }

    func testSentListIsBounded() throws {
        var state = HookState()
        for i in 0..<300 {
            state = HookPlanner.plan(bundle: try bundle(percent: 95, resetsAtMs: 2_000_000_000_000 + Int64(i) * 1_000_000), state: state).state
        }
        XCTAssertLessThanOrEqual(state.sent.count, HookPlanner.sentLimit)
    }

    func testEnvironmentCarriesTheEventAndNothingElseFromTheApp() {
        let event = HookEvent(name: "quota_low", tool: "Codex", window: "Week", level: "75", percent: 78, resetsAtMs: 1_700_000_000_000)
        let env = HookRunner.environment(for: event)
        XCTAssertEqual(env["AIUM_EVENT"], "quota_low")
        XCTAssertEqual(env["AIUM_TOOL"], "Codex")
        XCTAssertEqual(env["AIUM_WINDOW"], "Week")
        XCTAssertEqual(env["AIUM_LEVEL"], "75")
        XCTAssertEqual(env["AIUM_PERCENT"], "78")
        XCTAssertEqual(env["AIUM_RESETS_AT"], "1700000000")
        XCTAssertEqual(Set(env.keys).subtracting(["PATH", "HOME"]).filter { !$0.hasPrefix("AIUM_") }, [])
    }

    func testExecuteRunsTheProgramDirectlyWithTheEventEnvironment() throws {
        let out = FileManager.default.temporaryDirectory.appendingPathComponent("aium-hook-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: out) }
        let hook = HookCommand(event: "quota_low", command: ["/bin/sh", "-c", "printf '%s:%s' \"$AIUM_EVENT\" \"$AIUM_PERCENT\" > \"$1\"", "hook", out.path])
        let event = HookEvent(name: "quota_low", tool: "Claude", window: "5 hours", level: "90", percent: 93, resetsAtMs: nil)
        XCTAssertEqual(HookRunner.execute(hook, event: event), 0)
        XCTAssertEqual(try String(contentsOf: out, encoding: .utf8), "quota_low:93")
    }

    func testExecuteReportsAFailingProgramAndAMissingOne() {
        let event = HookEvent(name: "quota_low", tool: "Claude", window: "5 hours", level: "90", percent: 93, resetsAtMs: nil)
        XCTAssertEqual(HookRunner.execute(HookCommand(event: "quota_low", command: ["/usr/bin/false"]), event: event), 1)
        XCTAssertNil(HookRunner.execute(HookCommand(event: "quota_low", command: ["/no/such/program"]), event: event))
    }
}
