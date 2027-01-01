import Foundation
import GrytFFI
import Security

public final class DeviceStorage: @unchecked Sendable {
    private static let service = "chat.gryt.identity"
    private static let holding = NSLock()
    nonisolated(unsafe) private static var held: [String: DeviceStorage] = [:]
    nonisolated(unsafe) private static var chosen: String?

    // The one in use. The app says which with use(); the notification extension reads it from the list each time.
    public static var app: DeviceStorage {
        let id = holding.withLock { chosen } ?? (try? AccountList.ask("list").active) ?? AccountList.first
        return of(id)
    }

    public static func use(_ id: String) { holding.withLock { chosen = id } }

    public static func of(_ id: String) -> DeviceStorage {
        holding.withLock {
            if let made = held[id] { return made }
            let made = id == AccountList.first ? DeviceStorage(directory: appDirectory, keychainService: service) : DeviceStorage(account: id, in: accounts, keychainService: service)
            held[id] = made
            return made
        }
    }

    // Next to the first account's folder, not in it, so neither one's files are ever taken for the other's.
    public static let accounts = appDirectory.deletingLastPathComponent().appending(path: "GrytAccounts", directoryHint: .isDirectory)

    convenience init(account id: String, in accounts: URL, keychainService: String) {
        self.init(directory: accounts.appending(path: id, directoryHint: .isDirectory), keychainService: "\(keychainService).\(id)", oldService: nil)
    }

    private static let appDirectory: URL = {
        let own = URL.applicationSupportDirectory.appending(path: "Gryt", directoryHint: .isDirectory)
        guard let group = Bundle.main.object(forInfoDictionaryKey: "GrytAppGroup") as? String,
              let shared = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?.appending(path: "Gryt", directoryHint: .isDirectory) else { return own }
        let files = FileManager.default
        if files.fileExists(atPath: own.path), !files.fileExists(atPath: shared.path) {
            do { try files.moveItem(at: own, to: shared) } catch { return own }
        }
        return shared
    }()

    private let directory: URL
    private let service: String
    private let oldService: String?
    private let lock = NSLock()
    private var synced = false

    public init(directory: URL, keychainService: String, oldService: String? = "app") {
        self.directory = directory
        service = keychainService
        self.oldService = oldService
        let written = FileManager.default.subpaths(atPath: directory.path(percentEncoded: false)) ?? []
        for key in written where !DeviceStorage.backedUp.contains(key) { try? DeviceStorage.excludeFromBackup(file(key)) }
    }

    // The rest belongs to this phone: a copy of the DM state, the sign-in or the push id on a second phone breaks both.
    private static let backedUp: Set = ["server-pins", "peer-pins", "profile", "notificationPrefs", "imported-identities", "gryt_friends"]

    private static func excludeFromBackup(_ url: URL) throws {
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        var url = url
        try url.setResourceValues(values)
    }

    private func file(_ key: String) -> URL {
        directory.appending(path: key, directoryHint: .notDirectory)
    }

    func value(_ key: String) throws -> Data? {
        lock.lock()
        defer { lock.unlock() }
        do {
            return try Data(contentsOf: file(key))
        } catch CocoaError.fileReadNoSuchFile {
            return nil
        }
    }

    func put(_ key: String, _ value: Data) throws {
        lock.lock()
        defer { lock.unlock() }
        let url = file(key)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try value.write(to: url, options: .atomic)
        if !DeviceStorage.backedUp.contains(key) { try DeviceStorage.excludeFromBackup(url) }
    }

    func delete(_ key: String) throws {
        lock.lock()
        defer { lock.unlock() }
        do {
            try FileManager.default.removeItem(at: file(key))
        } catch CocoaError.fileNoSuchFile {}
    }

