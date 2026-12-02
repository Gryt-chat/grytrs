import AVFAudio
import Foundation
import Gryt
import Observation
import UIKit

struct JoinedServer: Codable, Equatable, Identifiable {
    var host: String
    var name: String
    var secure: Bool
    var id: String { host }
}

enum ConnectionStatus: Equatable {
    case connecting
    case ready
    case error(code: String?, message: String)
    case refused(String)
}

enum DmState: Equatable {
    case sending, waiting
    case failed(String?)
}

struct HeldSend: Equatable {
    var conversationId: String
    var id: String
    var text: String
    var blocked: [Blocked]
}

struct DmMode: Equatable {
    var mode: String
    var reason: String?
}

enum CallPhase: Equatable {
    case asking, connecting, connected
    case failed(String)
}

struct VoiceCall: Equatable {
    var channelId: String
    var name: String
    var phase = CallPhase.asking
    var since: Date?
    var muted = false
    var deafened = false
    var speaking: Set<String> = []
    var micSpeaking = false
}

private let unreachable = "It might be down, or this network can’t see it. Gryt keeps trying in the background."

@MainActor @Observable
final class ServerConnection {
    let server: JoinedServer
    var status = ConnectionStatus.connecting
    var online = false
    var channels: [Channel] = []
    var members: [Member] = []
    var messages: [String: [Message]] = [:]
    var loaded: Set<String> = []
    var pins: [String: [Message]] = [:]
    var me: String?
    var conversations: [Conversation] = []
    var dms: [String: [Message]] = [:]
    var dmLoaded: Set<String> = []
    var dmStates: [String: DmState] = [:]
    var dmModes: [String: DmMode] = [:]
    var reachable: Set<String>?
    var mlsReady = false
    var friends: [Person] = []
    var unconfirmed: [Person] = []
    var incoming: [Person] = []
    var held: HeldSend?
    var returned: [String: String] = [:]
    var voiceSeats: [String: [Seat]] = [:]
    var call: VoiceCall?
    var serverMuted = false
    var serverDeafened = false
    private var echoes: Set<String> = []
    private var dmWanted: String?
    private(set) var openChannel: String?
    var onName: (String) -> Void = { _ in }
    var onChatError: (String) -> Void = { _ in }
    var onOpenDm: (String) -> Void = { _ in }
    var onCallEnded: (String?) -> Void = { _ in }
    private var session: GrytSession?
    private var listener: Task<Void, Never>?

    init(server: JoinedServer) {
        self.server = server
    }

    func start() {
        guard let session = try? GrytSession(storage: .app) else {
            status = .error(code: nil, message: "Gryt couldn’t start a connection.")
            return
        }
        self.session = session
        let env = ProcessInfo.processInfo.environment
        try? session.send(.connect(host: server.host, secure: server.secure, nickname: env["GRYT_DEV_NICKNAME"], secret: env["GRYT_DEV_SEED"]))
        listener = Task { [weak self] in
            for await event in session.events {
                self?.apply(event)
            }
        }
    }

    func open(_ channelId: String) {
        openChannel = channelId
        try? session?.send(.join(conversationId: channelId))
        fetchPins(channelId)
    }

    func fetchPins(_ channelId: String) {
        try? session?.send(.pins(conversationId: channelId))
    }

    func setPinned(_ message: Message, _ pinned: Bool) {
        try? session?.send(.pin(conversationId: message.conversationId, messageId: message.messageId, pinned: pinned))
    }

    func send(_ text: String, to channelId: String) {
        try? session?.send(.send(conversationId: channelId, text: text))
    }

    func openDm(_ conversation: Conversation) {
        try? session?.send(.dmHistory(conversationId: conversation.id))
        if let peer = conversation.other?.id { try? session?.send(.dmMode(conversationId: conversation.id, peer: peer)) }
    }

    func startDm(with serverUserId: String) {
        if let existing = conversations.first(where: { $0.kind != "group" && $0.other?.id == serverUserId }) { return onOpenDm(existing.id) }
        dmWanted = serverUserId
        try? session?.send(.dmOpen(serverUserId: serverUserId))
    }

    func sendDm(_ text: String, to conversationId: String) {
        let id = UUID().uuidString.lowercased()
        dms[conversationId, default: []].append(Message(conversationId: conversationId, messageId: id, senderId: me, nickname: nil, text: text))
        dmStates[id] = .sending
        try? session?.send(.dmSend(conversationId: conversationId, id: id, text: text))
    }

    func sendGroup(_ text: String, to conversationId: String) {
        let id = UUID().uuidString.lowercased()
        messages[conversationId, default: []].append(Message(conversationId: conversationId, messageId: id, senderId: me, nickname: nil, text: text))
        dmStates[id] = .sending
        echoes.insert(id)
        try? session?.send(.groupSend(conversationId: conversationId, id: id, text: text, plaintextOk: false))
    }

