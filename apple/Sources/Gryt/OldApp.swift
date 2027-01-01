import CryptoKit
import Foundation
import GrytFFI
import Security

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
    public let lastChannels: [String: String]
    public let pushToTalk: Bool

    enum CodingKeys: String, CodingKey {
        case servers, active, welcome, tour, lastChannels = "last_channels", pushToTalk = "push_to_talk"
    }

    // Only these: the same store holds pages of old messages.
    private static let wanted = ["servers", "activeServer", "serverPins", "identity.linkedScopes", "guestHistory", "account.servers", "auth-server", "peerDmKeyPins", "profile", "gryt:friends", "gryt:notificationPrefs", "gryt:push", "gryt:installId", "gryt:pushToTalk", "gryt.welcome", "gryt.onboardingTour", "lastChannels"]

    private static var folder: URL {
        URL.applicationSupportDirectory.appending(path: "\(Bundle.main.bundleIdentifier ?? "")/RCTAsyncLocalStorage_V1", directoryHint: .isDirectory)
    }

    public static func forget() throws {
        do { try FileManager.default.removeItem(at: folder) } catch CocoaError.fileNoSuchFile {}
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
