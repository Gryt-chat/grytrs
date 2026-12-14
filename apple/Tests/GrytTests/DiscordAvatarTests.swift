#if os(iOS) && !SWIFT_PACKAGE
import Gryt
import XCTest
@testable import GrytApp

final class DiscordAvatarTests: XCTestCase {
    func testPackageRowsWithAndWithoutPictures() throws {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let data = Data(#"{"type":"discord_dms","dms":[{"name":"Oak","channel_id":"a","messages":1,"files":0,"avatar_url":"avatar.png"},{"name":"Elm","channel_id":"b","messages":2,"files":1}]}"#.utf8)
        guard case let .discordDms(rows, _) = try decoder.decode(Event.self, from: data) else { return XCTFail() }
        XCTAssertEqual(rows.map(\.avatarUrl), ["avatar.png", nil])
    }
}
#endif
