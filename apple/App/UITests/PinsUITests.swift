import XCTest

final class PinsUITests: GrytUITestCase {
    func testPinFromTheHoldMenu() {
        if !wide { app.buttons["general"].tap() }
        let field = app.textFields["Message #general"]
        XCTAssert(field.waitForExistence(timeout: 10))
        field.tap()
        let text = "Pin me \(Int(Date().timeIntervalSince1970) % 10000)"
        field.typeText(text)
        app.buttons["Send"].tap()
        let sent = app.staticTexts[text].firstMatch
        XCTAssert(sent.waitForExistence(timeout: 10))

        sent.press(forDuration: 1)
        XCTAssert(app.buttons["Pin"].waitForExistence(timeout: 3), "the hold menu never opened")
        shot("hold")
        app.buttons["Pin"].tap()

        app.buttons["Pinned messages"].tap()
        XCTAssert(app.staticTexts["Pinned messages"].waitForExistence(timeout: 3))
        XCTAssert(app.buttons.containing(.staticText, identifier: text).firstMatch.waitForExistence(timeout: 5), "the pin isn't in the list")
        shot("pins")
        app.buttons.containing(.staticText, identifier: text).firstMatch.tap()
        XCTAssert(app.staticTexts["Pinned messages"].waitForNonExistence(timeout: 3))

        sent.press(forDuration: 1)
        XCTAssert(app.buttons["Unpin"].waitForExistence(timeout: 3), "the menu doesn't know it's pinned")
        app.buttons["Unpin"].tap()
        app.buttons["Pinned messages"].tap()
        XCTAssert(app.buttons.containing(.staticText, identifier: text).firstMatch.waitForNonExistence(timeout: 5), "unpinning didn't take")
    }
}
