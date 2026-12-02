import XCTest

final class MessagesUITests: GrytUITestCase {
    func testMessageSomebody() throws {
        guard let peer = env["GRYT_TEST_PEER"] else { throw XCTSkip("GRYT_TEST_PEER names a member who answers DMs") }
        app.buttons["Messages"].tap()
        app.buttons["New message"].tap()
        let person = app.buttons["Message \(peer) on Harbour"]
        XCTAssert(person.waitForExistence(timeout: 10), "\(peer) isn't offered")
        shot("new-message")
        person.tap()
        let field = app.textFields["Message \(peer)"]
        XCTAssert(field.waitForExistence(timeout: 10), "the conversation never opened")
        field.tap()
        let text = "Hi \(Int(Date().timeIntervalSince1970) % 10000)"
        field.typeText(text)
        app.buttons["Send"].tap()
        XCTAssert(app.staticTexts[text].waitForExistence(timeout: 10), "the sent message isn't shown")
        XCTAssert(app.staticTexts["\(peer) got: \(text)"].waitForExistence(timeout: 30), "no answer arrived")
        shot("dm")
        app.buttons["Back"].tap()
        XCTAssert(app.buttons[peer].waitForExistence(timeout: 3), "the conversation isn't listed")
        shot("messages")
    }
}