    func sendHeld(_ unencrypted: Bool) {
        guard let h = held else { return }
        held = nil
        if unencrypted {
            try? session?.send(.groupSend(conversationId: h.conversationId, id: h.id, text: h.text, plaintextOk: true))
        } else {
            messages[h.conversationId]?.removeAll { $0.messageId == h.id }
            (dmStates[h.id], returned[h.conversationId]) = (nil, h.text)
            echoes.remove(h.id)
        }
    }

    func friend(_ action: String, _ serverUserId: String) {
        try? session?.send(.friend(action: action, serverUserId: serverUserId))
    }

    func confirmFriend(_ serverUserId: String) {
        try? session?.send(.friendConfirm(serverUserId: serverUserId))
    }

    func createGroup(_ memberIds: [String]) {
        try? session?.send(.groupCreate(memberIds: memberIds))
    }

    func renameGroup(_ conversationId: String, _ name: String?) {
        try? session?.send(.groupRename(conversationId: conversationId, name: name))
    }

    func addToGroup(_ conversationId: String, _ serverUserId: String) {
        try? session?.send(.groupAdd(conversationId: conversationId, serverUserId: serverUserId))
    }

    func leaveGroup(_ conversationId: String) {
        try? session?.send(.groupLeave(conversationId: conversationId))
    }

    func joinVoice(_ channelId: String, name: String, muted: Bool = false, deafened: Bool = false) {
        call = VoiceCall(channelId: channelId, name: name, muted: muted, deafened: deafened)
        try? session?.send(.voiceJoin(channelId: channelId, mic: ProcessInfo.processInfo.environment["GRYT_DEV_MIC"]))
        try? session?.send(.voiceMute(muted: muted, deafened: deafened))
    }

    func leaveVoice() {
        call = nil
        try? session?.send(.voiceLeave)
    }

    func setVoice(muted: Bool, deafened: Bool) {
        guard call != nil else { return }
        call?.muted = muted
        call?.deafened = deafened
        try? session?.send(.voiceMute(muted: muted, deafened: deafened))
    }

    private func callFailed(_ message: String) {
        guard call != nil else { return }
        call?.phase = .failed(message)
        try? session?.send(.voiceLeave)
    }

    func askReachable() {
        try? session?.send(.reachable(ids: members.map(\.id)))
    }

    func reconnect() {
        stop()
        status = .connecting
        start()
    }

    func stop() {
        listener?.cancel()
        session?.stop()
        session = nil
        online = false
        mlsReady = false
        call = nil
    }

