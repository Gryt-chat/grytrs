#if os(iOS) && !SWIFT_PACKAGE
import Gryt
import XCTest
@testable import GrytApp

final class ReplyPullTests: XCTestCase {
    func testAvatarColumnAndScrollingNeverArmAReply() {
        var edge = ReplyPull()
        edge.update(start: 55, translation: CGSize(width: 90, height: 0))
        XCTAssertEqual(edge.distance, 0)
        var scroll = ReplyPull()
        scroll.update(start: 80, translation: CGSize(width: 3, height: 18))
        scroll.update(start: 80, translation: CGSize(width: 90, height: 18))
        XCTAssertEqual(scroll.distance, 0)
        var reply = ReplyPull()
        reply.update(start: 56, translation: CGSize(width: 125, height: 2))
        XCTAssertEqual(reply.distance, 96)
    }
}
#endif
