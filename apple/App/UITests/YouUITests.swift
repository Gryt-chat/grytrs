import XCTest

final class YouUITests: GrytUITestCase {
    func testNicknameReachesTheServer() {
        let me = app.launchEnvironment["GRYT_DEV_NICKNAME"]!
        let renamed = "\(me)bird"
        app.buttons["You"].tap()
        let field = app.textFields["Nickname"]
        XCTAssert(field.waitForExistence(timeout: 3))
        XCTAssertEqual(field.value as? String, me)
        shot("you")
        field.tap()
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: me.count) + renamed + "\n")
        app.buttons["Server"].tap()
        app.buttons["Who's about"].tap()
        XCTAssert(app.staticTexts[renamed].waitForExistence(timeout: 5), "the server never heard the new nickname")
        app.buttons["Close"].firstMatch.tap()
        XCTAssert(app.staticTexts["Members"].waitForNonExistence(timeout: 3))
        app.buttons["You"].tap()
        XCTAssert(field.waitForExistence(timeout: 3))
        field.tap()
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: renamed.count) + me + "\n")
    }

    func testPrivacySavesItselfAndExplainsCalls() {
        app.buttons["You"].tap()
        app.buttons["Who can reach me"].firstMatch.tap()
        XCTAssert(app.staticTexts["Privacy"].waitForExistence(timeout: 3))
        app.buttons["Nobody"].firstMatch.tap()
        XCTAssert(app.buttons["Nobody"].firstMatch.isSelected)
        app.buttons["Anyone who can message me"].tap()
        XCTAssert(app.staticTexts["Nobody can message you, so nobody can call"].waitForExistence(timeout: 3))
        shot("privacy")
        app.buttons["Friends"].firstMatch.tap()
        app.buttons["Back"].tap()
        XCTAssert(app.buttons["Who can reach me"].firstMatch.waitForExistence(timeout: 3))
    }
}