    private func apply(_ event: Event) {
        switch event {
        case .connecting:
            if status != .ready { status = .connecting }
        case let .ready(name, me):
            status = .ready
            online = true
            self.me = me
            try? session?.send(.friends)
            onName(name)
            if let openChannel { open(openChannel) }
        case let .channels(list):
            channels = list
        case let .members(list):
            members = list
        case let .message(message):
            guard messages[message.conversationId]?.contains(where: { $0.messageId == message.messageId }) != true else { break }
            if message.senderId == me, let i = messages[message.conversationId]?.firstIndex(where: { echoes.contains($0.messageId) }) {
                echoes.remove(messages[message.conversationId]![i].messageId)
                messages[message.conversationId]![i] = message
            } else {
                messages[message.conversationId, default: []].append(message)
            }
        case let .history(list):
            guard let openChannel else { break }
            messages[openChannel] = list
            loaded.insert(openChannel)
        case let .pins(channelId, list):
            pins[channelId] = list
        case let .pinned(channelId, _, _):
            fetchPins(channelId)
        case let .chatError(message?):
            onChatError(message)
        case let .dropped(_, _, gaveUp):
            online = false
            if gaveUp { callFailed("Lost the connection to the server.") } else if call?.phase == .connected { call?.phase = .connecting }
            if status != .ready || gaveUp { status = .error(code: nil, message: unreachable) }
        case let .refused(message, _, false, voice) where status == .ready:
            dmWanted = nil
            if voice, let phase = call?.phase, phase == .asking || phase == .connecting { callFailed(message) } else { onChatError(message) }
        case let .refused(message, code, _, _):
            status = .error(code: code ?? "refused", message: message)
        case let .dms(list):
            conversations = list
            if let wanted = dmWanted, let match = list.first(where: { $0.kind != "group" && $0.other?.id == wanted }) {
                dmWanted = nil
                onOpenDm(match.id)
            }
        case let .dmHistory(conversationId, list, pending):
            dms[conversationId] = list.map { Message(conversationId: conversationId, messageId: $0.id, senderId: $0.senderId, nickname: nil, text: $0.text) }
                + pending.map { Message(conversationId: conversationId, messageId: $0.id, senderId: me, nickname: nil, text: $0.text) }
            for waiting in pending { dmStates[waiting.id] = .waiting }
            dmLoaded.insert(conversationId)
        case let .dmMessage(conversationId, message):
            if dms[conversationId]?.contains(where: { $0.messageId == message.id }) != true {
                dms[conversationId, default: []].append(Message(conversationId: conversationId, messageId: message.id, senderId: message.senderId, nickname: nil, text: message.text))
            }
        case let .dmSent(conversationId, id, text):
            dmStates[id] = nil
            if let text, dms[conversationId]?.contains(where: { $0.messageId == id }) != true {
                dms[conversationId, default: []].append(Message(conversationId: conversationId, messageId: id, senderId: me, nickname: nil, text: text))
            }
        case let .dmWaiting(_, id):
            dmStates[id] = .waiting
        case let .dmFailed(_, id, error):
            dmStates[id] = .failed(error)
            echoes.remove(id)
        case let .groupSent(_, id):
            dmStates[id] = nil
        case let .groupPlaintext(conversationId, id, blocked):
            let text = messages[conversationId]?.first { $0.messageId == id }?.text ?? ""
            held = HeldSend(conversationId: conversationId, id: id, text: text, blocked: blocked)
        case let .dmMode(conversationId, mode, reason):
            dmModes[conversationId] = DmMode(mode: mode, reason: reason)
        case let .friends(confirmed, unconfirmed, incoming):
            (friends, self.unconfirmed, self.incoming) = (confirmed, unconfirmed, incoming)
        case .mlsReady:
            mlsReady = true
        case let .reachable(ids):
            reachable = Set(ids)
        case let .identityRefused(_, message):
            status = .refused(message)
        case let .sidebar(voice):
            voiceSeats = voice
        case .voiceGranted:
            if call?.phase == .asking { call?.phase = .connecting }
        case let .voiceStarted(ok):
            if ok { call?.phase = .connected } else { callFailed("The voice engine didn’t start.") }
            if ok, call?.since == nil { call?.since = .now }
        case let .voiceReport(speaking, micSpeaking):
            guard call != nil else { break }
            if call?.speaking != Set(speaking) { call?.speaking = Set(speaking) }
            if call?.micSpeaking != micSpeaking { call?.micSpeaking = micSpeaking }
        case .voiceReconnecting:
            if call != nil { call?.phase = .connecting }
        case .voiceResumed:
            if call?.phase == .connecting { call?.phase = .connected }
        case let .voiceFailed(message):
            callFailed(message)
        case let .voiceDropped(message):
            guard call != nil else { break }
            call = nil
            onCallEnded(message)
        case let .serverMute(muted, deafened):
            (serverMuted, serverDeafened) = (muted, deafened)
        case let .error(message):
            status = .error(code: nil, message: message)
        default:
            break
        }
    }
}

enum Tab: String, CaseIterable {
    case server, messages, search, you
}

struct DmTarget: Equatable {
    var host: String
    var id: String
}

struct Toast: Equatable, Identifiable {
    let id = UUID()
    var title: String
    var detail: String?
}

@MainActor @Observable
final class Shell {
    var servers: [JoinedServer] { didSet { save(servers, "gryt.servers") } }
    var activeHost: String? { didSet { UserDefaults.standard.set(activeHost, forKey: "gryt.activeServer") } }
    var welcomeSeen: Bool { didSet { UserDefaults.standard.set(welcomeSeen, forKey: "gryt.welcome") } }
    var tab = Tab.server
    var switcherOpen = false
    var addServerOpen = false
    var lanServers: [LanServer] = []
    var looking = false
    var lanBlocked = false
    var lanNothing = false
    private var lanTimeout: Task<Void, Never>?
    private var lanSession: GrytSession?
    private var lanListener: Task<Void, Never>?
    var membersOpen = false
    var menuFor: JoinedServer?
    var toast: Toast?
    var openChannels: [String: String] = [:]
    var openDm: DmTarget?
    var newMessageOpen = false
    var friendsTab = false
    var groupSettings: DmTarget?
    var callOpen = false
    private(set) var connections: [String: ServerConnection] = [:]

    init() {
        let defaults = UserDefaults.standard
        servers = (defaults.data(forKey: "gryt.servers")).flatMap { try? JSONDecoder().decode([JoinedServer].self, from: $0) } ?? []
        activeHost = defaults.string(forKey: "gryt.activeServer")
        welcomeSeen = defaults.bool(forKey: "gryt.welcome")
        switch defaults.string(forKey: "devOpen") {
        case "switcher": switcherOpen = true
        case "add": addServerOpen = true
        case let open?: tab = Tab(rawValue: open) ?? .server
        case nil: break
        }
        if activeHost == nil || !servers.contains(where: { $0.host == activeHost }) { activeHost = servers.first?.host }
        servers.forEach(connect)
    }

