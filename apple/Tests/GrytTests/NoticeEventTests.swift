import XCTest
@testable import Gryt

final class NoticeEventTests: XCTestCase {
    private func decode(_ json: String) throws -> Event {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return try decoder.decode(Event.self, from: Data(json.utf8))
    }

    func testANoticeComesWithItsButtonsAndClearsWithoutText() throws {
        let shown = try decode(#"{"type":"dm_notice","conversation_id":"dm_1","peer":"Ada","text":"Lost track.","actions":[{"label":"Rejoin","action":"ask"}]}"#)
        guard case let .dmNotice(id, peer, text, actions) = shown else { return XCTFail("\(shown)") }
        XCTAssertEqual([id, peer, text, actions.first?.label, actions.first?.action], ["dm_1", "Ada", "Lost track.", "Rejoin", "ask"])
        let cleared = try decode(#"{"type":"dm_notice","conversation_id":"dm_1","peer":"Ada","text":null,"actions":[]}"#)
        XCTAssertEqual(cleared, .dmNotice(conversationId: "dm_1", peer: "Ada", text: nil, actions: []))
    }

    func testKeyProblemsBeforeDmsStartAreRead() throws {
        XCTAssertEqual(try decode(#"{"type":"mls_error","message":"Trying again."}"#), .mlsError("Trying again."))
        XCTAssertEqual(try decode(#"{"type":"mls_other_identity","registered":false}"#), .mlsOtherIdentity(registered: false))
    }

    func testAnApprovalAskCarriesEveryLine() throws {
        let event = try decode(#"{"type":"approve_ask","ask_id":"a1","title":"T","body":"B","approve":"Approve","not_me":"Not me","not_me_title":"NT","not_me_body":"NB"}"#)
        guard case let .approveAsk(ask) = event else { return XCTFail("\(event)") }
        XCTAssertEqual([ask.askId, ask.title, ask.body, ask.approve, ask.notMe, ask.notMeTitle, ask.notMeBody], ["a1", "T", "B", "Approve", "Not me", "NT", "NB"])
    }
}
