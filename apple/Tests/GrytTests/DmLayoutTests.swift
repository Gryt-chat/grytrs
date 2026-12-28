#if os(iOS) && !SWIFT_PACKAGE
import Gryt
import XCTest
@testable import GrytApp

final class DmLayoutTests: XCTestCase {
    func testARunJoinsUntilSomebodyElseTalksOrAPauseComes() {
        let start = Date(timeIntervalSince1970: 1_768_046_400)
        let list = [(0, "a"), (1, "a"), (2, "b"), (3, "a"), (20, "a"), (100, "a")].map { minute, sender in
            Message(conversationId: "c", messageId: "\(minute)", senderId: sender, nickname: nil, text: "hi", createdAt: start.addingTimeInterval(Double(minute) * 60).formatted(.iso8601))
        }
        let places = ChatLayout.places(list)
        XCTAssertEqual(places.map(\.first), [true, false, true, true, true, true])
        XCTAssertEqual(places.map(\.last), [false, true, true, true, true, true])
        XCTAssertEqual(places.map { $0.time != nil }, [true, false, false, false, false, true])
    }

    @MainActor func testARowIsDrawnAgainWhenItsMessageChanges() {
        let c = ServerConnection(server: JoinedServer(host: "h", name: "H"))
        let row = { (text: String, sender: String, pinned: Bool) in
            MessageView(message: Message(conversationId: "c", messageId: "m", senderId: sender, nickname: nil, text: text), place: .alone, connection: c, pinned: pinned) { _ in }
        }
        XCTAssertTrue(row("hi", "a", false) == row("hi", "a", false))
        XCTAssertFalse(row("hi", "a", false) == row("hi there", "a", false))
        XCTAssertFalse(row("hi", "a", false) == row("hi", "a", true))
        XCTAssertFalse(row("hi", "system", false) == row("hi", "system", false))
    }
}
#endif
