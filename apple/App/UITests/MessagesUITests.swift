import XCTest

final class MessagesUITests: GrytUITestCase {
    func testMessageSomebody() throws {
        guard let peer = env["GRYT_TEST_PEER"] else { throw XCTSkip("GRYT_TEST_PEER names a member who answers DMs") }
        app.buttons["Messages"].tap()
        app.buttons["New message"].tap()
        let person = app.buttons["\(peer) on Harbour"]
        XCTAssert(person.waitForExistence(timeout: 10), "\(peer) isn't offered")
        shot("new-message")
        person.tap()
        let field = app.textViews["Message \(peer)"]
        XCTAssert(field.waitForExistence(timeout: 10), "the conversation never opened")
        field.tap()
        let text = "Hi \(Int(Date().timeIntervalSince1970) % 10000)"
        field.typeText(text)
        app.buttons["Send"].tap()
        XCTAssert(app.staticTexts[text].waitForExistence(timeout: 10), "the sent message isn't shown")
        XCTAssert(app.staticTexts["\(peer) got: \(text)"].waitForExistence(timeout: 30), "no answer arrived")
        shot("dm")
        app.buttons["Back"].tap()
        XCTAssert(app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", peer)).firstMatch.waitForExistence(timeout: 3), "the conversation isn't listed")
        shot("messages")
    }

    func testCompareCodes() throws {
        guard let who = env["GRYT_TEST_DM_TO"] else { throw XCTSkip("GRYT_TEST_DM_TO names a member to message") }
        if app.buttons["Not now"].waitForExistence(timeout: 5) { app.buttons["Not now"].tap() }
        app.buttons["Messages"].tap()
        app.buttons["New message"].tap()
        XCTAssert(app.textFields["To"].waitForExistence(timeout: 10))
        app.textFields["To"].tap()
        app.textFields["To"].typeText(who)
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", who)).firstMatch.tap()
        app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", "\(who), Lights")).firstMatch.tap()
        XCTAssert(app.buttons["Compare codes"].waitForExistence(timeout: 5))
        app.buttons["Compare codes"].tap()
        XCTAssert(app.buttons["They match"].waitForExistence(timeout: 5), "no code came")
        app.buttons["Not the same"].tap()
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Don’t trust this key'")).firstMatch.waitForExistence(timeout: 5))
        shot("compare-codes")
        app.buttons["They match"].tap()
        XCTAssert(app.buttons["Compare codes, Compared"].waitForExistence(timeout: 5), "the match wasn't kept")
        shot("codes-compared")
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
        let friend = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "\(peer), ")).firstMatch
        XCTAssert(friend.waitForExistence(timeout: 15), "\(peer) never became a friend")
        shot("friends")
        friend.tap()
        XCTAssert(app.textViews["Message \(peer)"].waitForExistence(timeout: 10), "the conversation never opened")
    }
}

final class GroupsUITests: GrytUITestCase {
    func testStartAGroup() throws {
        guard let peers = env["GRYT_TEST_PEERS"]?.split(separator: ",").map(String.init), peers.count >= 2 else {
            throw XCTSkip("GRYT_TEST_PEERS names two members who answer DMs")
        }
        app.buttons["Messages"].tap()
        app.buttons["New message"].tap()
        app.buttons["Group chat"].tap()
        let name = app.textFields["Group name"]
        XCTAssert(name.waitForExistence(timeout: 5), "the group page never opened")
        name.tap()
        name.typeText("Crew")
        for peer in peers.prefix(2) {
            XCTAssert(app.buttons["\(peer) on Harbour"].waitForExistence(timeout: 10), "\(peer) isn't offered")
            app.buttons["\(peer) on Harbour"].tap()
        }
        shot("group-name")
        app.buttons["Create chat"].tap()
        let field = app.textViews["Message Crew"]
        XCTAssert(field.waitForExistence(timeout: 15), "the group never opened")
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

final class MessageListUITests: GrytUITestCase {
    func testFriendsAndRequestsInTheList() throws {
        guard let friend = env["GRYT_TEST_FRIEND"], let stranger = env["GRYT_TEST_STRANGER"] else { throw XCTSkip("GRYT_TEST_FRIEND asks to be friends, GRYT_TEST_STRANGER is somebody else") }
        if app.buttons["Not now"].waitForExistence(timeout: 5) { app.buttons["Not now"].tap() }
        app.buttons["Messages"].firstMatch.tap()
        let ask = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Friend requests'")).firstMatch
        XCTAssert(ask.waitForExistence(timeout: 60), "the request isn't in the list")
        shot("list-asked")
        ask.tap()
        XCTAssert(app.staticTexts["Wants to be friends"].waitForExistence(timeout: 5))
        shot("list-requests")
        app.buttons["Accept"].firstMatch.tap()
        XCTAssert(app.staticTexts["No friend requests."].waitForExistence(timeout: 10), "the request is still there")
        app.buttons["Back"].firstMatch.tap()
        let row = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "\(friend), ")).firstMatch
        XCTAssert(row.waitForExistence(timeout: 15), "the new friend isn't in the list")
        shot("list-friend")
        XCTAssert(ask.waitForNonExistence(timeout: 5), "nobody is asking any more")
        row.tap()
        XCTAssert(app.textViews["Message \(friend)"].waitForExistence(timeout: 10), "the chat never opened")
        app.buttons["Back"].firstMatch.tap()
        XCTAssert(row.waitForExistence(timeout: 5), "an empty chat pushed the friend out")
        app.buttons["New message"].tap()
        let other = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "\(stranger) on ")).firstMatch
        XCTAssert(other.waitForExistence(timeout: 10), "\(stranger) isn't offered")
        other.tap()
        app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@ AND label CONTAINS %@", stranger, "Lights")).firstMatch.tap()
        let add = app.buttons["Add friend"]
        XCTAssert(add.waitForExistence(timeout: 5), "chat info doesn't offer it")
        shot("info-add")
        add.tap()
        XCTAssert(app.buttons["Cancel friend request"].waitForExistence(timeout: 10), "the request didn't go out")
        shot("info-asked")
    }
}
