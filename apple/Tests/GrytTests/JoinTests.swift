import Foundation
import Gryt
import Security
import XCTest

final class JoinTests: XCTestCase {
    func testAPingComesBackAsAPong() async throws {
        let session = try GrytSession()
        defer { session.stop() }
        try session.send(.ping(id: 1))
        var events = session.events.makeAsyncIterator()
        let event = await events.next()
        XCTAssertEqual(event, .pong(id: 1))
    }

    func testAStoppedSessionRefusesCommands() throws {
        let session = try GrytSession()
        session.stop()
        XCTAssertThrowsError(try session.send(.ping(id: 2)))
    }

    func testJoinsATextChannelAndReadsBackItsOwnMessage() async throws {
        guard let host = ProcessInfo.processInfo.environment["GRYT_TEST_HOST"] else {
            throw XCTSkip("set GRYT_TEST_HOST to a gryt-server's host:port")
        }
        let session = try GrytSession()
        let watchdog = Task {
            try await Task.sleep(for: .seconds(30))
            session.stop()
        }
        defer {
            watchdog.cancel()
            session.stop()
        }
        var events = session.events.makeAsyncIterator()
        func next<T>(_ match: (Event) -> T?) async throws -> T {
            while let event = await events.next() {
                switch event {
                case .error, .refused, .identityRefused: XCTFail("\(event)")
                default: if let found = match(event) { return found }
                }
            }
            throw GrytError.stopped
        }

        let secret = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc"
        try session.send(.connect(host: host, nickname: "swift", secret: secret))
        let channel = try await next { if case let .channels(cs, _, _, _) = $0 { cs.first { $0.kind == "text" } } else { nil } }
        try session.send(.join(conversationId: channel.id))
        _ = try await next { if case let .history(id, ms, _, _, _) = $0, id == channel.id { ms } else { nil } }
        let said = "swift \(UUID().uuidString)"
        try session.send(.send(conversationId: channel.id, text: said))
        let echo = try await next { if case let .message(m) = $0, m.text == said { m } else { nil } }
        XCTAssertEqual(echo.conversationId, channel.id)
        print("joined \(host) and read back \"\(said)\" in \(channel.name)")
    }

    func testASessionWithStorageKeepsItsIdentityAcrossARestart() async throws {
        guard let host = ProcessInfo.processInfo.environment["GRYT_TEST_HOST"] else {
            throw XCTSkip("set GRYT_TEST_HOST to a gryt-server's host:port")
        }
        let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        let service = "chat.gryt.test.\(UUID().uuidString)"
        let seedItem = [kSecClass: kSecClassGenericPassword, kSecAttrService: service, kSecAttrSynchronizable: kSecAttrSynchronizableAny] as CFDictionary
        defer {
            try? FileManager.default.removeItem(at: directory)
            SecItemDelete(seedItem)
        }
        if SecItemCopyMatching(seedItem, nil) == errSecMissingEntitlement {
            throw XCTSkip("the Keychain needs an app here: run GrytApp's tests")
        }

        func me(_ storage: DeviceStorage?) async throws -> String {
            let session = try GrytSession(storage: storage)
            let watchdog = Task {
                try await Task.sleep(for: .seconds(30))
                session.stop()
            }
            defer {
                watchdog.cancel()
                session.stop()
            }
            try session.send(.connect(host: host, nickname: "swift"))
            for await event in session.events {
                switch event {
                case .error, .refused, .identityRefused: XCTFail("\(event)")
                case let .ready(_, me?): return me
                default: break
                }
            }
            throw GrytError.stopped
        }

        let first = try await me(DeviceStorage(directory: directory, keychainService: service))
        XCTAssertEqual(SecItemCopyMatching(seedItem, nil), errSecSuccess)
        let again = try await me(DeviceStorage(directory: directory, keychainService: service))
        let stranger = try await me(nil)
        XCTAssertEqual(again, first)
        XCTAssertNotEqual(stranger, first)
    }
}
