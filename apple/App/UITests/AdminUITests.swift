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

    func testBanAndUnban() throws {
        guard let peer = env["GRYT_TEST_MOD_PEER"] else { throw XCTSkip("GRYT_TEST_MOD_PEER names a member the test may ban and unban") }
        if !wide { app.buttons["Who's about"].tap() }
        let row = app.descendants(matching: .any)[peer].firstMatch
        XCTAssert(row.waitForExistence(timeout: 5), "\(peer) isn't in the member list")
        row.press(forDuration: 1)
        let ban = app.buttons["Ban from server"]
        XCTAssert(ban.waitForExistence(timeout: 3), "no moderation items in the member menu")
        XCTAssert(app.buttons["Kick from server"].exists && app.buttons["Report"].exists)
        ban.tap()
        let phrase = app.textFields["Type \(peer) to confirm"]
        XCTAssert(phrase.waitForExistence(timeout: 3))
        app.textFields["Reason (optional — shown to them)"].tap()
        app.textFields["Reason (optional — shown to them)"].typeText("UI test")
        phrase.tap()
        phrase.typeText(peer.lowercased())
        shot("ban")
        app.buttons["Ban"].tap()
        XCTAssert(phrase.waitForNonExistence(timeout: 3))
        let done = app.staticTexts["Banned."]
        XCTAssert(done.waitForExistence(timeout: 5), "the server never confirmed the ban")
        done.tap()
        if !wide {
            app.buttons["Close"].firstMatch.tap()
            XCTAssert(app.staticTexts["Members"].waitForNonExistence(timeout: 3))
        }
        openSettings()
        app.buttons["Moderation"].tap()
        let unban = app.buttons["Unban \(peer)"]
        XCTAssert(unban.waitForExistence(timeout: 5), "the ban isn't listed")
        shot("bans")
        unban.tap()
        XCTAssert(unban.waitForNonExistence(timeout: 5), "the unban didn't land")
    }
}
