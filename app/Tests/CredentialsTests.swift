import XCTest
@testable import AIUsageMeter

final class CredentialsTests: XCTestCase {
    private func blob(_ json: String) -> Data { Data(json.utf8) }

    func testReadsTheClaudeAccessToken() {
        let d = blob(#"{"claudeAiOauth":{"accessToken":"tok-1","expiresAt":1}}"#)
        XCTAssertEqual(Credentials.claudeToken(in: d), "tok-1")
    }

    /// A second keychain item can hold other logins only (MCP servers, for example).
    func testAnItemWithoutAClaudeLoginGivesNoToken() {
        XCTAssertNil(Credentials.claudeToken(in: blob(#"{"mcpOAuth":{"x":{}}}"#)))
        XCTAssertNil(Credentials.claudeToken(in: blob(#"{"claudeAiOauth":{"accessToken":""}}"#)))
        XCTAssertNil(Credentials.claudeToken(in: blob("not json")))
    }

    func testTheFirstItemWithATokenWinsAndNewestComesFirst() {
        let items: [Credentials.KeychainItem] = [
            .init(account: "unknown", modified: Date(timeIntervalSince1970: 100)),
            .init(account: "me", modified: Date(timeIntervalSince1970: 200)),
            .init(account: "old", modified: Date(timeIntervalSince1970: 50)),
        ]
        XCTAssertEqual(Credentials.newestFirst(items).map(\.account), ["me", "unknown", "old"])
    }

    func testPickSkipsItemsWithoutATokenAndKeepsTheNewestValidOne() {
        let items: [Credentials.KeychainItem] = [
            .init(account: "unknown", modified: Date(timeIntervalSince1970: 300)),
            .init(account: "me", modified: Date(timeIntervalSince1970: 200)),
        ]
        let data: [String: Data] = [
            "unknown": blob(#"{"mcpOAuth":{}}"#),
            "me": blob(#"{"claudeAiOauth":{"accessToken":"good"}}"#),
        ]
        XCTAssertEqual(Credentials.pickClaudeToken(items) { data[$0.account] }, "good")
    }

    /// Every item read can raise a macOS prompt. Once an account has held the login,
    /// read it first and leave the other items alone.
    func testTheAccountThatWorkedIsReadFirstAndTheOthersAreNotTouched() {
        let items: [Credentials.KeychainItem] = [
            .init(account: "unknown", modified: Date(timeIntervalSince1970: 300)),
            .init(account: "me", modified: Date(timeIntervalSince1970: 200)),
        ]
        var reads: [String] = []
        let found = Credentials.pickClaudeLogin(items, preferred: "me") { item in
            reads.append(item.account)
            return self.blob(#"{"claudeAiOauth":{"accessToken":"good"}}"#)
        }
        XCTAssertEqual(found?.token, "good")
        XCTAssertEqual(found?.account, "me")
        XCTAssertEqual(reads, ["me"])
    }

    func testAMissingPreferredAccountFallsBackToNewestFirst() {
        let items: [Credentials.KeychainItem] = [
            .init(account: "a", modified: Date(timeIntervalSince1970: 100)),
            .init(account: "b", modified: Date(timeIntervalSince1970: 200)),
        ]
        var reads: [String] = []
        _ = Credentials.pickClaudeLogin(items, preferred: "gone") { item in
            reads.append(item.account)
            return nil
        }
        XCTAssertEqual(reads, ["b", "a"])
    }

    /// Claude Code refreshes its login only while it runs. An expired token stays in the
    /// Keychain, so reading it again every poll only repeats the prompt.
    func testAnExpiredTokenIsNotReadFromTheKeychainAgainForAWhile() {
        var cache = Credentials.TokenCache()
        let t0 = Date(timeIntervalSince1970: 1_000_000)
        cache.store("old", now: t0)
        cache.markExpired(now: t0)
        XCTAssertEqual(cache.usable(now: t0.addingTimeInterval(5 * 60)), "old")
        XCTAssertNil(cache.usable(now: t0.addingTimeInterval(31 * 60)))
    }

    /// Claude Code refreshed its login inside the wait: the item changed after we stored the token.
    /// Reading again finds the new token, so the wait must end at once.
    func testARefreshedKeychainItemEndsTheWaitEarly() {
        var cache = Credentials.TokenCache()
        let t0 = Date(timeIntervalSince1970: 1_000_000)
        cache.store("old", now: t0)
        cache.markExpired(now: t0.addingTimeInterval(60))
        let soon = t0.addingTimeInterval(5 * 60)
        XCTAssertEqual(cache.usable(now: soon, keychainModified: t0.addingTimeInterval(-10)), "old")
        XCTAssertNil(cache.usable(now: soon, keychainModified: t0.addingTimeInterval(120)))
    }

    /// An item that changed at the very moment we stored the token is not newer than it.
    func testAnItemDateEqualToTheStoreTimeDoesNotEndTheWait() {
        var cache = Credentials.TokenCache()
        let t0 = Date(timeIntervalSince1970: 1_000_000)
        cache.store("old", now: t0)
        cache.markExpired(now: t0.addingTimeInterval(60))
        XCTAssertEqual(cache.usable(now: t0.addingTimeInterval(120), keychainModified: t0), "old")
    }

    /// The item changed, the re-read found the same token: the next poll must not read again.
    func testASecondPollAfterAReReadOfTheSameTokenDoesNotReadAgain() {
        var cache = Credentials.TokenCache()
        let t0 = Date(timeIntervalSince1970: 1_000_000)
        let changedAt = t0.addingTimeInterval(120)
        cache.store("old", now: t0)
        cache.markExpired(now: t0.addingTimeInterval(60))
        XCTAssertNil(cache.usable(now: t0.addingTimeInterval(180), keychainModified: changedAt))
        cache.store("old", now: t0.addingTimeInterval(180))     // the re-read gave the same token
        XCTAssertEqual(cache.usable(now: t0.addingTimeInterval(480), keychainModified: changedAt), "old")
    }

    /// The item changed but holds no Claude login any more: look once, not on every poll.
    func testAReadThatFindsNoLoginIsNotRepeatedForTheSameChange() {
        var cache = Credentials.TokenCache()
        let t0 = Date(timeIntervalSince1970: 1_000_000)
        let changedAt = t0.addingTimeInterval(120)
        cache.store("old", now: t0)
        cache.markExpired(now: t0.addingTimeInterval(60))
        XCTAssertTrue(cache.keychainChanged(changedAt))
        cache.noteRead(now: t0.addingTimeInterval(180))
        XCTAssertFalse(cache.keychainChanged(changedAt))
        XCTAssertEqual(cache.usable(now: t0.addingTimeInterval(480), keychainModified: changedAt), "old")
    }

    /// Without an expiry the cached token is served, whatever the item date says.
    func testAChangedItemDoesNotDropAGoodToken() {
        var cache = Credentials.TokenCache()
        let t0 = Date(timeIntervalSince1970: 1_000_000)
        cache.store("good", now: t0)
        XCTAssertFalse(cache.isExpired)
        XCTAssertEqual(cache.usable(now: t0.addingTimeInterval(60), keychainModified: t0.addingTimeInterval(30)), "good")
    }

    func testANewTokenReplacesTheExpiredOne() {
        var cache = Credentials.TokenCache()
        let t0 = Date(timeIntervalSince1970: 1_000_000)
        cache.store("old", now: t0)
        cache.markExpired(now: t0)
        cache.store("new", now: t0.addingTimeInterval(40 * 60))
        XCTAssertEqual(cache.usable(now: t0.addingTimeInterval(41 * 60)), "new")
    }

    /// Reading the Keychain gave the same expired token: wait again, do not ask every poll.
    func testTheSameExpiredTokenStartsANewWait() {
        var cache = Credentials.TokenCache()
        let t0 = Date(timeIntervalSince1970: 1_000_000)
        cache.store("old", now: t0)
        cache.markExpired(now: t0)
        let t1 = t0.addingTimeInterval(40 * 60)
        cache.store("old", now: t1)
        XCTAssertEqual(cache.usable(now: t1.addingTimeInterval(5 * 60)), "old")
        XCTAssertNil(cache.usable(now: t1.addingTimeInterval(31 * 60)))
    }

    func testSecurityToolOutputLosesItsTrailingNewline() {
        let raw = Data("{\"a\":1}\n".utf8)
        XCTAssertEqual(Credentials.securityToolData(raw), Data("{\"a\":1}".utf8))
        XCTAssertEqual(Credentials.securityToolData(Data("x\r\n".utf8)), Data("x".utf8))
    }

    func testEmptySecurityToolOutputIsNoAnswer() {
        XCTAssertNil(Credentials.securityToolData(Data()))
        XCTAssertNil(Credentials.securityToolData(Data("\n".utf8)))
    }

    /// `security -w` prints hex when the data holds a non-ASCII byte or a newline.
    func testHexOutputIsDecoded() {
        XCTAssertEqual(Credentials.securityToolData(Data("7b2261223a22c3a9227d\n".utf8)),
                       Data(#"{"a":"é"}"#.utf8))
        XCTAssertEqual(Credentials.securityToolData(Data("7b0a2261223a317d".utf8)),
                       Data("{\n\"a\":1}".utf8))
    }

    func testPlainJsonIsNotDecodedAsHex() {
        let json = Data(#"{"claudeAiOauth":{"accessToken":"abcdef"}}"#.utf8)
        XCTAssertEqual(Credentials.securityToolData(json), json)
    }

    func testExitCodesMapToWhatToDoNext() {
        let ok = Data("{}\n".utf8)
        XCTAssertEqual(Credentials.classifyToolRead(status: 0, output: ok), .data(Data("{}".utf8)))
        XCTAssertEqual(Credentials.classifyToolRead(status: 0, output: Data()), .failed)
        XCTAssertEqual(Credentials.classifyToolRead(status: 44, output: Data()), .notFound)
        for refused: Int32 in [128, 51, 36] {
            XCTAssertEqual(Credentials.classifyToolRead(status: refused, output: Data()), .refused)
        }
        XCTAssertEqual(Credentials.classifyToolRead(status: 1, output: Data()), .failed)
    }

    private func sh(_ script: String, timeout: TimeInterval = 5) -> (status: Int32, output: Data)? {
        Credentials.runTool(URL(fileURLWithPath: "/bin/sh"), ["-c", script], timeout: timeout)
    }

    func testRunToolReturnsOutputAndStatus() {
        let r = sh("printf 'hi\\n'; exit 3")
        XCTAssertEqual(r?.status, 3)
        XCTAssertEqual(r?.output, Data("hi\n".utf8))
    }

    func testRunToolTimesOutAndStopsTheProgram() {
        let start = Date()
        XCTAssertNil(sh("sleep 10", timeout: 0.3))
        XCTAssertLessThan(Date().timeIntervalSince(start), 3)
    }

    func testRunToolReturnsNilWhenTheProgramDoesNotExist() {
        XCTAssertNil(Credentials.runTool(URL(fileURLWithPath: "/nonexistent/aium"), [], timeout: 1))
    }
}
