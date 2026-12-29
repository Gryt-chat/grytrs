#if os(iOS) && !SWIFT_PACKAGE
import XCTest
import Gryt
@testable import GrytApp

@MainActor
final class InboxTests: XCTestCase {
    private func decode(_ json: String) throws -> Event {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return try decoder.decode(Event.self, from: Data(json.utf8))
    }

    func testTheInboxDecodesAsRustDrawsIt() throws {
        let row = #"{"id":"a","kind":"channel","badge":"mention","emoji":null,"host":"h","conversation_id":"c","message_id":"a","people":["u"],"parts":[{"text":"Finch","bold":true},{"text":" mentioned you","bold":false}],"age":"4\u00a0h","picture":{"id":"f","name":"owl.png","state":"image","size":"1 MB","width":4,"height":3,"url":"http://h/f","full":null,"sealed":false,"voice":null},"read":false}"#
        let event = try decode(#"{"type":"notices","unseen":1,"requests":{"kind":"friend","title":"Friend requests","line":"Finch + 7 others","people":[{"host":"h","id":"u"}],"unread":true},"message_requests":{"kind":"request","title":"Message requests","line":"Wren","people":[],"unread":false},"groups":[{"title":"Today","rows":[\#(row)],"short":null}]}"#)
        guard case let .notices(inbox) = event else { return XCTFail("\(event)") }
        XCTAssertEqual([inbox.requests?.line, inbox.groups[0].title, inbox.groups[0].rows[0].parts.map(\.text).joined(), inbox.groups[0].rows[0].picture?.url], ["Finch + 7 others", "Today", "Finch mentioned you", "http://h/f"])
        XCTAssertEqual(inbox.unseen, 1)
        XCTAssertEqual(inbox.messageRequests?.line, "Wren")
    }

    func testARequestAndTheLimitsOfAChatDecode() throws {
        let event = try decode(#"{"type":"message_requests","requests":[{"id":"dm_1","person":{"id":"u","nickname":"Wren","picture":null},"group":false,"text":"hi"},{"id":"dm_2","person":{"id":"v","nickname":null},"group":true,"text":null}]}"#)
        guard case let .messageRequests(list) = event else { return XCTFail("\(event)") }
        XCTAssertEqual(list.map(\.text), ["hi", nil])
        let chats = try decode(#"{"type":"dms","conversations":[{"id":"dm_1","kind":"dm","title":"Wren","members":[],"themes":true,"request":{"hint":null,"files":"No files yet","max":1000,"too_long":"Too long"}}]}"#)
        guard case let .dms(open) = chats else { return XCTFail("\(chats)") }
        XCTAssertEqual([open[0].request?.hint, open[0].request?.tooLong], [nil, "Too long"])
    }

    func testAFoundMessageSaysWhereItIs() throws {
        let event = try decode(#"{"type":"dm_found","query":"co","hits":[{"conversation_id":"c","message_id":"m","sender_id":"u","text":"\u0002Co\u0003ffee","created_at":"2026-12-27T09:00:00.000Z"}]}"#)
        guard case let .dmFound(query, hits) = event else { return XCTFail("\(event)") }
        XCTAssertEqual([query, hits[0].conversationId, hits[0].messageId, hits[0].text], ["co", "c", "m", "\u{2}Co\u{3}ffee"])
    }

    func testTimesAreShort() {
        let now = MessageTimes.parse("2026-12-27T12:00:00Z")!
        let ago = { shortAgo($0, now: now) }
        XCTAssertEqual([ago("2026-12-27T11:59:30Z"), ago("2026-12-27T11:15:00Z"), ago("2026-12-26T23:00:00Z"), ago("2026-12-25T12:00:00Z"), ago("2026-12-01T12:00:00Z"), ago(nil)], ["now", "45m", "13h", "2d", "3w", ""])
    }
}
#endif
