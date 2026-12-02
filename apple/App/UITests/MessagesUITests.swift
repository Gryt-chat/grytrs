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

final class FriendsUITests: GrytUITestCase {
    func testAddAFriendFromTheMemberList() throws {
        guard let peer = env["GRYT_TEST_PEER"] else { throw XCTSkip("GRYT_TEST_PEER names a member who accepts friend requests") }
        if !wide { app.buttons["Who's about"].tap() }
        let row = app.descendants(matching: .any)[peer].firstMatch
        XCTAssert(row.waitForExistence(timeout: 5), "\(peer) isn't in the member list")
        row.press(forDuration: 1)
        app.buttons["Add friend"].tap()
        XCTAssert(app.buttons["Add friend"].waitForNonExistence(timeout: 3))
        if !wide {
            app.buttons["Close"].firstMatch.tap()
            XCTAssert(app.staticTexts["Members"].waitForNonExistence(timeout: 3))
        }
        app.buttons["Messages"].tap()
        let friends = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Friends'")).firstMatch
        if !friends.waitForExistence(timeout: 5) { shot("no-friends-tab") }
        XCTAssert(friends.exists, "the Friends tab isn't there")
        friends.tap()
        XCTAssert(app.buttons["Message \(peer)"].waitForExistence(timeout: 15), "\(peer) never became a friend")
        shot("friends")
        app.buttons["Message \(peer)"].tap()
        XCTAssert(app.textFields["Message \(peer)"].waitForExistence(timeout: 10), "the conversation never opened")
    }
}

final class GroupsUITests: GrytUITestCase {
    func testStartAGroup() throws {
        guard let peers = env["GRYT_TEST_PEERS"]?.split(separator: ",").map(String.init), peers.count >= 2 else {
            throw XCTSkip("GRYT_TEST_PEERS names two members who answer DMs")
        }
        app.buttons["Messages"].tap()
        app.buttons["New message"].tap()
        app.buttons["New group"].tap()
        for peer in peers.prefix(2) {
            XCTAssert(app.buttons[peer].waitForExistence(timeout: 10), "\(peer) isn't offered")
            app.buttons[peer].tap()
        }
        app.buttons["Create group"].tap()
        let name = app.textFields["Name"]
        XCTAssert(name.waitForExistence(timeout: 15), "the group never arrived")
        name.tap()
        name.typeText("Crew")
        shot("group-name")
        app.buttons["Done"].tap()
        let field = app.textFields["Message Crew"]
        XCTAssert(field.waitForExistence(timeout: 10), "the group never opened")
        field.tap()
        let text = "Hi all \(Int(Date().timeIntervalSince1970) % 10000)"
        field.typeText(text)
        app.buttons["Send"].tap()
        for peer in peers.prefix(2) {
            XCTAssert(app.staticTexts["\(peer) got: \(text)"].waitForExistence(timeout: 30), "\(peer) didn't answer")
        }
        shot("group")
        app.buttons["Group settings"].tap()
        XCTAssert(app.staticTexts["Add people"].waitForExistence(timeout: 3))
        shot("group-settings")
        app.buttons["Done"].tap()
    }
}
