import XCTest
@testable import AIUsageMeter

@MainActor
final class AccountTests: XCTestCase {
    private var home = ""
    private var changes = 0

    override func setUp() async throws {
        home = NSTemporaryDirectory() + "aium-accounts-" + UUID().uuidString
        try FileManager.default.createDirectory(
            atPath: home + "/.claude-work/projects", withIntermediateDirectories: true)
        changes = 0
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(atPath: home)
    }

    private func editor() -> AccountEditor {
        let editor = AccountEditor(home: home) { self.changes += 1 }
        editor.load()
        return editor
    }

    private func editorWithWork() -> AccountEditor {
        let e = editor()
        e.newName = "Work"
        e.newFolder = "~/.claude-work"
        e.add()
        return e
    }

    func testStartsWithTheDefaultAccounts() {
        let e = editor()
        XCTAssertEqual(e.accounts.map(\.tool), ["Claude", "Codex"])
        XCTAssertTrue(e.accounts.allSatisfy(\.isDefault))
        XCTAssertEqual(changes, 0)
    }

    func testAddShowsTheAccountClearsTheFormAndAsksForARefresh() {
        let e = editorWithWork()
        XCTAssertNil(e.error)
        XCTAssertEqual(e.accounts.map(\.name), ["Default", "Work", "Default"])
        XCTAssertTrue(e.accounts[1].found)
        XCTAssertEqual(e.newName, "")
        XCTAssertEqual(e.newFolder, "")
        XCTAssertEqual(changes, 1)
    }

    func testARefusedAccountKeepsTheFormAndSaysWhy() {
        let e = editor()
        e.newName = "Work"
        e.newFolder = "relative"
        e.add()
        XCTAssertTrue(e.error?.contains("full path") == true, e.error ?? "no error")
        XCTAssertEqual(e.newFolder, "relative")
        XCTAssertEqual(changes, 0)
    }

    func testAddNeedsANameAndAFolder() {
        let e = editor()
        e.newName = " "
        e.newFolder = "/x"
        XCTAssertFalse(e.canAdd)
        e.newName = "Work"
        XCTAssertTrue(e.canAdd)
    }

    func testRenameAndRemove() {
        let e = editorWithWork()
        e.rename(e.accounts[1], to: "Client")
        XCTAssertEqual(e.accounts[1].name, "Client")
        e.rename(e.accounts[1], to: "Client ")
        XCTAssertEqual(changes, 2)
        e.remove(e.accounts[1])
        XCTAssertEqual(e.accounts.count, 2)
        XCTAssertEqual(changes, 3)
    }

    func testTheDefaultAccountCanBeNamed() {
        let e = editor()
        e.rename(e.accounts[0], to: "Personal")
        XCTAssertEqual(e.accounts[0].name, "Personal")
        XCTAssertTrue(e.accounts[0].isDefault)
    }

    func testABrokenFileShowsAnError() throws {
        let data = home + "/Library/Application Support/ai-usage-meter"
        try FileManager.default.createDirectory(atPath: data, withIntermediateDirectories: true)
        try "{ not json".write(toFile: data + "/accounts.json", atomically: true, encoding: .utf8)
        XCTAssertTrue(editor().error?.contains("accounts.json") == true)
    }

    func testABadEntryStillShowsTheGoodAccounts() throws {
        let data = home + "/Library/Application Support/ai-usage-meter"
        try FileManager.default.createDirectory(atPath: data, withIntermediateDirectories: true)
        let list = #"{"accounts":[{"tool":"Claude","name":"Work","folder":"~/.claude-work"},{"tool":"Codex"}]}"#
        try list.write(toFile: data + "/accounts.json", atomically: true, encoding: .utf8)
        let e = editor()
        XCTAssertEqual(e.accounts.map(\.name), ["Default", "Work", "Default"])
        XCTAssertTrue(e.error?.contains("account 2") == true, e.error ?? "no error")
        e.remove(e.accounts[1])
        XCTAssertEqual(changes, 0)
        XCTAssertEqual(try String(contentsOfFile: data + "/accounts.json", encoding: .utf8), list)
    }

    func testAMissingFolderShowsItsProblem() {
        let e = editor()
        XCTAssertNil(e.accounts[0].problem)
        e.newName = "Gone"
        e.newFolder = "~/gone"
        e.add()
        XCTAssertNil(e.error)
        XCTAssertTrue(e.accounts[1].problem?.contains("Gone") == true)
    }

    func testRefreshResultCarriesTheAccountProblems() throws {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        let json = #"{"ok":true,"account_problems":["bad entry"],"bytes_read":0,"events_added":0,"errors":[]}"#
        XCTAssertEqual(try d.decode(RefreshResult.self, from: Data(json.utf8)).accountProblems, ["bad entry"])
    }

    func testAccountKeysKeepTheirText() throws {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        let totals = #"{"input":1,"output":1,"cache_read":0,"cache_write":0,"cost_usd":0,"sessions":0,"cost_incomplete":false}"#
        let old = #"{"total":\#(totals),"by_tool":{},"by_model":{},"by_project":{},"by_day":[],"cost_incomplete":false}"#
        XCTAssertNil(try d.decode(Summary.self, from: Data(old.utf8)).byAccount)
        let new = old.dropLast() + #","by_account":{"Claude · my_work":\#(totals)}}"#
        let s = try d.decode(Summary.self, from: Data(new.utf8))
        XCTAssertEqual(s.byAccount?.keys.first, "Claude · my_work")
    }
}
