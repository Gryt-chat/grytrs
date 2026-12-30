import Foundation
@testable import Gryt
import Security
import XCTest

final class SeedTests: XCTestCase {
    private let service = "chat.gryt.test.\(UUID().uuidString)"
    private let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    private var storage: DeviceStorage { DeviceStorage(directory: directory, keychainService: service) }
    private let one = Data((0 ..< 32).map { UInt8($0 * 7 + 1) })
    private let two = Data(repeating: 0xab, count: 32)

    private func item(_ synced: Any) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: "seed", kSecAttrSynchronizable: synced]
    }

    private func stored(synced: Bool) -> Data? {
        var query = item(synced)
        query[kSecReturnData] = true
        var found: CFTypeRef?
        return SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess ? found as? Data : nil
    }

    private func add(_ value: Data, synced: Bool) -> OSStatus {
        SecItemAdd(item(synced).merging([kSecValueData: value]) { $1 } as CFDictionary, nil)
    }

    private func hex(_ seed: Data) -> Data {
        Data(seed.map { String(format: "%02x", $0) }.joined().utf8)
    }

    private func needsKeychain() throws {
        let status = add(Data(), synced: true)
        SecItemDelete(item(kSecAttrSynchronizableAny) as CFDictionary)
        if status == errSecMissingEntitlement { throw XCTSkip("the Keychain needs an app here: run GrytApp's tests") }
    }

    override func tearDown() {
        SecItemDelete(item(kSecAttrSynchronizableAny) as CFDictionary)
        try? FileManager.default.removeItem(at: directory)
    }

    func testANewSeedIsKeptHereAndBackedUp() throws {
        try needsKeychain()
        XCTAssertEqual(storage.seed().0, errSecSuccess)
        XCTAssertNil(storage.seed().1)
        XCTAssertEqual(storage.putSeed(one), errSecSuccess)
        XCTAssertEqual(stored(synced: false), one)
        XCTAssertEqual(stored(synced: true), hex(one))
        XCTAssertEqual(storage.seed().1, one)
    }

    func testASeedFromBeforeBackupsIsBackedUpOnRead() throws {
        try needsKeychain()
        XCTAssertEqual(add(one, synced: false), errSecSuccess)
        XCTAssertEqual(storage.seed().1, one)
        XCTAssertEqual(stored(synced: true), hex(one))
    }

    func testARestoredPhoneTakesTheBackedUpSeed() throws {
        try needsKeychain()
        XCTAssertEqual(add(hex(two), synced: true), errSecSuccess)
        XCTAssertEqual(storage.seed().1, two)
        XCTAssertEqual(stored(synced: false), two)
    }

    func testReadingNeverOverwritesADifferentBackup() throws {
        try needsKeychain()
        XCTAssertEqual(add(hex(two), synced: true), errSecSuccess)
        XCTAssertEqual(add(one, synced: false), errSecSuccess)
        XCTAssertEqual(storage.seed().1, one)
        XCTAssertEqual(stored(synced: true), hex(two))
    }

    func testANewSeedNeverOverwritesABackupThatCameLate() throws {
        try needsKeychain()
        XCTAssertEqual(add(hex(two), synced: true), errSecSuccess)
        XCTAssertEqual(storage.putSeed(one), errSecSuccess)
        XCTAssertEqual(stored(synced: true), hex(two))
    }

    func testANewSeedReplacesADamagedBackup() throws {
        try needsKeychain()
        XCTAssertEqual(add(Data("not hex".utf8), synced: true), errSecSuccess)
        XCTAssertEqual(storage.putSeed(one), errSecSuccess)
        XCTAssertEqual(stored(synced: true), hex(one))
    }

    func testRestoringFromWordsReplacesBoth() throws {
        try needsKeychain()
        XCTAssertEqual(storage.putSeed(one), errSecSuccess)
        XCTAssertEqual(storage.putSeed(two), errSecSuccess)
        XCTAssertEqual(stored(synced: false), two)
        XCTAssertEqual(stored(synced: true), hex(two))
    }

    func testADamagedBackupIsAnErrorNotAMissingSeed() throws {
        try needsKeychain()
        for junk in [Data("not hex".utf8), hex(Data(repeating: 3, count: 31)), Data(repeating: UInt8(ascii: "g"), count: 64)] {
            XCTAssertEqual(add(junk, synced: true), errSecSuccess)
            XCTAssertEqual(storage.seed().0, errSecDecode)
            XCTAssertNil(stored(synced: false))
            XCTAssertEqual(stored(synced: true), junk)
            SecItemDelete(item(true) as CFDictionary)
        }
    }

    func testOnlyPinsAndSettingsAreInTheICloudBackup() throws {
        func excluded(_ key: String) throws -> Bool? {
            try URL(filePath: directory.appending(path: key).path(percentEncoded: false)).resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup
        }
        try FileManager.default.createDirectory(at: directory.appending(path: "mls"), withIntermediateDirectories: true)
        for key in ["mls/old.state", "server-pins"] { try Data("x".utf8).write(to: directory.appending(path: key)) }
        let storage = storage
        XCTAssertEqual(try excluded("mls/old.state"), true)
        XCTAssertEqual(try excluded("server-pins"), false)
        for key in ["mls/srv_a.state", "push", "push-install-id", "account", "server-pins", "profile"] {
            try storage.put(key, Data("x".utf8))
            try storage.put(key, Data("y".utf8))
            XCTAssertEqual(try excluded(key), !["server-pins", "profile"].contains(key), key)
        }
    }
}
