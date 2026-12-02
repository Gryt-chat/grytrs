import XCTest

final class CallUITests: GrytUITestCase {
    func testStartACall() throws {
        guard let peer = env["GRYT_TEST_CALL_PEER"] else { throw XCTSkip("GRYT_TEST_CALL_PEER names a member who answers a call with a tone") }
        app.buttons["Messages"].tap()
        app.buttons["New message"].tap()
        let person = app.buttons["Message \(peer) on Harbour"]
        XCTAssert(person.waitForExistence(timeout: 10), "\(peer) isn't offered")
        person.tap()
        app.buttons["Start a call"].tap()
        XCTAssert(app.buttons["Leave"].waitForExistence(timeout: 10), "the call never opened")
        XCTAssert(app.descendants(matching: .any)["\(peer), speaking"].waitForExistence(timeout: 30), "\(peer) never picked up")
        shot("dm-call")
        app.buttons["Leave"].tap()
        XCTAssert(app.buttons["Start a call"].waitForExistence(timeout: 5))
    }

    func testAnswerACall() throws {
        guard let peer = env["GRYT_TEST_RINGING_PEER"] else { throw XCTSkip("GRYT_TEST_RINGING_PEER names a member who keeps ringing you") }
        let answer = app.buttons["Answer"]
        XCTAssert(answer.waitForExistence(timeout: 60), "\(peer) never rang")
        shot("ringing")
        answer.tap()
        XCTAssert(app.buttons["Leave"].waitForExistence(timeout: 10), "the call never opened")
        XCTAssert(app.descendants(matching: .any)["\(peer), speaking"].waitForExistence(timeout: 30), "\(peer) isn't heard")
        XCTAssert(answer.waitForNonExistence(timeout: 5), "the ring is still showing")
        app.buttons["Leave"].tap()
        XCTAssert(app.buttons["Leave"].waitForNonExistence(timeout: 5))
    }

    func testDeclineACall() throws {
        guard let peer = env["GRYT_TEST_RINGING_PEER"] else { throw XCTSkip("GRYT_TEST_RINGING_PEER names a member who keeps ringing you") }
        let decline = app.buttons["Decline"]
        XCTAssert(decline.waitForExistence(timeout: 60), "\(peer) never rang")
        decline.tap()
        XCTAssert(decline.waitForNonExistence(timeout: 5), "the ring is still showing")
    }
}
