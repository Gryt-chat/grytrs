import XCTest

final class AdminUITests: GrytUITestCase {
    func openSettings() {
        app.buttons.matching(NSPredicate(format: "label ENDSWITH 'hold for more'")).firstMatch.press(forDuration: 1.2)
        let open = app.buttons["Server settings"]
        XCTAssert(open.waitForExistence(timeout: 5), "the server menu has no Server settings, so this member can't manage anything")
        open.tap()
        XCTAssert(app.buttons["Invite a friend"].waitForExistence(timeout: 5))
    }

    func testOverviewAndInvites() {
        openSettings()
        XCTAssert(app.staticTexts["MEMBERS"].exists)
        shot("server-settings")
        app.buttons["Invites"].tap()
        let code = "step\(Int.random(in: 1000...9999))"
        let field = app.textFields["Custom code"]
        XCTAssert(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(code)
        app.buttons["Create invite"].tap()
        XCTAssert(app.buttons["Revoke \(code)"].waitForExistence(timeout: 5), "the new invite never came back")
        shot("invites")
        app.buttons["Copy \(code)"].tap()
        let toast = app.staticTexts["Copied invite link"]
        XCTAssert(toast.waitForExistence(timeout: 3))
        toast.tap()
        app.buttons["Revoke \(code)"].tap()
        XCTAssert(app.buttons["Revoke \(code)"].waitForNonExistence(timeout: 5), "the invite was never revoked")
        XCTAssert(app.staticTexts.containing(NSPredicate(format: "label CONTAINS 'Revoked'")).firstMatch.exists)
        app.buttons["Back"].tap()
        XCTAssert(app.textFields["Custom code"].waitForNonExistence(timeout: 3))
        app.buttons["Back"].tap()
        XCTAssert(app.buttons["Invite a friend"].waitForNonExistence(timeout: 3))
    }
}
