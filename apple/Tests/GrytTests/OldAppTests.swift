import CryptoKit
import Foundation
@testable import Gryt
import Security
import SQLite3
import XCTest

final class OldAppTests: XCTestCase {
    private let service = "chat.gryt.test.\(UUID().uuidString)"
    private let old = "old.test.\(UUID().uuidString)"
    private let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    private let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    private var storage: DeviceStorage { DeviceStorage(directory: directory, keychainService: service, oldService: old) }
    private let seed = Data((0 ..< 32).map { UInt8($0 * 7 + 1) })

    private func query(_ service: String) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrSynchronizable: kSecAttrSynchronizableAny]
    }

    // As expo-secure-store writes it: the key as data in both the account and the generic field.
    private func oldItem(_ key: String, _ value: String) -> OSStatus {
        let name = Data(key.utf8)
        return SecItemAdd([kSecClass: kSecClassGenericPassword, kSecAttrService: "\(old):no-auth", kSecAttrAccount: name, kSecAttrGeneric: name, kSecAttrAccessible: kSecAttrAccessibleWhenUnlockedThisDeviceOnly, kSecValueData: Data(value.utf8)] as CFDictionary, nil)
    }

    private func hex(_ data: Data) -> String {
        data.map { String(format: "%02x", $0) }.joined()
    }

    private func write(_ manifest: [String: Any]) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try JSONSerialization.data(withJSONObject: manifest).write(to: folder.appending(path: "manifest.json"))
    }

    override func setUpWithError() throws {
        let status = oldItem("probe", "")
        SecItemDelete(query("\(old):no-auth") as CFDictionary)
        if status == errSecMissingEntitlement { throw XCTSkip("the Keychain needs an app here: run GrytApp's tests") }
    }

    override func tearDown() {
        for name in [service, "\(old):no-auth"] { SecItemDelete(query(name) as CFDictionary) }
        for url in [directory, folder] { try? FileManager.default.removeItem(at: url) }
    }

    func testTheOldAppsKeyIsKeptEvenWhenTheBackupHasAnother() throws {
        XCTAssertEqual(oldItem("gryt.identity.seed", hex(seed)), errSecSuccess)
        let backup = Data(hex(Data(repeating: 0xab, count: 32)).utf8)
        SecItemAdd([kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: "seed", kSecAttrSynchronizable: true, kSecValueData: backup] as CFDictionary, nil)
        XCTAssertEqual(storage.seed().1, seed)
        SecItemDelete(query("\(old):no-auth") as CFDictionary)
        XCTAssertEqual(storage.seed().1, seed, "kept as this app's own")
    }

    func testADamagedOldKeyIsAnErrorNotANewOne() {
        XCTAssertEqual(oldItem("gryt.identity.seed", "not hex"), errSecSuccess)
        let (status, found) = storage.seed()
        XCTAssertNotEqual(status, errSecSuccess)
        XCTAssertNil(found)
    }

    func testServersAndNameComeOverFromBothKindsOfFile() throws {
        XCTAssertEqual(oldItem("gryt.identity.seed", hex(seed)), errSecSuccess)
        let long = String(repeating: "x", count: 1100)
        try write(["servers": NSNull(), "activeServer": "a.example", "profile": #"{"nickname":"Kari"}"#, "gryt.welcome": #"{"seen":true}"#, "channelPage:a.example": "left alone", "gryt:contactPrefs": #"{"global":{"messages":"nobody","calls":"friends"}}"#, "gryt:pushChoice": #"{"a.example":"no"}"#, "gryt.termsAgreement": #"{"version":"2026-09-03","agreedAt":"2026-10-01T12:00:00.000Z"}"#])
        let name = hex(Data(Insecure.MD5.hash(data: Data("servers".utf8))))
        try Data(#"[{"host":"a.example","name":"Kari's","scheme":"https","description":"\#(long)"}]"#.utf8).write(to: folder.appending(path: name))

        let taken = try XCTUnwrap(OldApp.carryOver(storage: storage, folder: folder))
        XCTAssertEqual(taken.servers, [OldApp.Server(host: "a.example", name: "Kari's", secure: true)])
        XCTAssertEqual(taken.active, "a.example")
        XCTAssertTrue(taken.welcome)
        XCTAssertEqual(taken.contactPrefs, OldApp.ContactPrefs(messages: "nobody", calls: "nobody"))
        XCTAssertEqual(taken.pushChoices, ["a.example": false])
        XCTAssertEqual(taken.terms, OldApp.Terms(version: "2026-09-03", agreedAt: "2026-10-01T12:00:00.000Z"))
        XCTAssertEqual(try storage.value("profile").map { String(decoding: $0, as: UTF8.self) }, #"{"nickname":"Kari"}"#)
        XCTAssertEqual(storage.seed().1, seed)
    }

    func testADamagedPageKeepsTheRowsReadBeforeIt() throws {
        XCTAssertEqual(oldItem("gryt.archive.key", hex(seed)), errSecSuccess)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appending(path: "gryt-archive.db")
        var db: OpaquePointer?
        XCTAssertEqual(sqlite3_open(file.path(percentEncoded: false), &db), SQLITE_OK)
        XCTAssertEqual(sqlite3_exec(db, "CREATE TABLE messages (scope TEXT, conversation_id TEXT, message_id TEXT, sent_at INTEGER, iv BLOB, ct BLOB)", nil, nil, nil), SQLITE_OK)
        XCTAssertEqual(sqlite3_exec(db, "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 600) INSERT INTO messages SELECT 'a.example', 'dm_1', 'm' || i, 1, zeroblob(12), zeroblob(1000) FROM n", nil, nil, nil), SQLITE_OK)
        sqlite3_close(db)
        var bytes = try Data(contentsOf: file)
        let pageSize = Int(bytes[16]) << 8 | Int(bytes[17])
        bytes[bytes.count - pageSize] = 0
        try bytes.write(to: file)
        let skipped = try OldApp.takeMessages(storage: storage, archive: file)
        XCTAssertTrue((1 ..< 600).contains(skipped), "\(skipped) rows reached the import")
    }

    // As the old app's SqliteMlsStateStore seals a device record: AES-GCM under the archive key, the AAD naming the row.
    private func deviceRow(_ db: OpaquePointer?, scope: String, sealedFor: String) throws {
        let sign = Data(repeating: 5, count: 32).base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
        let record = Data(#"{"deviceId":"d1","signKey":{"$bytes":"\#(sign)"}}"#.utf8)
        let aad = Data(#"gryt-archive-v1:mls:["\#(sealedFor)","device",""]"#.utf8)
        let iv = Data(repeating: 9, count: 12)
        let box = try AES.GCM.seal(record, using: SymmetricKey(data: seed), nonce: AES.GCM.Nonce(data: iv), authenticating: aad)
        let sql = "INSERT INTO mls VALUES ('\(scope)', 'device', '', x'\(hex(iv))', x'\(hex(box.ciphertext + box.tag))')"
        XCTAssertEqual(sqlite3_exec(db, sql, nil, nil, nil), SQLITE_OK)
    }

    private func archive(withMls: Bool) throws -> URL {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appending(path: "gryt-archive.db")
        var db: OpaquePointer?
        XCTAssertEqual(sqlite3_open(file.path(percentEncoded: false), &db), SQLITE_OK)
        defer { sqlite3_close(db) }
        XCTAssertEqual(sqlite3_exec(db, "CREATE TABLE messages (scope TEXT, conversation_id TEXT, message_id TEXT, sent_at INTEGER, iv BLOB, ct BLOB)", nil, nil, nil), SQLITE_OK)
        if withMls {
            XCTAssertEqual(sqlite3_exec(db, "CREATE TABLE mls (scope TEXT, kind TEXT, id TEXT, iv BLOB, ct BLOB)", nil, nil, nil), SQLITE_OK)
            try deviceRow(db, scope: "a.example", sealedFor: "a.example")
            try deviceRow(db, scope: "b.example", sealedFor: "a.example")
        }
        return file
    }

    func testTheOldAppsMlsDeviceKeyComesOverForItsOwnServerOnly() throws {
        XCTAssertEqual(oldItem("gryt.archive.key", hex(seed)), errSecSuccess)
        XCTAssertEqual(try OldApp.takeMessages(storage: storage, archive: try archive(withMls: true)), 0)
        XCTAssertNotNil(try storage.value("mls/a_example.predecessor"))
        XCTAssertNil(try storage.value("mls/b_example.predecessor"), "a row sealed for another server doesn't open")
    }

    func testAnOldAppWithoutAnMlsTableStillHandsItsMessagesOver() throws {
        XCTAssertEqual(oldItem("gryt.archive.key", hex(seed)), errSecSuccess)
        XCTAssertEqual(try OldApp.takeMessages(storage: storage, archive: try archive(withMls: false)), 0)
        XCTAssertNil(try storage.value("mls/a_example.predecessor"))
    }

    func testNoOldAppMakesNothing() throws {
        XCTAssertNil(try OldApp.carryOver(storage: storage, folder: folder))
        XCTAssertNil(storage.seed().1)
    }

    func testAMissingValueFileThrowsSoTheNextStartTriesAgain() throws {
        try write(["servers": NSNull()])
        XCTAssertThrowsError(try OldApp.carryOver(storage: storage, folder: folder))
        XCTAssertNil(storage.seed().1)
    }
}
