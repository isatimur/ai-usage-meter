import XCTest
@testable import AIUsageMeter

final class CacheFactTests: XCTestCase {
    func testHiddenWhenNothingSaved() {
        XCTAssertNil(CacheFact.line(saved: nil, incomplete: false, period: "today"))
        XCTAssertNil(CacheFact.line(saved: 0, incomplete: false, period: "today"))
        XCTAssertNil(CacheFact.line(saved: 0.004, incomplete: false, period: "today"))
    }

    func testSmallAmountHasNoCoffee() {
        let text = CacheFact.line(saved: 1.5, incomplete: false, period: "today")
        XCTAssertEqual(text, "Prompt cache saved you about $1.50 today")
    }

    func testCoffeesRoundDown() {
        XCTAssertTrue(CacheFact.line(saved: 4.0, incomplete: false, period: "today")!.hasSuffix("That is a coffee ☕"))
        XCTAssertTrue(CacheFact.line(saved: 12.4, incomplete: false, period: "this week")!.hasSuffix("That is 3 coffees ☕"))
    }

    func testIncompleteSaysAtLeast() {
        XCTAssertTrue(CacheFact.line(saved: 2, incomplete: true, period: "today")!.contains("at least"))
    }

    func testDecodesOldAndNewSummaryJSON() throws {
        let d = JSONDecoder()
        d.keyDecodingStrategy = .convertFromSnakeCase
        let totals = #"{"input":1,"output":1,"cache_read":0,"cache_write":0,"cost_usd":0,"sessions":0,"cost_incomplete":false}"#
        let old = #"{"total":\#(totals),"by_tool":{},"by_model":{},"by_project":{},"by_day":[],"cost_incomplete":false}"#
        XCTAssertNil(try d.decode(Summary.self, from: Data(old.utf8)).cacheSavedUsd)
        let new = old.dropLast() + #","cache_saved_usd":2.5,"cache_saved_incomplete":true}"#
        let s = try d.decode(Summary.self, from: Data(new.utf8))
        XCTAssertEqual(s.cacheSavedUsd, 2.5)
        XCTAssertEqual(s.cacheSavedIncomplete, true)
    }
}
