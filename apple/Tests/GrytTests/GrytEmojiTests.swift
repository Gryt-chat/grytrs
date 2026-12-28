#if os(iOS) && !SWIFT_PACKAGE
import XCTest
@testable import GrytApp

final class GrytEmojiTests: XCTestCase {
    func testThePackKnowsTonedJoinedKeycapAndFlagEmoji() throws {
        let pack = try XCTUnwrap(EmojiPack(Bundle.main.url(forResource: "fluent-color", withExtension: "pack")))
        XCTAssertGreaterThan(pack.count, 3000)
        for emoji in ["😊", "👋🏽", "🧑‍💻", "❤️", "1️⃣", "🇳🇴", "🏴"] as [Character] { XCTAssertNotNil(pack.entry(emoji), "\(emoji)") }
        for plain in ["1", "a", "é", "#"] as [Character] { XCTAssertNil(pack.entry(plain), "\(plain)") }
        for words in ["©", "™", "↔"] as [Character] { XCTAssertFalse(EmojiPack.isPicture(words), "\(words)") }
        for emoji in ["😊", "©️", "🇳🇴", "❤️"] as [Character] { XCTAssertTrue(EmojiPack.isPicture(emoji), "\(emoji)") }
        XCTAssertEqual(try XCTUnwrap(EmojiPack.decode(XCTUnwrap(pack.picture("🔥")))).width, 128)
    }
}
#endif
