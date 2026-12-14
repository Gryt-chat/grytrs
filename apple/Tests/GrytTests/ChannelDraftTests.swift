#if os(iOS) && !SWIFT_PACKAGE
import Gryt
import XCTest
@testable import GrytApp

final class ChannelDraftTests: XCTestCase {
    func testClearingOneConversationKeepsTheOther() {
        let first = UUID().uuidString
        let second = UUID().uuidString
        defer {
            UserDefaults.standard.removeObject(forKey: first)
            UserDefaults.standard.removeObject(forKey: second)
        }
        ChannelDraft(text: "unsent 🎉", files: []).save(first)
        ChannelDraft(text: "other", files: []).save(second)
        XCTAssertEqual(ChannelDraft.read(first)?.text, "unsent 🎉")
        ChannelDraft(text: " \n", files: []).save(first)
        XCTAssertNil(ChannelDraft.read(first))
        XCTAssertEqual(ChannelDraft.read(second)?.text, "other")
    }

    func testRemovedAttachmentCannotBeSentAgain() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: folder) }
        let url = folder.appendingPathComponent("note.txt")
        try Data("test".utf8).write(to: url)
        let file = ChannelDraft.File(OutgoingFile(path: url.path, name: "note.txt", mime: "text/plain"))
        XCTAssertEqual(file.restore()?.file.name, "note.txt")
        try FileManager.default.removeItem(at: url)
        XCTAssertNil(file.restore())
    }
}
#endif