    var server: JoinedServer? { servers.first { $0.host == activeHost } }
    var connection: ServerConnection? { activeHost.flatMap { connections[$0] } }

    func show(_ title: String, _ detail: String? = nil) {
        toast = Toast(title: title, detail: detail)
    }

    func lookOnNetwork() {
        stopLooking()
        guard let session = try? GrytSession() else { lanBlocked = true; return }
        lanSession = session
        looking = true
        do { try session.send(.lanScan(start: true)) } catch { stopLooking(); lanBlocked = true; return }
        lanTimeout = Task { [weak self] in
            try? await Task.sleep(for: .seconds(8))
            guard !Task.isCancelled, let self, self.lanServers.isEmpty else { return }
            self.looking = false
            self.lanNothing = true
        }
        lanListener = Task { [weak self] in
            for await event in session.events {
                switch event {
                case let .lanServer(found): if self?.lanServers.contains(found) == false { self?.lanServers.append(found) }
                case let .lanServerGone(host, port): self?.lanServers.removeAll { $0.host == host && $0.port == port }
                case let .error(message) where message.hasPrefix("lan_scan"):
                    self?.stopLooking()
                    self?.lanBlocked = true
                case let .error(message): self?.show(message)
                default: break
                }
            }
        }
    }

    func stopLooking() {
        lanListener?.cancel()
        lanTimeout?.cancel()
        lanBlocked = false
        lanNothing = false
        lanSession?.stop()
        lanSession = nil
        looking = false
        lanServers = []
    }

    func add(_ input: String) {
        var host = input.trimmingCharacters(in: .whitespacesAndNewlines)
        var secure = !(host.hasPrefix("localhost") || host.split(separator: ":").first.map { $0.allSatisfy { $0.isNumber || $0 == "." } } == true)
        for (scheme, isSecure) in [("https://", true), ("http://", false)] where host.lowercased().hasPrefix(scheme) {
            host = String(host.dropFirst(scheme.count))
            secure = isSecure
        }
        while host.hasSuffix("/") { host.removeLast() }
        guard !host.isEmpty else { return show("Type an address first") }
        if !servers.contains(where: { $0.host == host }) {
            let server = JoinedServer(host: host, name: host, secure: secure)
            servers.append(server)
            connect(server)
        }
        activeHost = host
        addServerOpen = false
        tab = .server
    }

    var openChannel: String? { activeHost.flatMap { openChannels[$0] } }

    var inCall: ServerConnection? { connections.values.first { $0.call != nil } }

    func joinVoice(_ channel: Channel) {
        guard let connection else { return }
        callOpen = true
        guard connection.call?.channelId != channel.id else { return }
        withMic { [self] in
            let was = inCall?.call
            inCall?.leaveVoice()
            connection.joinVoice(channel.id, name: channel.name, muted: was?.muted ?? false, deafened: was?.deafened ?? false)
        }
    }

    private func withMic(_ then: @escaping () -> Void) {
        if ProcessInfo.processInfo.environment["GRYT_DEV_MIC"] != nil { return then() }
        Task {
            if await AVAudioApplication.requestRecordPermission() { return then() }
            callOpen = false
            show("Gryt needs the microphone for voice.")
        }
    }

    func leaveCall() {
        inCall?.leaveVoice()
        callOpen = false
    }

    func open(_ channel: Channel) {
        guard let activeHost else { return }
        openChannels[activeHost] = channel.id
    }

    func closeChannel() {
        if let activeHost { openChannels[activeHost] = nil }
    }

    func pick(_ server: JoinedServer) {
        activeHost = server.host
        tab = .server
        switcherOpen = false
    }

    func leave(_ host: String) {
        if inCall?.server.host == host { callOpen = false }
        connections.removeValue(forKey: host)?.stop()
        servers.removeAll { $0.host == host }
        if activeHost == host { activeHost = servers.first?.host }
    }

    func copyAddress(_ host: String) {
        UIPasteboard.general.string = host
    }

    private func connect(_ server: JoinedServer) {
        let connection = ServerConnection(server: server)
        connection.onName = { [weak self] name in
            guard let self, let i = servers.firstIndex(where: { $0.host == server.host }), servers[i].name != name else { return }
            servers[i].name = name
        }
        connection.onChatError = { [weak self] in self?.show($0) }
        connection.onCallEnded = { [weak self] message in
            self?.callOpen = false
            if let message { self?.show(message) }
        }
        connection.onOpenDm = { [weak self] id in
            self?.openDm = DmTarget(host: server.host, id: id)
            self?.tab = .messages
        }
        connections[server.host] = connection
        connection.start()
    }

    private func save<T: Encodable>(_ value: T, _ key: String) {
        UserDefaults.standard.set(try? JSONEncoder().encode(value), forKey: key)
    }
}
