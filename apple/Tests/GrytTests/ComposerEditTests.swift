#if os(iOS) && !SWIFT_PACKAGE
import Gryt
import XCTest
@testable import GrytApp

final class ComposerEditTests: XCTestCase {
    func testCompletionAtCaretPreservesSuffix() throws {
        var edit = ComposerEdit(text: "😀 (@ow tail", selection: NSRange(location: 7, length: 0))
        let query = try XCTUnwrap(edit.query)
        XCTAssertEqual(query.term, "ow")
        edit.replace(query.range, with: "@owl ")
        XCTAssertEqual(edit.text, "😀 (@owl  tail")
        XCTAssertNil(ComposerEdit(text: "mail@owl", selection: NSRange(location: 8, length: 0)).query)
    }
}
#endif
