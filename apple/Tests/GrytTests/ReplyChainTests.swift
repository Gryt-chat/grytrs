#if os(iOS) && !SWIFT_PACKAGE
import XCTest
import Gryt
@testable import GrytApp

@MainActor
final class ReplyChainTests: XCTestCase {
    private func talk(_ links: [(String, String?)]) -> [Message] {
        links.map { Message(conversationId: "c", messageId: $0.0, senderId: "u", nickname: "Ada", text: $0.0).replying($0.1, nil) }
    }

    func testViewThreadShowsOneOfTwoTopicsAndFollowsIt() throws {
        let connection = ServerConnection(server: JoinedServer(host: "h", name: "Test"))
        connection.messages["c"] = talk([("food", nil), ("film", nil), ("pasta", "food"), ("which", "film"), ("sauce", "pasta"), ("alone", nil)])
        let list = try XCTUnwrap(connection.messages["c"])
        XCTAssertNil(connection.threadItem(list[5]))
        let item = try XCTUnwrap(connection.threadItem(list[2]))
        XCTAssertEqual(item.label, "View thread")
        item.run()
        var open = try XCTUnwrap(connection.openChain(in: "c"))
        XCTAssertEqual([open.root?.messageId] + open.replies.map(\.messageId), ["food", "pasta", "sauce"])
        XCTAssertNil(connection.threadItem(list[2]))
        XCTAssertNil(connection.openChain(in: "other"))

        connection.messages["c"]?.append(contentsOf: talk([("rice", "sauce")]))
        connection.messages["c"]?.removeAll { $0.messageId == "food" }
        open = try XCTUnwrap(connection.openChain(in: "c"))
        XCTAssertEqual([open.root?.messageId] + open.replies.map(\.messageId), ["pasta", "sauce", "rice"])

        connection.messages["c"] = []
        XCTAssertNotNil(connection.openChain(in: "c")?.gone)
        connection.close("c")
        XCTAssertNil(connection.chain)
    }

    func testAMessageWithItsOwnThreadKeepsIt() throws {
        let connection = ServerConnection(server: JoinedServer(host: "h", name: "Test"))
        connection.messages["c"] = talk([("food", nil), ("pasta", "food")])
        connection.threads["food"] = ThreadSummary(root: "food")
        XCTAssertEqual(connection.threadItem(try XCTUnwrap(connection.messages["c"]?.first))?.label, "Open thread")
    }
}
#endif
