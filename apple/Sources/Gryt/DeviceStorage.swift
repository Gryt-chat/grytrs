import Foundation
import GrytFFI
import Security

public final class DeviceStorage: @unchecked Sendable {
    public static let app = DeviceStorage(directory: appDirectory, keychainService: "chat.gryt.identity")

    private static var appDirectory: URL {
        let own = URL.applicationSupportDirectory.appending(path: "Gryt", directoryHint: .isDirectory)
        guard let group = Bundle.main.object(forInfoDictionaryKey: "GrytAppGroup") as? String,
              let shared = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?.appending(path: "Gryt", directoryHint: .isDirectory) else { return own }
        let files = FileManager.default
        if files.fileExists(atPath: own.path), !files.fileExists(atPath: shared.path) {
            do { try files.moveItem(at: own, to: shared) } catch { return own }
        }
        return shared
    }

    private let directory: URL
    private let service: String
    private let lock = NSLock()

    public init(directory: URL, keychainService: String) {
        self.directory = directory
        service = keychainService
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
    }

    func delete(_ key: String) throws {
        lock.lock()
        defer { lock.unlock() }
        do {
            try FileManager.default.removeItem(at: file(key))
        } catch CocoaError.fileNoSuchFile {}
    }

    private var seedItem: [CFString: Any] {
        [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrAccount: "seed", kSecAttrSynchronizable: false]
    }

    func seed() -> (OSStatus, Data?) {
        lock.lock()
        defer { lock.unlock() }
        var query = seedItem
        query[kSecReturnData] = true
        query[kSecMatchLimit] = kSecMatchLimitOne
        var found: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &found)
        if status == errSecItemNotFound { return (errSecSuccess, nil) }
        return (status, found as? Data)
    }

    func putSeed(_ seed: Data) -> OSStatus {
        lock.lock()
        defer { lock.unlock() }
        var item = seedItem
        item[kSecValueData] = seed
        item[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let added = SecItemAdd(item as CFDictionary, nil)
        guard added == errSecDuplicateItem else { return added }
        return SecItemUpdate(seedItem as CFDictionary, [kSecValueData: seed] as CFDictionary)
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
                return status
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
