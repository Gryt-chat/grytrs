import Foundation
import GrytFFI

public enum Command: Encodable, Sendable {
    case ping(id: Int)
    case connect(host: String, secure: Bool = false, nickname: String? = nil, secret: String? = nil)
    case join(conversationId: String)
    case send(conversationId: String, text: String)
    case pin(conversationId: String, messageId: String, pinned: Bool)
    case pins(conversationId: String)
    case lanScan(start: Bool)

    private enum Key: String, CodingKey {
        case type, id, host, secure, nickname, secret, text, pinned, action
        case conversationId = "conversation_id"
        case messageId = "message_id"
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: Key.self)
        switch self {
        case let .ping(id):
            try c.encode("ping", forKey: .type)
            try c.encode(id, forKey: .id)
        case let .connect(host, secure, nickname, secret):
            try c.encode("connect", forKey: .type)
            try c.encode(host, forKey: .host)
            try c.encode(secure, forKey: .secure)
            try c.encodeIfPresent(nickname, forKey: .nickname)
            try c.encodeIfPresent(secret, forKey: .secret)
        case let .join(conversationId):
            try c.encode("join", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
        case let .send(conversationId, text):
            try c.encode("send", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(text, forKey: .text)
        case let .pin(conversationId, messageId, pinned):
            try c.encode("pin", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
            try c.encode(messageId, forKey: .messageId)
            try c.encode(pinned, forKey: .pinned)
        case let .pins(conversationId):
            try c.encode("pins", forKey: .type)
            try c.encode(conversationId, forKey: .conversationId)
        case let .lanScan(start):
            try c.encode("lan_scan", forKey: .type)
            try c.encode(start ? "start" : "stop", forKey: .action)
        }
    }
}

public struct LanServer: Decodable, Sendable, Equatable, Identifiable {
    public let name: String
    public let host: String
    public let port: Int
    public let addr: String
    public let version: String?
    public let serverId: String?
    public var id: String { addr }
}

public struct Channel: Decodable, Sendable, Equatable {
    public let id: String
    public let name: String
    public let kind: String
}

public struct Member: Decodable, Sendable, Equatable {
    public let id: String
    public let name: String
    public let presence: String
}

public struct Message: Decodable, Sendable, Equatable {
    public let conversationId: String
    public let messageId: String
    public let senderId: String?
    public let nickname: String?
    public let text: String
}

public enum Event: Decodable, Sendable, Equatable {
    case pong(id: Int?)
    case error(String)
    case connecting
    case dropped(error: String, misses: Int, gaveUp: Bool)
    case ready(server: String, me: String?)
    case channels([Channel])
    case members([Member])
    case message(Message)
    case history([Message])
    case pins(conversationId: String, messages: [Message])
    case pinned(conversationId: String, messageId: String, pinned: Bool)
    case lanScan(state: String)
    case lanServer(LanServer)
    case lanServerGone(host: String, port: Int)
    case chatError(String?)
    case refused(message: String, error: String?, fatal: Bool)
    case identityRefused(reason: String, message: String)
    case unknown(String)

    private enum Key: String, CodingKey {
        case type, id, message, error, misses, gaveUp, server, me, channels, members, messages, fatal, reason, conversationId, messageId, pinned, state, host, port
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        let type = try c.decode(String.self, forKey: .type)
        switch type {
        case "pong": self = .pong(id: try c.decodeIfPresent(Int.self, forKey: .id))
        case "error": self = .error(try c.decode(String.self, forKey: .message))
        case "connecting": self = .connecting
        case "dropped":
            self = .dropped(
                error: try c.decode(String.self, forKey: .error),
                misses: try c.decode(Int.self, forKey: .misses),
                gaveUp: try c.decode(Bool.self, forKey: .gaveUp)
            )
        case "ready": self = .ready(server: try c.decode(String.self, forKey: .server), me: try c.decodeIfPresent(String.self, forKey: .me))
        case "channels": self = .channels(try c.decode([Channel].self, forKey: .channels))
        case "members": self = .members(try c.decode([Member].self, forKey: .members))
        case "message": self = .message(try Message(from: decoder))
        case "history": self = .history(try c.decode([Message].self, forKey: .messages))
        case "chat_error": self = .chatError(try c.decodeIfPresent(String.self, forKey: .message))
        case "pins": self = .pins(conversationId: try c.decode(String.self, forKey: .conversationId), messages: try c.decode([Message].self, forKey: .messages))
        case "pinned":
            self = .pinned(
                conversationId: try c.decode(String.self, forKey: .conversationId),
                messageId: try c.decode(String.self, forKey: .messageId),
                pinned: try c.decode(Bool.self, forKey: .pinned)
            )
        case "lan_scan": self = .lanScan(state: try c.decode(String.self, forKey: .state))
        case "lan_server": self = .lanServer(try LanServer(from: decoder))
        case "lan_server_gone": self = .lanServerGone(host: try c.decode(String.self, forKey: .host), port: try c.decode(Int.self, forKey: .port))
        case "refused":
            self = .refused(
                message: try c.decode(String.self, forKey: .message),
                error: try c.decodeIfPresent(String.self, forKey: .error),
                fatal: try c.decode(Bool.self, forKey: .fatal)
            )
        case "identity_refused":
            self = .identityRefused(reason: try c.decode(String.self, forKey: .reason), message: try c.decode(String.self, forKey: .message))
        default: throw DecodingError.dataCorruptedError(forKey: .type, in: c, debugDescription: "unknown event \(type)")
        }
    }
}

public enum GrytError: Error {
    case badConfig
    case stopped
    case refused
}

public final class GrytSession: @unchecked Sendable {
    public let events: AsyncStream<Event>
    private let continuation: AsyncStream<Event>.Continuation
    private let lock = NSLock()
    private var handle: OpaquePointer?
    private let sink: Unmanaged<EventSink>
    private let storage: DeviceStorage?

    public init(config: [String: String] = [:], storage: DeviceStorage? = nil) throws {
        let json = String(decoding: try JSONEncoder().encode(config), as: UTF8.self)
        let made = if let storage {
            withUnsafePointer(to: DeviceStorage.callbacks(storage)) { gryt_session_new(json, $0) }
        } else {
            gryt_session_new(json, nil)
        }
        guard let handle = made else { throw GrytError.badConfig }
        self.handle = handle
        self.storage = storage
        (events, continuation) = AsyncStream.makeStream(of: Event.self)
        sink = Unmanaged.passRetained(EventSink(continuation))
        gryt_session_set_event_callback(handle, { data, json in
            Unmanaged<EventSink>.fromOpaque(data!).takeUnretainedValue().yield(String(cString: json!))
        }, sink.toOpaque())
    }

    deinit {
        stop()
        sink.release()
    }

    public func send(_ command: Command) throws {
        let json = String(decoding: try JSONEncoder().encode(command), as: UTF8.self)
        lock.lock()
        defer { lock.unlock() }
        guard let handle else { throw GrytError.stopped }
        guard gryt_session_send_json(handle, json) == 0 else { throw GrytError.refused }
    }

    public func stop() {
        lock.lock()
        let handle = self.handle
        self.handle = nil
        lock.unlock()
        if let handle { gryt_session_free(handle) }
        continuation.finish()
    }
}

private final class EventSink: @unchecked Sendable {
    private let continuation: AsyncStream<Event>.Continuation
    private let decoder = JSONDecoder()

    init(_ continuation: AsyncStream<Event>.Continuation) {
        self.continuation = continuation
        decoder.keyDecodingStrategy = .convertFromSnakeCase
    }

    func yield(_ json: String) {
        continuation.yield((try? decoder.decode(Event.self, from: Data(json.utf8))) ?? .unknown(json))
    }
}
