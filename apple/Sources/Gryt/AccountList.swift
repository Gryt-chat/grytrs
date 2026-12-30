import Foundation
import GrytFFI

public struct AccountError: LocalizedError, Decodable, Sendable {
    let error: String
    public var errorDescription: String? { error }
}

// The accounts on this phone. What happens to the list is decided in Rust, as on the desktop.
public struct AccountList: Decodable, Equatable, Sendable {
    public struct Entry: Decodable, Equatable, Identifiable, Sendable {
        public let id: String
        public let name: String
        public let line: String
        public let signedIn: Bool
        public let signedOut: Bool
        public let inUse: Bool
        public let beforeRemoving: String
    }

    public let active: String
    public let accounts: [Entry]
    public let removing: [String]
    public let then: String?

    // The one that was here before there were several, with everything where it always was.
    public static let first = ""

    public static func newId() -> String? { (try? answer(["do": "new_id"])).flatMap { try? JSONDecoder().decode([String: String].self, from: $0)["id"] } }

    @discardableResult
    public static func ask(_ what: String, id: String? = nil, name: String? = nil, mail: String? = nil, then: String? = nil, signedOut: Bool = false, in folder: URL = DeviceStorage.accounts) throws -> AccountList {
        var request: [String: Any] = ["do": what, "dir": folder.path(percentEncoded: false), "signed_out": signedOut]
        for (key, value) in ["id": id, "name": name, "mail": mail, "then": then] { request[key] = value }
        let data = try answer(request)
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        if let refused = try? decoder.decode(AccountError.self, from: data) { throw refused }
        return try decoder.decode(AccountList.self, from: data)
    }

    private static func answer(_ request: [String: Any]) throws -> Data {
        guard let said = gryt_accounts(String(decoding: try JSONSerialization.data(withJSONObject: request), as: UTF8.self)) else { throw GrytError.badConfig }
        defer { gryt_string_free(said) }
        return Data(String(cString: said).utf8)
    }
}
