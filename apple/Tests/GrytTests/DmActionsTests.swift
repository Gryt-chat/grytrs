#if os(iOS) && !SWIFT_PACKAGE
import Gryt
import XCTest
@testable import GrytApp

@MainActor final class DmActionsTests: XCTestCase {
    func testOnlyASidewaysDragTowardsTheMiddleMovesABubble() {
        XCTAssertTrue(DmPull.starts(from: 200, moving: CGPoint(x: 300, y: 40), left: false))
        XCTAssertTrue(DmPull.starts(from: 20, moving: CGPoint(x: -300, y: 40), left: true))
        XCTAssertFalse(DmPull.starts(from: 20, moving: CGPoint(x: 300, y: 0), left: false))
        XCTAssertFalse(DmPull.starts(from: 200, moving: CGPoint(x: -300, y: 0), left: false))
        XCTAssertFalse(DmPull.starts(from: 200, moving: CGPoint(x: 100, y: 300), left: false))
        XCTAssertTrue(DmPull(distance: 300).armed && DmPull(distance: 300).shown == 1 && !DmPull(distance: 63).armed)
    }

    func testTheMenuStaysOnTheScreen() {
        let low = DmHoldMenu.spot(message: CGRect(x: 0, y: 700, width: 80, height: 40), bar: 74, menu: 250, inside: 8 ... 760)
        XCTAssertTrue(low.scale == 1 && low.top + 74 + 40 + 12 + 250 == 760)
        let middle = DmHoldMenu.spot(message: CGRect(x: 0, y: 300, width: 80, height: 40), bar: 74, menu: 250, inside: 8 ... 760)
        XCTAssertTrue(middle.top == 226)
        let tall = DmHoldMenu.spot(message: CGRect(x: 0, y: -200, width: 80, height: 1200), bar: 74, menu: 250, inside: 8 ... 760)
        XCTAssertTrue(tall.scale < 1 && tall.top == 8)
    }

    func testAReplySaysWhoItAnswers() {
        func by(_ id: String) -> Message { Message(conversationId: "c", messageId: "m", senderId: id, nickname: id, text: "Hi") }
        XCTAssertTrue(DmQuote.label("me", "me", by("Otter"), me: "me", group: false) == "You replied")
        XCTAssertTrue(DmQuote.label("Otter", "Otter", by("me"), me: "me", group: false) == "Replied to you")
        XCTAssertTrue(DmQuote.label("me", "me", by("me"), me: "me", group: false) == "You replied to yourself")
        XCTAssertTrue(DmQuote.label("Otter", "Otter", by("Swift"), me: "me", group: true) == "Otter replied to Swift")
        XCTAssertTrue(DmQuote.label("Otter", "Otter", nil, me: "me", group: false) == "Replied to a message")
    }
}
#endif
