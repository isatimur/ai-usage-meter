import XCTest
@testable import AIUsageMeter

@MainActor
final class SettingsWindowTests: XCTestCase {
    private var policies: [NSApplication.ActivationPolicy] = []

    private func makeWindow() -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 200, height: 100),
            styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        return window
    }

    private func makeSettings() -> SettingsWindow {
        SettingsWindow { self.policies.append($0) }
    }

    func testShowOpensTheWindowAndPutsItOnScreen() {
        let settings = makeSettings()
        let window = makeWindow()
        settings.show { settings.attach(window) }
        XCTAssertTrue(window.isVisible)
        XCTAssertEqual(policies.last, .regular)
        window.close()
    }

    func testShowBringsAnOpenWindowBackToTheFront() {
        let settings = makeSettings()
        let window = makeWindow()
        settings.attach(window)
        window.orderOut(nil)
        settings.show {}
        XCTAssertTrue(window.isVisible)
        window.close()
    }

    func testTheWindowComesToTheSpaceInUse() {
        let settings = makeSettings()
        let window = makeWindow()
        settings.attach(window)
        XCTAssertTrue(window.collectionBehavior.contains(.moveToActiveSpace))
        XCTAssertEqual(window.level, .normal)
        window.close()
    }

    func testTheDockIconGoesAwayWithTheWindowAndComesBack() {
        let settings = makeSettings()
        let window = makeWindow()
        settings.attach(window)
        window.close()
        XCTAssertEqual(policies.last, .accessory)
        settings.show {}
        XCTAssertEqual(policies.last, .regular)
        window.close()
        XCTAssertEqual(policies.last, .accessory)
    }
}