    // Synced is iCloud Keychain, the item the React Native app shares.
    private func seedItem(synced: Bool) -> [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: "seed", kSecAttrSynchronizable: synced]
    }

    private func read(synced: Bool) -> (OSStatus, Data?) {
        var query = seedItem(synced: synced)
        query[kSecReturnData] = true
        query[kSecMatchLimit] = kSecMatchLimitOne
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        guard status == errSecSuccess else { return (status, nil) }
        return (found as? Data).map { (status, $0) } ?? (errSecDecode, nil)
    }

    private func add(_ seed: Data, synced: Bool) -> OSStatus {
        var item = seedItem(synced: synced)
        item[kSecValueData] = synced ? DeviceStorage.hex(seed) : seed
        item[kSecAttrAccessible] = synced ? kSecAttrAccessibleAfterFirstUnlock : kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        return SecItemAdd(item as CFDictionary, nil)
    }

    private func replace(_ seed: Data, synced: Bool) -> OSStatus {
        let added = add(seed, synced: synced)
        guard added == errSecDuplicateItem else { return added }
        let value = synced ? DeviceStorage.hex(seed) : seed
        return SecItemUpdate(seedItem(synced: synced) as CFDictionary, [kSecValueData: value] as CFDictionary)
    }

    func seed() -> (OSStatus, Data?) {
        lock.lock()
        defer { lock.unlock() }
        var result = readSeed()
        for attempt in 1 ..< 3 where result.0 != errSecSuccess && result.0 != errSecDecode {
            Thread.sleep(forTimeInterval: Double(attempt))
            result = readSeed()
        }
        return result
    }

    // Only "not found" in both places reads as no seed: anything else would make a new one over the backup.
    private func readSeed() -> (OSStatus, Data?) {
        let (status, local) = read(synced: false)
        if let local {
            if !synced { synced = backUp(local) }
            return (status, local)
        }
        guard status == errSecItemNotFound else { return (status, nil) }
        // The old app's own copy comes before the backup: where the two differ, it used its own.
        let (oldStatus, old) = readOld("gryt.identity.seed")
        guard oldStatus == errSecSuccess || oldStatus == errSecItemNotFound else { return (oldStatus, nil) }
        if let old {
            guard let seed = DeviceStorage.bytes(old) else { return (errSecDecode, nil) }
            let added = add(seed, synced: false)
            guard added == errSecSuccess else { return (added, nil) }
            synced = backUp(seed)
            return (added, seed)
        }
        let (backup, hex) = read(synced: true)
        if backup == errSecItemNotFound { return (errSecSuccess, nil) }
        guard let hex else { return (backup, nil) }
        guard let seed = DeviceStorage.bytes(hex) else { return (errSecDecode, nil) }
        let added = add(seed, synced: false)
        return added == errSecSuccess ? (added, seed) : (added, nil)
    }

    // expo-secure-store's item; the plain service name is from its versions before 12.
    private func readOld(_ key: String) -> (OSStatus, Data?) {
        guard let oldService else { return (errSecItemNotFound, nil) }
        for name in ["\(oldService):no-auth", oldService] {
            let query: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: name, kSecAttrAccount: Data(key.utf8), kSecReturnData: true, kSecMatchLimit: kSecMatchLimitOne]
            var found: CFTypeRef?
            let status = SecItemCopyMatching(query as CFDictionary, &found)
            if status != errSecItemNotFound { return (status, found as? Data) }
        }
        return (errSecItemNotFound, nil)
    }

    func oldItem(_ key: String) throws -> Data? {
        let (status, data) = readOld(key)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
        return data
    }

    // With a seed already here this is a restore from words, the one time the backup is overwritten.
    func putSeed(_ seed: Data) -> OSStatus {
        lock.lock()
        defer { lock.unlock() }
        let (status, local) = read(synced: false)
        if local != nil {
            let backup = replace(seed, synced: true)
            return backup == errSecSuccess ? replace(seed, synced: false) : backup
        }
        guard status == errSecItemNotFound else { return status }
        let added = add(seed, synced: false)
        if added == errSecSuccess { synced = backUp(seed) }
        return added
    }

    // Fills a missing or damaged backup, and leaves a good one or one that can't be read now alone.
    private func backUp(_ seed: Data) -> Bool {
        let (status, kept) = read(synced: true)
        if let kept, DeviceStorage.bytes(kept) != nil { return true }
        guard [errSecSuccess, errSecItemNotFound, errSecDecode].contains(status) else { return false }
        return replace(seed, synced: true) == errSecSuccess
    }

    // The first account's iCloud copy stays: this person's other devices use that one.
    public func erase() throws {
        lock.lock()
        defer { lock.unlock() }
        var gone = [seedItem(synced: false)]
        if let oldService {
            for name in ["\(oldService):no-auth", oldService] {
                gone += ["identity.seed", "identity.importedKeys", "archive.key", "account.refresh", "account.access", "account.id"].map { [kSecClass: kSecClassGenericPassword, kSecAttrService: name, kSecAttrAccount: Data("gryt.\($0)".utf8)] }
            }
        } else {
            gone.append(seedItem(synced: true))
        }
        for item in gone {
            let status = SecItemDelete(item as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else { throw NSError(domain: NSOSStatusErrorDomain, code: Int(status)) }
        }
        synced = false
        do { try FileManager.default.removeItem(at: directory) } catch CocoaError.fileNoSuchFile {}
    }

    // How the account looks in the list while another one is in use.
    public var face: Data? {
        get { try? value("face") }
        set { if let newValue { try? put("face", newValue) } }
    }

    public func copyThemes(from other: DeviceStorage) throws {
        if let themes = try other.value("theme.custom.themes") { try put("theme.custom.themes", themes) }
    }

    private static func hex(_ seed: Data) -> Data {
        Data(seed.map { String(format: "%02x", $0) }.joined().utf8)
    }

    private static func bytes(_ hex: Data) -> Data? {
        let digits = hex.compactMap { Character(UnicodeScalar($0)).hexDigitValue }
        guard hex.count == 64, digits.count == 64 else { return nil }
        return Data(stride(from: 0, to: 64, by: 2).map { UInt8(digits[$0] * 16 + digits[$0 + 1]) })
    }

    static func callbacks(_ storage: DeviceStorage) -> GrytFFI.GrytStorage {
        GrytFFI.GrytStorage(
            ctx: Unmanaged.passUnretained(storage).toOpaque(),
            get: { ctx, key, out in
                DeviceStorage.status { if let value = try DeviceStorage.from(ctx).value(String(cString: key!)) { DeviceStorage.set(out, value) } }
            },
            put: { ctx, key, bytes, len in
                DeviceStorage.status { try DeviceStorage.from(ctx).put(String(cString: key!), Data(bytes: bytes!, count: len)) }
            },
            delete_key: { ctx, key in
                DeviceStorage.status { try DeviceStorage.from(ctx).delete(String(cString: key!)) }
            },
            get_seed: { ctx, out in
                let (status, seed) = DeviceStorage.from(ctx).seed()
                if let seed { DeviceStorage.set(out, seed) }
                // A phone that hasn't been unlocked yet isn't a backup problem.
                return [errSecSuccess, errSecInteractionNotAllowed].contains(status) ? status : GRYT_SEED_UNREACHABLE
            },
            put_seed: { ctx, bytes, len in
                DeviceStorage.from(ctx).putSeed(Data(bytes: bytes!, count: len))
            }
        )
    }

    private static func from(_ ctx: UnsafeMutableRawPointer?) -> DeviceStorage {
        Unmanaged<DeviceStorage>.fromOpaque(ctx!).takeUnretainedValue()
    }

    private static func status(_ body: () throws -> Void) -> Int32 {
        do {
            try body()
            return 0
        } catch {
            return -1
        }
    }

    private static func set(_ out: OpaquePointer?, _ value: Data) {
        value.withUnsafeBytes { gryt_value_set(out, $0.bindMemory(to: UInt8.self).baseAddress, value.count) }
    }
}
