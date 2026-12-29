import XCTest

final class ChannelUITests: GrytUITestCase {
    func testSendAndReadBack() {
        let me = app.launchEnvironment["GRYT_DEV_NICKNAME"]!
        if !wide {
            app.buttons["general"].tap()
            XCTAssert(app.buttons["Back"].waitForExistence(timeout: 3))
        }
        let field = app.textViews["Message #general"]
        XCTAssert(field.waitForExistence(timeout: 10), "the composer never showed")
        field.tap()
        let text = "Hello from \(me) \(Int(Date().timeIntervalSince1970) % 10000)"
        field.typeText(text)
        app.buttons["Send"].tap()
        XCTAssert(app.staticTexts[text].waitForExistence(timeout: 10), "the sent message never came back")
        XCTAssertEqual(field.value as? String ?? "", "Message #general")
        shot("channel")
        if !wide {
            app.buttons["Back"].tap()
            XCTAssert(app.buttons["general"].waitForExistence(timeout: 3))
        }
    }

    func testMoveAChannel() throws {
        guard let other = env["GRYT_TEST_BELOW"] else { throw XCTSkip("GRYT_TEST_BELOW names the channel under general, on a server where members manage channels") }
        if app.buttons["Not now"].waitForExistence(timeout: 5) { app.buttons["Not now"].tap() }
        let (row, below) = (app.buttons["general"], app.buttons[other])
        XCTAssertLessThan(row.frame.minY, below.frame.minY)
        row.press(forDuration: 1)
        XCTAssert(app.buttons["Move down"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Move up"].exists, "the first channel can't go up")
        shot("move-channel")
        app.buttons["Move down"].tap()
        let moved = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in MainActor.assumeIsolated { row.frame.minY > below.frame.minY } }, object: nil)
        XCTAssertEqual(XCTWaiter().wait(for: [moved], timeout: 10), .completed, "the channel stayed where it was")
        shot("channel-moved")
    }
}
