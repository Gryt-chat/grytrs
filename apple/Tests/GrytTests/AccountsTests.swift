@testable import Gryt
import Security
import XCTest

final class AccountsTests: XCTestCase {
    private let service = "chat.gryt.test.\(UUID().uuidString)"
    private let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
    private let other = "00112233445566aa"
    private lazy var first = DeviceStorage(directory: folder.appending(path: "Gryt"), keychainService: service, oldService: "\(service).old")
    private lazy var second = DeviceStorage(account: other, in: folder.appending(path: "GrytAccounts"), keychainService: service)
    private let one = Data((0 ..< 32).map { UInt8($0 * 7 + 1) })
    private let two = Data(repeating: 0xab, count: 32)

    private func items(_ service: String, _ synced: Any = kSecAttrSynchronizableAny) -> CFDictionary {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrSynchronizable: synced] as CFDictionary
    }

    private func has(_ service: String, synced: Bool) -> Bool { SecItemCopyMatching(items(service, synced), nil) == errSecSuccess }

    private func needsKeychain() throws {
        if first.putSeed(one) == errSecMissingEntitlement { throw XCTSkip("the Keychain needs an app here: run GrytApp's tests") }
    }

    override func tearDown() {
        for name in [service, "\(service).\(other)", "\(service).old"] { SecItemDelete(items(name)) }
        try? FileManager.default.removeItem(at: folder)
    }

    func testEachAccountHasAKeyAndFilesOfItsOwn() throws {
        try needsKeychain()
        XCTAssertNil(second.seed().1, "a new account starts without the first one's key")
        XCTAssertEqual(second.putSeed(two), errSecSuccess)
        XCTAssertEqual(first.seed().1, one)
        XCTAssertEqual(second.seed().1, two)
        for name in [service, "\(service).\(other)"] { XCTAssertTrue(has(name, synced: false) && has(name, synced: true), name) }
        try first.put("profile", Data("one".utf8))
        XCTAssertNil(try second.value("profile"))
        try second.put("profile", Data("two".utf8))
        XCTAssertEqual(try first.value("profile"), Data("one".utf8))
    }

    func testANewAccountNeverTakesTheOldAppsKey() throws {
        try needsKeychain()
        let old: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: "app:no-auth", kSecAttrAccount: Data("gryt.identity.seed".utf8), kSecValueData: Data(String(repeating: "cd", count: 32).utf8)]
        let added = SecItemAdd(old as CFDictionary, nil)
        defer { if added == errSecSuccess { SecItemDelete(old.filter { $0.key != kSecValueData } as CFDictionary) } }
        XCTAssertNil(second.seed().1)
    }

    func testRemovingOneLeavesTheOther() throws {
        try needsKeychain()
        XCTAssertEqual(second.putSeed(two), errSecSuccess)
        for storage in [first, second] { try storage.put("mls/a.state", Data("x".utf8)) }
        try second.erase()
        XCTAssertFalse(has("\(service).\(other)", synced: false) || has("\(service).\(other)", synced: true))
        XCTAssertNil(try second.value("mls/a.state"))
        XCTAssertEqual(first.seed().1, one)
        XCTAssertNotNil(try first.value("mls/a.state"))

        XCTAssertEqual(second.putSeed(two), errSecSuccess)
        try second.put("profile", Data("two".utf8))
        try first.erase()
        XCTAssertFalse(has(service, synced: false))
        XCTAssertTrue(has(service, synced: true), "this person's other devices use the iCloud copy")
        XCTAssertNil(try first.value("mls/a.state"))
        XCTAssertEqual(second.seed().1, two)
        XCTAssertEqual(try second.value("profile"), Data("two".utf8))
    }

    func testTheListIsReadFromItsFolder() throws {
        let list = folder.appending(path: "GrytAccounts")
        XCTAssertEqual(try AccountList.ask("list", in: list).accounts.map(\.id), [AccountList.first])
        try AccountList.ask("note", name: "Wren", mail: "w@example.com", in: list)
        let both = try AccountList.ask("add", id: other, in: list)
        XCTAssertEqual(both.accounts.map(\.line), ["w@example.com", "Only on this phone"])
        XCTAssertThrowsError(try AccountList.ask("use", id: "ffffffffffffffff", in: list))
        XCTAssertEqual(try AccountList.ask("remove", id: other, in: list).removing, [other])
        XCTAssertThrowsError(try AccountList.ask("remove", id: AccountList.first, in: list)) { XCTAssertEqual($0.localizedDescription, "This is your only account here.") }
    }
}
