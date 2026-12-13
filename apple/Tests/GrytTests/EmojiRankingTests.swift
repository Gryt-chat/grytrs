#if os(iOS) && !SWIFT_PACKAGE
import Gryt
import XCTest
@testable import GrytApp

final class EmojiRankingTests: XCTestCase {
    @MainActor func testMixedMatches() throws {
        let data = Data(#"[{"n":"scat","e":":scat:"},{"n":"cat_face","e":"🐱"},{"n":"black_cat","e":"🐈‍⬛"},{"n":"tiger","e":"🐯"},{"n":"cat","e":":cat:"}]"#.utf8)
        let items = try JSONDecoder().decode([EmojiItem].self, from: data)
        XCTAssertEqual(EmojiPicker.ranked(items, query: "CAT").map(\.n), ["cat", "cat_face", "black_cat", "scat", "tiger"])
    }
}
#endif
