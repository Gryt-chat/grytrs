#if os(iOS) && !SWIFT_PACKAGE
import XCTest
@testable import GrytApp

@MainActor final class EmojiFieldTests: XCTestCase {
    private let dot: CGImage = UIGraphicsImageRenderer(size: CGSize(width: 4, height: 4)).image { _ in }.cgImage!

    private func field(_ text: String) -> NSAttributedString {
        let font = UIFont.systemFont(ofSize: 16)
        return .drawn(text, [.font: font], font: font) { [":cat:", "🎉"].contains($0) ? self.dot : nil }
    }

    func testAnEmojiIsOneCharacterThatKeepsWhatWasTyped() {
        let shown = field("hi :cat: 🎉 :nope: 12:30")
        XCTAssertEqual(shown.string, "hi \u{fffc} \u{fffc} :nope: 12:30")
        XCTAssertEqual(shown.typed, "hi :cat: 🎉 :nope: 12:30")
        XCTAssertEqual(shown.typed(in: NSRange(location: 2, length: 2)), " :cat:")
    }

    func testTheCaretKeepsItsPlace() {
        let shown = field("a:cat:b")
        XCTAssertEqual((0 ... 3).map(shown.typedOffset), [0, 1, 6, 7])
        XCTAssertEqual([0, 1, 3, 6, 7].map(shown.shownOffset), [0, 1, 2, 2, 3])
        XCTAssertEqual(field("").shownOffset(0), 0)
    }

    func testSuggestionsStartAtTwoLettersAndStopAtTheSecondColon() {
        let term = { (text: String) in ComposerEdit(text: text, selection: NSRange(location: text.utf16.count, length: 0)).emojiQuery?.term }
        XCTAssertEqual([term("hi :ca"), term(":c"), term("12:30"), term(":cat:"), term(":cat x")], ["ca", nil, nil, nil, nil])
    }

    func testAPageLeavesPastTheMiddleOrWithAFlick() {
        XCTAssertTrue(SwipeBack.leaves(at: 250, speed: 0, width: 400))
        XCTAssertTrue(SwipeBack.leaves(at: 60, speed: 900, width: 400))
        XCTAssertFalse(SwipeBack.leaves(at: 150, speed: 100, width: 400))
        XCTAssertFalse(SwipeBack.leaves(at: 250, speed: -900, width: 400))
    }
}
#endif
