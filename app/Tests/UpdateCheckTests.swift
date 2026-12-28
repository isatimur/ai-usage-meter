import XCTest
@testable import AIUsageMeter

private final class CallCounter: @unchecked Sendable {
    private let lock = NSLock()
    private var calls = 0
    var count: Int { lock.withLock { calls } }
    func add() { lock.withLock { calls += 1 } }
}

final class UpdateCheckTests: XCTestCase {
    private let now = Date(timeIntervalSince1970: 1_798_400_000)
    private let suite = "UpdateCheckTests"
    private var defaults: UserDefaults!

    override func setUp() {
        defaults = UserDefaults(suiteName: suite)
        defaults.removePersistentDomain(forName: suite)
    }

    override func tearDown() {
        defaults.removePersistentDomain(forName: suite)
    }

    private func ago(_ hours: Double) -> Date { now.addingTimeInterval(-hours * 3600) }

    func testTheCheckIsOffUntilTheUserTurnsItOn() {
        XCTAssertFalse(UpdateCheck.isEnabled(in: defaults))
        defaults.set(true, forKey: UpdateCheck.enabledKey)
        XCTAssertTrue(UpdateCheck.isEnabled(in: defaults))
    }

    func testTheFirstCheckIsDue() {
        XCTAssertTrue(UpdateCheck.isDue(lastAttempt: nil, now: now, in: defaults))
    }

    func testAfterAGoodCheckTheNextOneWaitsADay() {
        UpdateCheck.save(version: "0.1.12", at: ago(23), in: defaults)
        XCTAssertFalse(UpdateCheck.isDue(lastAttempt: nil, now: now, in: defaults))
        UpdateCheck.save(version: "0.1.12", at: ago(24), in: defaults)
        XCTAssertTrue(UpdateCheck.isDue(lastAttempt: nil, now: now, in: defaults))
    }

    func testAfterAFailedCheckTheNextOneWaitsAnHour() {
        XCTAssertFalse(UpdateCheck.isDue(lastAttempt: ago(0.9), now: now, in: defaults))
        XCTAssertTrue(UpdateCheck.isDue(lastAttempt: ago(1), now: now, in: defaults))
    }

    func testACheckDateInTheFutureDoesNotStopChecks() {
        UpdateCheck.save(version: "0.1.12", at: ago(-48), in: defaults)
        XCTAssertTrue(UpdateCheck.isDue(lastAttempt: nil, now: now, in: defaults))
    }

    func testTheKnownUpdateSurvivesARestart() {
        UpdateCheck.save(version: "0.1.12", at: now, in: defaults)
        let update = UpdateCheck.known(current: "0.1.11", in: defaults)
        XCTAssertEqual(update?.version, "0.1.12")
        XCTAssertEqual(update?.url.absoluteString, "https://github.com/isatimur/ai-usage-meter/releases/tag/v0.1.12")
    }

    func testTheLineGoesAwayOnceTheUserHasTheNewVersion() {
        UpdateCheck.save(version: "0.1.12", at: now, in: defaults)
        XCTAssertNil(UpdateCheck.known(current: "0.1.12", in: defaults))
    }

    func testWithNoCheckYetThereIsNoUpdate() {
        XCTAssertNil(UpdateCheck.known(current: "0.1.11", in: defaults))
    }

    func testTheHomebrewCommandShowsOnlyForAHomebrewInstall() {
        XCTAssertNil(UpdateCheck.homebrewCommand { _ in false })
        for prefix in ["/opt/homebrew", "/usr/local"] {
            let command = UpdateCheck.homebrewCommand { $0 == "\(prefix)/Caskroom/ai-usage-meter" }
            XCTAssertEqual(command, "brew update; brew upgrade --cask ai-usage-meter")
        }
    }

    func testTheHomebrewCommandUpgradesEvenWhenBrewUpdateFails() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let brew = folder.appendingPathComponent("brew")
        try "#!/bin/sh\necho \"$@\"\n[ \"$1\" != update ]\n".write(to: brew, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: brew.path)

        let shell = Process()
        let output = Pipe()
        shell.executableURL = URL(fileURLWithPath: "/bin/sh")
        shell.arguments = ["-c", try XCTUnwrap(UpdateCheck.homebrewCommand { _ in true })]
        shell.environment = ["PATH": folder.path]
        shell.standardOutput = output
        try shell.run()
        let printed = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        shell.waitUntilExit()

