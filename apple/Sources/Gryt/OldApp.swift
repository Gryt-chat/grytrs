import CryptoKit
import Foundation
import GrytFFI
import Security
import SQLite3

// What the React Native app left on this phone, for the first run after the update from it. It stays where it was.
public struct OldApp: Decodable, Equatable, Sendable {
    public struct Server: Decodable, Equatable, Sendable {
        public let host: String
        public let name: String
        public let secure: Bool?
    }

    public let servers: [Server]
    public let active: String?
    public let welcome: Bool
    public let tour: Bool
    public let terms: Terms?
    public let lastChannels: [String: String]
    public let pushToTalk: Bool
    public let authServer: AuthServer?
    public let contactPrefs: ContactPrefs?
    public let appearance: Appearance?
    public let pinnedDms: [String]?
    public let trustedPictureHosts: [String]?
    public let pushChoices: [String: Bool]?

    public struct AuthServer: Decodable, Equatable, Sendable {
        public let issuer: String
        public let identity: String
    }

    public struct Terms: Decodable, Equatable, Sendable {
        public let version: String
        public let agreedAt: String
    }

    public struct ContactPrefs: Decodable, Equatable, Sendable {
        public let messages: String
        public let calls: String
    }

    public struct Appearance: Decodable, Equatable, Sendable {
        public let appearance: String?
        public let messageLayout: String?
        public let ownSide: String?
        public let sounds: Bool?
        public let dmThemes: Bool?

        enum CodingKeys: String, CodingKey {
            case appearance, messageLayout = "message_layout", ownSide = "own_side", sounds, dmThemes = "dm_themes"
        }
    }

    enum CodingKeys: String, CodingKey {
        case servers, active, welcome, tour, terms, lastChannels = "last_channels", pushToTalk = "push_to_talk", authServer = "auth_server"
        case contactPrefs = "contact_prefs", appearance, pinnedDms = "pinned_dms", trustedPictureHosts = "trusted_picture_hosts", pushChoices = "push_choices"
    }

    // Only these: the same store holds pages of old messages.
    private static let wanted = ["servers", "activeServer", "serverPins", "identity.linkedScopes", "guestHistory", "account.servers", "auth-server", "peerDmKeyPins", "profile", "gryt:friends", "gryt:notificationPrefs", "gryt:push", "gryt:installId", "gryt:pushToTalk", "gryt.welcome", "gryt.onboardingTour", "gryt.termsAgreement", "lastChannels", "gryt:contactPrefs", "gryt:dmTextInNotifications", "appearance", "gryt:pinnedConversations", "gryt:trustedPictureHosts", "gryt:pushChoice"]

    private static var folder: URL {
        URL.applicationSupportDirectory.appending(path: "\(Bundle.main.bundleIdentifier ?? "")/RCTAsyncLocalStorage_V1", directoryHint: .isDirectory)
    }

    private static var archive: URL { URL.documentsDirectory.appending(path: "SQLite/gryt-archive.db") }

    public static func forget() throws {
        for url in [folder] + ["", "-wal", "-shm"].map({ URL(filePath: archive.path(percentEncoded: false) + $0) }) {
            do { try FileManager.default.removeItem(at: url) } catch CocoaError.fileNoSuchFile {}
        }
    }

    // Nil when the old app was never here. Throws when it was and couldn't be read, so the next start tries again.
    public static func carryOver(storage: DeviceStorage = .app, device: String) throws -> OldApp? {
        try carryOver(storage: storage, folder: folder, device: device)
    }

    static func carryOver(storage: DeviceStorage, folder: URL, device: String = "") throws -> OldApp? {
        let keys = try storage.oldItem("gryt.identity.importedKeys").map { String(decoding: $0, as: UTF8.self) }
        guard let values = try values(in: folder) ?? (keys == nil ? nil : [:]) else { return nil }
        var command: [String: Any] = ["type": "old_app", "values": values]
        command["imported_keys"] = keys
        command["refresh_token"] = try storage.oldItem("gryt.account.refresh").map { String(decoding: $0, as: UTF8.self) }
        (command["device"], command["platform"]) = (device, "ios")
        let json = String(decoding: try JSONSerialization.data(withJSONObject: command), as: UTF8.self)
        guard let handle = withUnsafePointer(to: DeviceStorage.callbacks(storage), { gryt_session_new("{}", $0) }) else { throw GrytError.badConfig }
        defer { gryt_session_free(handle) }
        guard gryt_session_send_json(handle, json) == 0, let answer = gryt_session_poll_event_json(handle) else { throw GrytError.stopped }
        defer { gryt_string_free(answer) }
        // Without "ok" the answer has none of the fields, so it fails to decode.
        return try JSONDecoder().decode(OldApp.self, from: Data(String(cString: answer).utf8))
    }

