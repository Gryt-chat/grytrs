#if os(iOS) && !SWIFT_PACKAGE
import Gryt
import XCTest
@testable import GrytApp

final class CrashedEventTests: XCTestCase {
    func testACrashIsItsOwnEvent() throws {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        guard case let .crashed(error) = try decoder.decode(Event.self, from: Data(#"{"type":"crashed","error":"boom"}"#.utf8)) else { return XCTFail() }
        XCTAssertEqual(error, "boom")
    }
}
#endif