        XCTAssertEqual(printed, "update\nupgrade --cask ai-usage-meter\n")
        XCTAssertEqual(shell.terminationStatus, 0)
    }

    @MainActor
    func testAModelWithTheCheckOffNeverAsksGitHub() async {
        let model = UsageModel()
        model.fetchLatestVersion = { XCTFail("asked GitHub"); return "9.9.9" }
        await model.checkForUpdate(force: true, now: now, defaults: defaults)
        XCTAssertNil(model.update)
        XCTAssertNil(model.updateMessage)
    }

    @MainActor
    func testAModelShowsAndStoresTheNewVersion() async {
        defaults.set(true, forKey: UpdateCheck.enabledKey)
        let model = UsageModel()
        model.fetchLatestVersion = { "9999.0.0" }
        await model.checkForUpdate(now: now, defaults: defaults)
        XCTAssertEqual(model.update?.version, "9999.0.0")

        model.fetchLatestVersion = { XCTFail("asked GitHub twice in a day"); return "" }
        await model.checkForUpdate(now: now.addingTimeInterval(7200), defaults: defaults)
        XCTAssertEqual(model.update?.version, "9999.0.0")
    }

    @MainActor
    func testAFailedCheckKeepsTheKnownUpdateAndSaysWhy() async {
        defaults.set(true, forKey: UpdateCheck.enabledKey)
        UpdateCheck.save(version: "9999.0.0", at: ago(48), in: defaults)
        let model = UsageModel()
        model.fetchLatestVersion = { throw CoreError.message("GitHub returned HTTP 403") }
        await model.checkForUpdate(now: now, defaults: defaults)
        XCTAssertEqual(model.update?.version, "9999.0.0")
        XCTAssertEqual(model.updateMessage, "Could not check: GitHub returned HTTP 403")
        XCTAssertTrue(UpdateCheck.isDue(lastAttempt: nil, now: now, in: defaults))
    }

    @MainActor
    func testTurningTheCheckOffRemovesTheLine() async {
        defaults.set(true, forKey: UpdateCheck.enabledKey)
        let model = UsageModel()
        model.fetchLatestVersion = { "9999.0.0" }
        await model.checkForUpdate(now: now, defaults: defaults)
        defaults.set(false, forKey: UpdateCheck.enabledKey)
        await model.checkForUpdate(force: true, now: now, defaults: defaults)
        XCTAssertNil(model.update)
    }

    func testTheLatestVersionJSONFromTheCoreDecodes() throws {
        let decoded = try JSONDecoder().decode(LatestVersion.self, from: Data(#"{"version":"0.1.12"}"#.utf8))
        XCTAssertEqual(decoded.version, "0.1.12")
    }

    @MainActor
    func testAModelWaitsAnHourAfterAFailedCheck() async {
        defaults.set(true, forKey: UpdateCheck.enabledKey)
        let model = UsageModel()
        let calls = CallCounter()
        model.fetchLatestVersion = { calls.add(); throw CoreError.message("offline") }
        await model.checkForUpdate(now: now, defaults: defaults)
        await model.checkForUpdate(now: now.addingTimeInterval(1800), defaults: defaults)
        XCTAssertEqual(calls.count, 1)
        await model.checkForUpdate(now: now.addingTimeInterval(3600), defaults: defaults)
        XCTAssertEqual(calls.count, 2)
    }

    @MainActor
    func testAForcedCheckDoesNotWaitADay() async {
        defaults.set(true, forKey: UpdateCheck.enabledKey)
        let model = UsageModel()
        let calls = CallCounter()
        model.fetchLatestVersion = { calls.add(); return "9999.0.0" }
        await model.checkForUpdate(now: now, defaults: defaults)
        await model.checkForUpdate(force: true, now: now.addingTimeInterval(1), defaults: defaults)
        XCTAssertEqual(calls.count, 2)
    }

    @MainActor
    func testTurningTheCheckOffDuringARequestDropsTheAnswer() async {
        defaults.set(true, forKey: UpdateCheck.enabledKey)
        let model = UsageModel()
        let suite = suite
        model.fetchLatestVersion = {
            UserDefaults(suiteName: suite)?.set(false, forKey: UpdateCheck.enabledKey)
            return "9999.0.0"
        }
        await model.checkForUpdate(now: now, defaults: defaults)
        XCTAssertNil(model.update)
        XCTAssertNil(model.updateMessage)
        XCTAssertNil(UpdateCheck.known(current: "0.1.11", in: defaults))
    }

    @MainActor
    func testTwoChecksAtOnceSendOneRequest() async {
        defaults.set(true, forKey: UpdateCheck.enabledKey)
        let model = UsageModel()
        let calls = CallCounter()
        let started = expectation(description: "first request started")
        let release = DispatchSemaphore(value: 0)
        model.fetchLatestVersion = {
            calls.add()
            if calls.count == 1 {
                started.fulfill()
                _ = release.wait(timeout: .now() + 5)
            }
            return "9999.0.0"
        }
        let first = Task { await model.checkForUpdate(now: now, defaults: defaults) }
        await fulfillment(of: [started], timeout: 5)
        await model.checkForUpdate(force: true, now: now, defaults: defaults)
        release.signal()
        await first.value
        XCTAssertEqual(calls.count, 1)
        XCTAssertEqual(model.update?.version, "9999.0.0")
    }

    @MainActor
    func testTheLatestVersionSaysSo() async {
        defaults.set(true, forKey: UpdateCheck.enabledKey)
        let model = UsageModel()
        model.fetchLatestVersion = { "0.0.0" }
        await model.checkForUpdate(now: now, defaults: defaults)
        XCTAssertNil(model.update)
        XCTAssertEqual(model.updateMessage, "You have the latest version.")
    }
}