    // Its decrypted private messages, after carryOver brought the servers' keys and before anything connects. Returns how many rows its key didn't open.
    public static func takeMessages(storage: DeviceStorage = .app) throws -> Int {
        try takeMessages(storage: storage, archive: archive)
    }

    static func takeMessages(storage: DeviceStorage, archive: URL) throws -> Int {
        let path = archive.path(percentEncoded: false)
        guard FileManager.default.fileExists(atPath: path), let key = try storage.oldItem("gryt.archive.key") else { return 0 }
        var db: OpaquePointer?
        defer { sqlite3_close(db) }
        guard sqlite3_open_v2(path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else { throw CocoaError(.fileReadUnknown) }
        var query: OpaquePointer?
        defer { sqlite3_finalize(query) }
        let sql = "SELECT scope, conversation_id, message_id, sent_at, hex(iv), hex(ct) FROM messages ORDER BY rowid"
        guard sqlite3_prepare_v2(db, sql, -1, &query, nil) == SQLITE_OK else { throw CocoaError(.fileReadCorruptFile) }
        guard let handle = withUnsafePointer(to: DeviceStorage.callbacks(storage), { gryt_session_new("{}", $0) }) else { throw GrytError.badConfig }
        defer { gryt_session_free(handle) }
        func send(_ command: [String: Any]) throws {
            let json = String(decoding: try JSONSerialization.data(withJSONObject: command), as: UTF8.self)
            guard gryt_session_send_json(handle, json) == 0 else { throw GrytError.stopped }
        }
        let hex = String(decoding: key, as: UTF8.self)
        var step = sqlite3_step(query)
        while step == SQLITE_ROW {
            try autoreleasepool {
                var rows: [[String]] = []
                while step == SQLITE_ROW, rows.count < 500 {
                    rows.append((0 ..< 6).map { column in sqlite3_column_text(query, column).map { String(cString: $0) } ?? "" })
                    step = sqlite3_step(query)
                }
                try send(["type": "old_messages", "key": hex, "rows": rows])
            }
        }
        // A damaged page can't be read now or later, so what came before it is kept.
        switch step & 0xff {
        case SQLITE_DONE: break
        case SQLITE_CORRUPT: NSLog("The old app's messages stop at a damaged page")
        default: throw CocoaError(.fileReadCorruptFile)
        }
        // Its MLS device per server, whose key signs again a GroupInfo it wrote in the form OpenMLS refuses.
        var devices: OpaquePointer?
        defer { sqlite3_finalize(devices) }
        if sqlite3_prepare_v2(db, "SELECT scope, hex(iv), hex(ct) FROM mls WHERE kind = 'device' AND id = ''", -1, &devices, nil) == SQLITE_OK {
            var rows: [[String]] = []
            while sqlite3_step(devices) == SQLITE_ROW {
                rows.append((0 ..< 3).map { column in sqlite3_column_text(devices, column).map { String(cString: $0) } ?? "" })
            }
            if !rows.isEmpty { try send(["type": "old_messages", "key": hex, "devices": rows]) }
        }
        // Its MLS group states, which still open the messages that reached the server after it was last open.
        var groups: OpaquePointer?
        defer { sqlite3_finalize(groups) }
        if sqlite3_prepare_v2(db, "SELECT scope, id, hex(iv), hex(ct) FROM mls WHERE kind = 'group'", -1, &groups, nil) == SQLITE_OK {
            var rows: [[String]] = []
            while sqlite3_step(groups) == SQLITE_ROW {
                rows.append((0 ..< 4).map { column in sqlite3_column_text(groups, column).map { String(cString: $0) } ?? "" })
            }
            if !rows.isEmpty { try send(["type": "old_messages", "key": hex, "groups": rows]) }
        }
        try send(["type": "old_messages", "done": true])
        guard let answer = gryt_session_poll_event_json(handle) else { throw GrytError.stopped }
        defer { gryt_string_free(answer) }
        struct Kept: Decodable { let skipped: Int }
        return try JSONDecoder().decode(Kept.self, from: Data(String(cString: answer).utf8)).skipped
    }

    static func values(in folder: URL) throws -> [String: String]? {
        let manifest = folder.appending(path: "manifest.json")
        guard FileManager.default.fileExists(atPath: manifest.path(percentEncoded: false)) else { return nil }
        let held = try JSONSerialization.jsonObject(with: Data(contentsOf: manifest)) as? [String: Any] ?? [:]
        var values: [String: String] = [:]
        for key in wanted {
            if let text = held[key] as? String {
                values[key] = text
            } else if held[key] is NSNull {
                // Over 1024 characters it has a file of its own, named by the key's MD5.
                let name = Insecure.MD5.hash(data: Data(key.utf8)).map { String(format: "%02x", $0) }.joined()
                values[key] = String(decoding: try Data(contentsOf: folder.appending(path: name)), as: UTF8.self)
            }
        }
        return values
    }
}
