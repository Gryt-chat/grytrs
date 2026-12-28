#if os(iOS) && !SWIFT_PACKAGE
import XCTest
@testable import GrytApp

final class MovingPictureTests: XCTestCase {
    func testAFrameIsFoundByTheClock() {
        XCTAssertTrue(Frames.place([100, 50, 100], 0) == (0, 100))
        XCTAssertTrue(Frames.place([100, 50, 100], 120) == (1, 30))
        XCTAssertTrue(Frames.place([100, 50, 100], 260) == (0, 90))
    }

    func testAPlayerPageCantBeBrokenOutOf() {
        XCTAssertFalse(LinkPlayer.page("https://a.example/?b=\"><script>", nil).contains("<script>"))
    }
}
#endif
