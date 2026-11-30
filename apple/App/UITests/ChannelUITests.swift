import XCTest

final class ChannelUITests: GrytUITestCase {
    func testSendAndReadBack() {
        let me = app.launchEnvironment["GRYT_DEV_NICKNAME"]!
        if !wide {
            app.buttons["general"].tap()
            XCTAssert(app.buttons["Back"].waitForExistence(timeout: 3))
        }
        let field = app.textFields["Message #general"]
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
}
