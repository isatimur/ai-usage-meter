import SwiftUI
import XCTest
@testable import AIUsageMeter

@MainActor
final class SettingsWindowTests: XCTestCase {
    private var policies: [NSApplication.ActivationPolicy] = []
    private var raised: [NSWindow] = []

    private func makeWindow() -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 200, height: 100),
            styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        return window
    }

    private func makeSettings(openTimeout: TimeInterval = 60) -> SettingsWindow {
        SettingsWindow(
            setPolicy: { self.policies.append($0) },
            bringForward: { self.raised.append($0) },
            openTimeout: openTimeout)
    }

    private func runMainQueue(for seconds: TimeInterval = 0.05) {
        RunLoop.current.run(until: Date().addingTimeInterval(seconds))
    }

    func testAWindowThatAppearsAfterTheClickComesToTheFront() {
        let settings = makeSettings()
        let window = makeWindow()
        settings.show {}
        runMainQueue()
        XCTAssertTrue(raised.isEmpty)
        settings.attach(window)
        runMainQueue()
        XCTAssertTrue(raised.last === window)
        XCTAssertEqual(policies.last, .regular)
    }

    func testAnOpenWindowComesToTheFrontOnTheNextClick() {
        let settings = makeSettings()
        let window = makeWindow()
        settings.attach(window)
        runMainQueue()
        raised = []
        settings.show {}
        XCTAssertTrue(raised.last === window)
    }

    func testTheRealWindowIsFoundThroughItsContent() {
        let window = makeWindow()
        window.contentView = NSHostingView(rootView: Color.clear.background(SettingsWindowReader()))
        window.contentView?.layoutSubtreeIfNeeded()
        XCTAssertTrue(SettingsWindow.shared.window === window)
        runMainQueue()
        window.close()
    }

    func testTheWindowComesToTheSpaceInUse() {
        let settings = makeSettings()
        let window = makeWindow()
        window.collectionBehavior = [.canJoinAllSpaces]
        settings.attach(window)
        XCTAssertTrue(window.collectionBehavior.contains(.moveToActiveSpace))
        XCTAssertFalse(window.collectionBehavior.contains(.canJoinAllSpaces))
    }

    func testTheDockIconGoesAwayWithTheWindowAndComesBackWithoutTheButton() {
        let settings = makeSettings()
        let window = makeWindow()
        settings.attach(window)
        window.close()
        XCTAssertEqual(policies.last, .accessory)
        NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: window)
        XCTAssertEqual(policies.last, .regular)
    }

    func testAnOldWindowNoLongerChangesTheDockIcon() {
        let settings = makeSettings()
        let old = makeWindow()
        let new = makeWindow()
        settings.attach(old)
        settings.attach(new)
        old.close()
        XCTAssertEqual(policies.last, .regular)
        new.close()
        XCTAssertEqual(policies.last, .accessory)
    }

    func testTheDockIconGoesAwayWhenNoWindowOpens() {
        let settings = makeSettings(openTimeout: 0.05)
        settings.show {}
        XCTAssertEqual(policies.last, .regular)
        runMainQueue(for: 0.3)
        XCTAssertEqual(policies.last, .accessory)
    }
}
