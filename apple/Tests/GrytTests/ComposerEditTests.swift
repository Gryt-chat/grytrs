#if os(iOS) && !SWIFT_PACKAGE
import Gryt
import XCTest
@testable import GrytApp

final class ComposerEditTests: XCTestCase {
    func testFormattingDoesNotSplitEmoji() {
        var edit = ComposerEdit(text: "😀 hello", selection: NSRange(location: 3, length: 5))
        edit.format("**")
        XCTAssertEqual(edit.text, "😀 **hello**")
        edit.format("*")
        XCTAssertEqual(edit.text, "😀 ***hello***")
        edit.format("*")
        edit.format("**")
        XCTAssertEqual(edit.text, "😀 hello")
        edit.format("[]")
        XCTAssertEqual(edit.text, "😀 [hello]()")
        XCTAssertEqual(edit.selection.location, 11)
    }

    func testHeadingsReplaceAndToggleAcrossLines() {
        var edit = ComposerEdit(text: "# One\n\nTwo", selection: NSRange(location: 2, length: 8))
        edit.format("## ")
        XCTAssertEqual(edit.text, "## One\n\n## Two")
        edit.format("## ")
        XCTAssertEqual(edit.text, "One\n\nTwo")
    }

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
