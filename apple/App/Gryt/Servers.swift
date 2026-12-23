import AuthenticationServices
import AVFAudio
import Foundation
import Gryt
import Observation
import UIKit

struct GrytAccount: Equatable {
    var email: String?
}

final class SignInAnchor: NSObject, ASWebAuthenticationPresentationContextProviding {
    @MainActor static let shared = SignInAnchor()

    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        MainActor.assumeIsolated { UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first ?? ASPresentationAnchor() }
    }
}

struct JoinedServer: Codable, Equatable, Identifiable {
    var host: String
    var name: String
    var secure: Bool?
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

struct DmNotice: Equatable {
    var peer: String
    var text: String
    var actions: [NoticeAction]
}

enum CallPhase: Equatable {
    case asking, connecting, connected
    case failed(String)
}

struct VoiceCall: Equatable {
    var channelId: String
    var name: String
    var conversation = false
    var phase = CallPhase.asking
    var since: Date?
    var muted = false
    var deafened = false
    var speaking: Set<String> = []
    var micSpeaking = false
    var camera = false
    var front = true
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
    var pictureSaving = false
    var pendingDrafts: [String: String] = [:]
    var filesSent: [String: FilesSent] = [:]
    var linkCards: [String: LinkCard?] = [:]
    var cards: [String: MemberCardArt] = [:]
    var mine: Member? { members.first { $0.id == me } }
    func emojiPicture(_ src: String) -> URL? {
        src.count > 2 && src.hasPrefix(":") && src.hasSuffix(":") ? customEmojis[String(src.dropFirst().dropLast())] : nil
    }

    func picture(of id: String?) -> URL? { members.first { $0.id == id }?.picture.flatMap(URL.init(string:)) }
    var conversations: [Conversation] = []
    var dms: [String: [Message]] = [:]
    private var opened: [String: String] = [:]
    @ObservationIgnored private var opening: Set<String> = []
    var dmLoaded: Set<String> = []
    var discord = DiscordImport()
    var threads: [String: ThreadSummary] = [:]
    var thread: OpenThread? {
        didSet { if thread == nil, oldValue != nil { ask(.threadClose) } }
    }
    var threadUnread: [String: Int] = [:]
    var unread = Unread()
    var notifyMenu: NotifyMenu?
    var scope: ScopeView?
    var scopeChannel: Channel?
    @ObservationIgnored var pendingRoot: String?
    var forum: ForumView?
    var composingTopic = false
    var dmStates: [String: DmState] = [:]
    var mlsReports = false
    private var serverMay: [String] = []
    var pollRoles: [PollRole]?
    var quickReactions: [String] = []
    var picking: Message?
    var emojiPicker: (custom: [EmojiItem], recent: [EmojiItem], groups: [EmojiGroup])?
    var customEmojis: [String: URL] = [:]
    var emojiResults: (query: String, items: [EmojiItem])?
    var mentionCandidates: (requestId: String, items: [MentionCandidate])?
    var typing: (conversationId: String, label: String)?
    var threadTyping: (threadId: String, label: String)?
    var searchAnswer: SearchTab?
    var hasOlder: Set<String> = []
    var detached: Set<String> = []
    var newBelow: [String: Int] = [:]
    var openedAt: OpenAt?
    var notifyFromChannel = false
    var dmModes: [String: DmMode] = [:]
    var dmNotices: [String: DmNotice] = [:]
    var reachable: Set<String>?
    var mlsReady = false
    var friends: [Person] = []
    var unconfirmed: [Person] = []
    var incoming: [Person] = []
    var held: HeldSend?
    var privateDrafts: [String: String] = [:]
    var returned: [String: String] = [:]
    var replying: [String: Message] = [:]
    var editing: [String: Message] = [:]
    var shared: [String: IncomingShare] = [:]
    var voiceSeats: [String: [Seat]] = [:]
    var call: VoiceCall? { didSet { if call?.camera != true { cameraSender?.stop(); cameraSender = nil } } }
    private var cameraSender: CameraSender?
    var pushToTalk = false { didSet { talking = false } }
    var talking = false { didSet { if talking != oldValue { sendMute() } } }
    var serverMuted = false
    var serverDeafened = false
    var ringing: Ring?
    var calling: Ring?
    var callMembers: [String: [CallSeat]] = [:]
    private var audioWhenReady: Bool?
    private var echoes: Set<String> = []
    private var dmWanted: String?
    private(set) var openChannel: String?
    var onName: (String) -> Void = { _ in }
    var onChatError: (String) -> Void = { _ in }
    var onApproveAsk: (ApproveAsk) -> Void = { _ in }
    var onOpenDm: (String) -> Void = { _ in }
    var onCallEnded: (String, String?) -> Void = { _, _ in }
    var onMuted: (String, Bool) -> Void = { _, _ in }
    var onRing: (Ring) -> Void = { _ in }
    var onRingEnded: (String, String?) -> Void = { _, _ in }
    var onCallConnected: (String) -> Void = { _ in }
    var contact = ContactPrefs()
    var mlsDevice: String?
    var ownDevices: [OwnDevice]?
    var ownDevicesError: String?
    var onMlsReady: () -> Void = {}
    var onChannels: () -> Void = {}
    var onNotice: (Notice) -> Void = { _ in }
    var onSound: (String) -> Void = { _ in }
    var rights: Rights?
    var overview: ServerOverview?
    var inviteList: InviteList?
    var refusals = 0
    var bans: (loaded: Bool, bans: [Ban])?
    var memberActions: (id: String, items: [MemberAction], report: Bool)?
    var onReady: () -> Void = {}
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
        dmNotices = [:]
        session.onVideo { VideoFeed.shared.frame(user: $0, track: $1, codec: $2, data: $3) }
        let env = ProcessInfo.processInfo.environment
        try? session.send(.connect(host: server.host, secure: server.secure, nickname: env["GRYT_DEV_NICKNAME"], secret: env["GRYT_DEV_SEED"]))
        setContactPrefs(contact)
        listener = Task { [weak self] in
            for await event in session.events {
                self?.apply(event)
            }
        }
    }

    func unregisterPush() {
        try? session?.send(.pushUnregister(relay: ProcessInfo.processInfo.environment["GRYT_DEV_PUSH_RELAY"]))
    }

    func registerPush(_ token: String) {
        guard status == .ready else { return }
        #if DEBUG
        let sandbox = true
        #else
        let sandbox = false
        #endif
        try? session?.send(.pushRegister(token: token, relay: ProcessInfo.processInfo.environment["GRYT_DEV_PUSH_RELAY"], sandbox: sandbox))
    }

    func setBackground(_ background: Bool) {
        try? session?.send(.pushPresence(background: background))
    }

    func watch(user: String, track: Int, on: Bool) {
        try? session?.send(.videoWatch(user: user, track: track, on: on))
    }

    func setCamera(on: Bool, front: Bool = true, failed: @escaping (String) -> Void = { _ in }) {
        guard call != nil, let session, let me else { return }
        call?.front = front
        call?.camera = on
        try? session.send(.camera(on: on))
        guard on else { return }
        cameraSender?.stop()
        let sender = CameraSender(session: session, me: me)
        cameraSender = sender
        sender.start(front: front) { [weak self] problem in self?.setCamera(on: false); failed(problem) }
    }

    func open(_ channelId: String) {
        if openChannel != channelId { thread = nil }
        openChannel = channelId
        try? session?.send(.join(conversationId: channelId))
        fetchPins(channelId)
    }

    func markRead(_ conversationId: String? = nil) {
        try? session?.send(.markRead(conversationId: conversationId))
    }

    func close(_ channelId: String) {
        if openChannel == channelId { openChannel = nil }
        try? session?.send(.channelClose(conversationId: channelId))
    }

    func preview(_ url: String, in conversationId: String) {
        try? session?.send(.linkPreview(url: url, conversationId: conversationId))
    }

    // A sealed picture or video opens into the cache the first time it's drawn, and draws from there.
    func opened(_ files: [MessageFile]?) -> [MessageFile]? {
        files?.map { f in
            guard f.sealed == true, f.state == "image" || f.state == "video" else { return f }
            guard let url = opened[f.id] else {
                if opening.insert(f.id).inserted {
                    try? session?.send(.openFile(id: f.id, dir: FileManager.default.temporaryDirectory.appendingPathComponent("sealed").path))
                }
                return f
            }
            var f = f
            (f.url, f.full) = (url, url)
            return f
        }
    }

    func setContactPrefs(_ prefs: ContactPrefs) {
        contact = prefs
        try? session?.send(.contactPrefs(messages: prefs.messages, calls: prefs.sentCalls))
    }

    func setNickname(_ name: String) {
        try? session?.send(.setNickname(name))
    }

    func setPicture(path: String, mime: String) {
        pictureSaving = true
        do { try session?.send(.setPicture(path: path, mime: mime)) } catch { pictureSaving = false }
    }

    func listDevices() {
        try? session?.send(.dmDevices)
    }

    func removeDevice(_ id: String) {
        try? session?.send(.dmDeviceRemove(deviceId: id))
    }

    func dmAsk(_ conversationId: String, _ action: String, peer: String) {
        try? session?.send(.dmAsk(conversationId: conversationId, action: action, peer: peer))
    }

    func approveDeny(_ askId: String) {
        try? session?.send(.approveDeny(askId: askId))
    }

    func ask(_ command: Command) {
        try? session?.send(command)
    }

    func pickEmoji(for message: Message) {
        picking = message
        ask(.emojiPicker)
    }

    func react(_ message: Message, _ src: String, record: Bool = false) {
        ask(.react(conversationId: message.conversationId, messageId: message.messageId, src: src, record: record))
    }

    func openScope(_ channel: Channel) {
        scope = nil
        scopeChannel = channel
        ask(.scopeOpen(channelId: channel.id))
    }

    // TS jumpTo: a loaded message scrolls into view, anything else opens history at it.
    func jumpTo(_ channelId: String, _ messageId: String, scroll: (String) -> Void) {
        if messages[channelId]?.contains(where: { $0.messageId == messageId }) == true { return scroll(messageId) }
        ask(.history(.around, conversationId: channelId, messageId: messageId))
    }

    func toPresent(_ channelId: String) {
        newBelow[channelId] = nil
        if detached.contains(channelId) { ask(.history(.present, conversationId: channelId)) }
    }

    func fetchPins(_ channelId: String) {
        try? session?.send(.pins(conversationId: channelId))
    }

    func setPinned(_ message: Message, _ pinned: Bool) {
        try? session?.send(.pin(conversationId: message.conversationId, messageId: message.messageId, pinned: pinned))
    }

    func acknowledged(_ id: String) -> Bool { !echoes.contains(id) && dmStates[id] == nil }
    func may(_ conversation: String, _ permission: String) -> Bool { (channels.first { $0.id == conversation }?.may ?? serverMay).contains(permission) }

    // A 1:1 DM is MLS, with no server copy, so its changes go over MLS like the message did.
    func edit(_ message: Message, _ text: String) {
        if dms[message.conversationId] != nil { return ask(.dmChange(conversationId: message.conversationId, kind: "edit", id: message.messageId, text: text, original: message.text)) }
        try? session?.send(.edit(conversationId: message.conversationId, messageId: message.messageId, text: text, original: message.text))
    }

    func delete(_ message: Message) {
        if dms[message.conversationId] != nil { return ask(.dmChange(conversationId: message.conversationId, kind: "delete", id: message.messageId)) }
        try? session?.send(.delete(conversationId: message.conversationId, messageId: message.messageId))
    }

    func report(_ message: Message) {
        let (c, id) = (message.conversationId, message.messageId)
        try? session?.send(dms[c] != nil ? .reportMlsMessage(conversationId: c, messageId: id, senderId: message.senderId ?? "", text: message.text) : .reportMessage(conversationId: c, messageId: id))
    }

    func send(_ text: String, to channelId: String, files: [OutgoingFile] = [], replyTo: String? = nil, threadId: String? = nil) {
        try? session?.send(.send(conversationId: channelId, text: text, files: files, replyTo: replyTo, threadId: threadId))
    }

    func discordOpen(_ path: String) {
        discord = DiscordImport(busy: true)
        try? session?.send(.discordOpen(path: path))
    }

    func discordPlan(_ dm: DiscordDm) {
        discord.picked = dm
        discord.busy = true
        discord.error = nil
        try? session?.send(.discordPlan(channelId: dm.channelId))
    }

    func discordStart(_ conversationId: String, everything: Bool) {
        discord.started = true
        discord.error = nil
        try? session?.send(.discordStart(conversationId: conversationId, everything: everything, dir: FileManager.default.temporaryDirectory.path))
    }

    func discordStop() {
        if discord.started && discord.done == nil { try? session?.send(.discordStop) }
        discord = DiscordImport()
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

    func sendDm(_ text: String, to conversationId: String, replyTo: String? = nil) {
        let id = UUID().uuidString.lowercased()
        dms[conversationId, default: []].append(echo(id, conversationId, text, replyTo))
        dmStates[id] = .sending
        try? session?.send(.dmSend(conversationId: conversationId, id: id, text: text, replyTo: replyTo))
    }

    func sendGroup(_ text: String, to conversationId: String, replyTo: String? = nil) {
        let id = UUID().uuidString.lowercased()
        messages[conversationId, default: []].append(echo(id, conversationId, text, replyTo))
        dmStates[id] = .sending
        echoes.insert(id)
        try? session?.send(.groupSend(conversationId: conversationId, id: id, text: text, plaintextOk: false, replyTo: replyTo))
    }

    func discardSend(_ id: String, in conversationId: String) {
        dmStates[id] = nil
        dms[conversationId]?.removeAll { $0.messageId == id }
        messages[conversationId]?.removeAll { $0.messageId == id }
    }

    func retrySend(_ m: Message, group: Bool) {
        discardSend(m.messageId, in: m.conversationId)
        if group { sendGroup(m.text, to: m.conversationId, replyTo: m.replyTo) } else { sendDm(m.text, to: m.conversationId, replyTo: m.replyTo) }
    }

    private func echo(_ id: String, _ conversationId: String, _ text: String, _ replyTo: String?) -> Message {
        var m = Message(conversationId: conversationId, messageId: id, senderId: me, nickname: nil, text: text, createdAt: Date.now.formatted(.iso8601))
        (m.replyTo, m.quote) = (replyTo, text.split(whereSeparator: \.isWhitespace).joined(separator: " "))
        return m
    }

    func sendHeld(_ unencrypted: Bool) {
        guard let h = held else { return }
        held = nil
        if unencrypted {
            let replyTo = messages[h.conversationId]?.first { $0.messageId == h.id }?.replyTo
            try? session?.send(.groupSend(conversationId: h.conversationId, id: h.id, text: h.text, plaintextOk: true, replyTo: replyTo))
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

    func joinVoice(_ channelId: String, name: String, conversation: Bool = false, muted: Bool = false, deafened: Bool = false, waitForAudio: Bool = false) {
        call = VoiceCall(channelId: channelId, name: name, conversation: conversation, muted: muted, deafened: deafened)
        if !waitForAudio { startAudio(system: false) }
    }

    func startAudio(system: Bool) {
        guard let call else { return }
        guard status == .ready, online else { return audioWhenReady = system }
        try? session?.send(.voiceJoin(channelId: call.channelId, mic: ProcessInfo.processInfo.environment["GRYT_DEV_MIC"], session: system ? "system" : nil))
        sendMute()
    }

    private func sendMute() {
        guard let call else { return }
        try? session?.send(.voiceMute(muted: call.muted || (pushToTalk && !talking), deafened: call.deafened))
    }

    func leaveVoice() {
        talking = false
        if let id = call?.channelId, calling?.conversationId == id { cancel(id) }
        call = nil
        audioWhenReady = nil
        try? session?.send(.voiceLeave)
    }

    func setVoice(muted: Bool, deafened: Bool) {
        guard let was = call else { return }
        call?.muted = muted
        call?.deafened = deafened
        sendMute()
        if was.conversation, was.muted != muted { onMuted(was.channelId, muted) }
    }

    private func lost(gaveUp: Bool) {
        online = false
        if gaveUp { callFailed("Lost the connection to the server.") } else if call?.phase == .connected { call?.phase = .connecting }
        if gaveUp, let r = ringing {
            ringing = nil
            onRingEnded(r.conversationId, nil)
        }
        if status != .ready || gaveUp { status = .error(code: nil, message: unreachable) }
    }

    private func callFailed(_ message: String) {
        guard let failed = call else { return }
        try? session?.send(.voiceLeave)
        guard failed.conversation else {
            call?.phase = .failed(message)
            return
        }
        if calling?.conversationId == failed.channelId { cancel(failed.channelId) }
        call = nil
        onCallEnded(failed.channelId, message)
    }

    func ring(_ conversationId: String) {
        try? session?.send(.callRing(conversationId: conversationId))
    }

    func decline(_ conversationId: String) {
        if ringing?.conversationId == conversationId { ringing = nil }
        try? session?.send(.callDecline(conversationId: conversationId))
    }

    func cancel(_ conversationId: String) {
        if calling?.conversationId == conversationId { calling = nil }
        try? session?.send(.callCancel(conversationId: conversationId))
    }

    func answer(_ conversationId: String, name: String, waitForAudio: Bool) {
        if ringing?.conversationId == conversationId { ringing = nil }
        joinVoice(conversationId, name: name, conversation: true, waitForAudio: waitForAudio)
    }

    func title(of conversationId: String, or fallback: String) -> String {
        conversations.first { $0.id == conversationId }?.title ?? fallback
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
        mlsDevice = nil
        if let r = ringing { onRingEnded(r.conversationId, nil) }
        if let c = call { onCallEnded(c.channelId, nil) }
        call = nil
        audioWhenReady = nil
        (ringing, calling) = (nil, nil)
    }

    private func apply(_ event: Event) {
        switch event {
        case .connecting:
            if status != .ready { status = .connecting }
        case let .linkPreview(url, card): linkCards[url] = .some(card)
        case let .memberCard(art): cards[art.memberId] = art
        case let .fileOpened(id, path):
            if let path { opened[id] = URL(fileURLWithPath: path).absoluteString } else { opening.remove(id) }
        case let .sound(name): onSound(name)
        case let .ready(name, me):
            status = .ready
            online = true
            if self.me != me { privateDrafts.removeAll() }
            self.me = me
            try? session?.send(.friends)
            try? session?.send(.unread)
            try? session?.send(.quickReactions)
            onName(name)
            onReady()
            if let openChannel { open(openChannel) }
            if let t = thread?.summary { openThread(t) }
            if let system = audioWhenReady {
                audioWhenReady = nil
                startAudio(system: system)
            }
        case let .quickReactions(list): quickReactions = list
        case let .emojiPicker(custom, recent, groups): emojiPicker = (custom, recent, groups)
        case let .customEmojis(list): customEmojis = Dictionary(list.compactMap { e in URL(string: e.url).map { (e.name, $0) } }) { a, _ in a }
        case let .emojiResults(query, items): emojiResults = (query, items)
        case let .mentionCandidates(requestId, items): mentionCandidates = (requestId, items)
        case let .channels(list, may, roles):
            serverMay = may
            pollRoles = roles
            let changed = list.map(\.id) != channels.map(\.id)
            channels = list
            if changed { onChannels() }
        case let .members(list):
            members = list
        case let .message(message) where message.threadId?.isEmpty == false:
            if thread?.summary.threadId == message.threadId, thread?.replies.contains(where: { $0.messageId == message.messageId }) == false { thread?.replies.append(message) }
            if let notice = message.notice { onNotice(notice) }
        case let .message(message) where message.below == true:
            newBelow[message.conversationId, default: 0] += 1
            if let notice = message.notice { onNotice(notice) }
        case let .message(message):
            if let i = messages[message.conversationId]?.firstIndex(where: { $0.messageId == message.messageId }) {
                messages[message.conversationId]![i] = message
                break
            }
            if message.senderId == me, let i = messages[message.conversationId]?.firstIndex(where: { echoes.contains($0.messageId) }) {
                echoes.remove(messages[message.conversationId]![i].messageId)
                messages[message.conversationId]![i] = message
            } else {
                messages[message.conversationId, default: []].append(message)
            }
            if let notice = message.notice { onNotice(notice) }
        case let .history(channelId, list, older, apart, at):
            messages[channelId] = list
            loaded.insert(channelId)
            if older { hasOlder.insert(channelId) } else { hasOlder.remove(channelId) }
            if apart { detached.insert(channelId) } else { detached.remove(channelId); newBelow[channelId] = nil }
            if let at { openedAt = at }
        case let .openAt(at):
            openedAt = at
        case let .pins(channelId, list):
            pins[channelId] = list
        case let .pinned(channelId, _, _):
            fetchPins(channelId)
        case let .poll(conversationId, id, poll):
            if let i = thread?.replies.firstIndex(where: { $0.messageId == id }) { thread?.replies[i].poll = poll }
            if thread?.root?.messageId == id { thread?.root?.poll = poll }
            if let i = messages[conversationId]?.firstIndex(where: { $0.messageId == id }) { messages[conversationId]![i].poll = poll }
        case let .messageEdited(m):
            if let i = thread?.replies.firstIndex(where: { $0.messageId == m.messageId }) { thread?.replies[i] = m }
            if thread?.root?.messageId == m.messageId { thread?.root = m }
            if let i = messages[m.conversationId]?.firstIndex(where: { $0.messageId == m.messageId }) { messages[m.conversationId]![i] = m }
            if let i = pins[m.conversationId]?.firstIndex(where: { $0.messageId == m.messageId }) { pins[m.conversationId]![i] = m }
        case let .messageDeleted(conversationId, id):
            thread?.replies.removeAll { $0.messageId == id }
            if thread?.root?.messageId == id { thread?.root = nil }
            messages[conversationId]?.removeAll { $0.messageId == id }
            pins[conversationId]?.removeAll { $0.messageId == id }
            if editing[conversationId]?.messageId == id { editing[conversationId] = nil }
            if replying[conversationId]?.messageId == id { replying[conversationId] = nil }
        case let .threads(kind, list): threadsChanged(kind, list)
        case let .notifyMenu(menu): notifyMenu = menu
        case let .scope(view): scope = view
        case let .unread(counts):
            unread = counts
            threadUnread = counts.threads
        case let .forum(view):
            if view.created == true { composingTopic = false }
            forum = view
        case let .threadHistory(t, root, list, hasMore, older):
            guard var open = thread, open.summary.threadId == t.threadId else { break }
            if older { open.replies.insert(contentsOf: list, at: 0) } else { (open.root, open.replies) = (root, list) }
            (open.loading, open.hasOlder, open.error) = (false, hasMore, nil)
            thread = open
        case let .threadError(text):
            if pendingRoot != nil {
                pendingRoot = nil
                onChatError(text)
            } else if thread?.loading == true {
                thread?.loading = false
                thread?.error = text
            } else if thread != nil {
                onChatError(text)
            }
        case let .messageReported(text):
            onChatError(text)
        case let .mlsReports(taken):
            mlsReports = taken
        case let .chatError(message?):
            onChatError(message)
        case let .dropped(_, _, gaveUp):
            lost(gaveUp: gaveUp)
        case .crashed:
            lost(gaveUp: true)
        case let .refused(message, _, false, voice) where status == .ready:
            dmWanted = nil
            refusals += 1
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
            let failed = (dms[conversationId] ?? []).filter { if case .failed = dmStates[$0.messageId] { true } else { false } }
            dms[conversationId] = list.map { Message(conversationId: conversationId, messageId: $0.id, senderId: $0.senderId, nickname: nil, text: $0.text, links: $0.links, createdAt: $0.createdAt, blocks: $0.blocks, files: $0.files, reactions: $0.reactions).replying($0.replyTo, $0.quote).marked(edited: $0.edited, draft: $0.draft, imported: $0.importedFrom) }
                + pending.map { Message(conversationId: conversationId, messageId: $0.id, senderId: me, nickname: nil, text: $0.text, links: $0.links, createdAt: $0.createdAt, blocks: $0.blocks).replying($0.replyTo, $0.quote) }
            for waiting in pending { dmStates[waiting.id] = .waiting }
            dms[conversationId, default: []] += failed.filter { f in !list.contains { $0.id == f.messageId } }
            dmLoaded.insert(conversationId)
        case let .dmMessage(conversationId, message):
            if dms[conversationId]?.contains(where: { $0.messageId == message.id }) != true {
                dms[conversationId, default: []].append(Message(conversationId: conversationId, messageId: message.id, senderId: message.senderId, nickname: nil, text: message.text, links: message.links, createdAt: message.createdAt, blocks: message.blocks, files: message.files).replying(message.replyTo, message.quote).marked(edited: nil, draft: message.draft, imported: message.importedFrom))
            }
            if let notice = message.notice, message.senderId != me {
                onNotice(Notice(channel: nil, sender: members.first { $0.id == message.senderId }?.name ?? "", text: notice.text, sound: notice.sound))
            }
        case let .dmSent(conversationId, id, text, createdAt, blocks, replyTo, quote, draft, links):
            dmStates[id] = nil
            if let i = dms[conversationId]?.firstIndex(where: { $0.messageId == id }) {
                dms[conversationId]?[i].draft = draft
                dms[conversationId]?[i].links = links
                dms[conversationId]?[i].blocks = blocks
            } else if let text {
                dms[conversationId, default: []].append(Message(conversationId: conversationId, messageId: id, senderId: me, nickname: nil, text: text, links: links, createdAt: createdAt, blocks: blocks).replying(replyTo, quote).marked(edited: nil, draft: draft))
            }
        case let .search(tab): searchAnswer = tab
        case let .typing(conversationId, label, threadId, threadLabel):
            typing = conversationId.flatMap { c in label.map { (c, $0) } }
            threadTyping = threadId.flatMap { t in threadLabel.map { (t, $0) } }
        case let .dmReactions(conversationId, id, reactions):
            if let i = dms[conversationId]?.firstIndex(where: { $0.messageId == id }) { dms[conversationId]?[i].reactions = reactions }
        case let .dmChange(conversationId, senderId, kind, id, text, blocks, quote, draft, links):
            guard let i = dms[conversationId]?.firstIndex(where: { $0.messageId == id && $0.senderId == (senderId ?? me) }) else { break }
            if kind == "delete" {
                dms[conversationId]?.remove(at: i)
                if editing[conversationId]?.messageId == id { editing[conversationId] = nil }
                if replying[conversationId]?.messageId == id { replying[conversationId] = nil }
            } else if kind == "edit", let text, let old = dms[conversationId]?[i] {
                dms[conversationId]?[i] = Message(conversationId: conversationId, messageId: id, senderId: old.senderId, nickname: nil, text: text, links: links, createdAt: old.createdAt, blocks: blocks, files: old.files, reactions: old.reactions)
                    .replying(old.replyTo, quote).marked(edited: true, draft: draft)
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
        case let .mlsReady(deviceId):
            mlsReady = true
            mlsDevice = deviceId
            onMlsReady()
        case let .dmDevices(list, message):
            (ownDevices, ownDevicesError) = (list, message)
        case let .dmDeviceRemoved(_, message):
            onChatError(message ?? "Device removed")
            listDevices()
        case .dmDevicesChanged:
            if ownDevices != nil { listDevices() }
        case let .dmNotice(conversationId, peer, text, actions):
            dmNotices[conversationId] = text.map { DmNotice(peer: peer, text: $0, actions: actions) }
        case let .dmTold(text):
            onChatError(text)
        case let .approveAsk(ask):
            onApproveAsk(ask)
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
            guard let dropped = call else { break }
            call = nil
            onCallEnded(dropped.channelId, message)
        case let .serverMute(muted, deafened):
            (serverMuted, serverDeafened) = (muted, deafened)
        case let .callIncoming(ring):
            ringing = ring
            onRing(ring)
        case let .callRinging(ring):
            calling = ring
        case let .callWithdrawn(conversationId, _, message):
            guard let conversationId else { break }
            if ringing?.conversationId == conversationId { ringing = nil }
            if calling?.conversationId == conversationId { calling = nil }
            onRingEnded(conversationId, message)
        case let .callError(message?):
            onChatError(message)
        case let .callMembers(conversationId, people):
            callMembers[conversationId] = people.isEmpty ? nil : people
            if let call, call.conversation, call.channelId == conversationId, people.contains(where: { $0.id != me }) { onCallConnected(conversationId) }
        case let .rights(r):
            rights = r
        case let .serverSettings(o):
            overview = o
        case let .invites(list):
            inviteList = list
        case let .bans(loaded, list):
            bans = (loaded, list)
        case let .memberActions(id, items, report):
            memberActions = (id, items, report)
        case let .moderationDone(message), let .reportUser(_, message):
            onChatError(message)
        case let .filesSent(conversationId, error):
            if let key = pendingDrafts.removeValue(forKey: conversationId), error == nil {
                UserDefaults.standard.removeObject(forKey: key)
            }
            filesSent[conversationId] = FilesSent(error: error)
        case let .discordDms(list, error):
            discord.busy = false
            discord.dms = list
            discord.error = error
        case let .discordPlan(messages, withFiles, error):
            discord.busy = false
            discord.error = error
            if error == nil { discord.plan = (messages, withFiles) }
        case let .discordProgress(_, progress):
            discord.progress = progress
        case let .discordDone(_, done):
            if let error = done.error {
                discord.error = error
                discord.started = false
                discord.progress = nil
            } else {
                discord.done = done
            }
        case let .dmImported(conversationId):
            try? session?.send(.dmHistory(conversationId: conversationId))
        case let .pictureSaved(error):
            pictureSaving = false
            if let error { onChatError(error) }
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

enum LinkRole { case newDevice, approver }

struct ContactPrefs: Codable, Equatable {
    var messages = "friends"
    var calls = "friends"
    var sentCalls: String { messages == "nobody" ? "nobody" : calls }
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
    var tourSeen: Bool { didSet { UserDefaults.standard.set(tourSeen, forKey: "gryt.onboardingTour") } }
    var ownerTourSeen: Bool { didSet { UserDefaults.standard.set(ownerTourSeen, forKey: "gryt.ownerTour") } }
    var touring: TourKind?
    var appearance: String { didSet { UserDefaults.standard.set(appearance, forKey: "gryt.appearance") } }
    let micCheck = MicCheck()
    var messageLayout: String { didSet { UserDefaults.standard.set(messageLayout, forKey: "gryt.messageLayout") } }
    var ownSide: String { didSet { UserDefaults.standard.set(ownSide, forKey: "gryt.ownSide") } }
    var trustedPictureHosts: [String] { didSet { UserDefaults.standard.set(trustedPictureHosts, forKey: "gryt.trustedPictureHosts") } }
    var authIssuer: String { didSet { UserDefaults.standard.set(authIssuer, forKey: "gryt.authIssuer") } }
    var authIdentity: String { didSet { UserDefaults.standard.set(authIdentity, forKey: "gryt.authIdentity") } }
    var playSounds: Bool { didSet { UserDefaults.standard.set(playSounds, forKey: "gryt.sounds") } }
    var pushToTalk: Bool {
        didSet {
            UserDefaults.standard.set(pushToTalk, forKey: "gryt.pushToTalk")
            connections.values.forEach { $0.pushToTalk = pushToTalk }
        }
    }
    var themeId: String? {
        didSet {
            UserDefaults.standard.set(themeId, forKey: "gryt.theme")
            try? you?.send(.theme(id: themeId))
        }
    }
    var themePresets: [ThemeCollection] = []
    var yourThemes: [ThemeCollection.Entry] = []
    var themeReading: ThemeReading?
    var importingTheme = false
    var themeEditor: ThemeEditor?
    var notify: NotifyPrefs?
    var themeName: String { (themePresets.flatMap(\.themes) + yourThemes).first { $0.id == (themeId ?? "preset:gryt") }?.name ?? "Gryt" }

    func loadThemePresets() {
        if themePresets.isEmpty { try? you?.send(.themePresets) }
    }

    func readTheme(_ input: String) { try? you?.send(.themeRead(input: input)) }

    func saveTheme(_ input: String, name: String) { try? you?.send(.themeSave(input: input, name: name)) }

    func deleteTheme(_ id: String) {
        if themeId == id { themeId = nil }
        try? you?.send(.themeDelete(id: id))
    }

    func openThemeEditor(_ appearance: String) { try? you?.send(.themeEditor(id: themeId, appearance: appearance)) }

    func editColour(_ row: ThemeEditor.Row, _ value: String, appearance: String) {
        try? you?.send(.themeEdit(id: themeId, appearance: appearance, kind: row.kind, key: row.key, value: value))
    }

    func copyThemeLink(_ link: String) {
        UIPasteboard.general.string = link
        show("Link copied", "It opens the theme in the generator.")
    }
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
    var settingsOpen = false
    var settingsPath: [AdminPage] = []
    var moderating: Moderating?
    var menuFor: JoinedServer?
    var toast: Toast?
    var approveAsks: [(host: String, ask: ApproveAsk)] = []
    var openChannels: [String: String] = [:] { didSet { lastChannels.merge(openChannels) { $1 } } }
    var lastChannels: [String: String] { didSet { UserDefaults.standard.set(lastChannels, forKey: "gryt.lastChannels") } }
    var openDm: DmTarget?
    var newMessageOpen = false
    var share: IncomingShare?
    var pushToken: String? { didSet { if let pushToken { registerPush(pushToken) } } }
    var pushAsks: [String] = []
    var background = false { didSet { connections.values.forEach { $0.setBackground(background) } } }
    var friendsTab = false
    var groupSettings: DmTarget?
    var card: CardOpen?
    var callOpen = false
    var foreground = true
    var nickname: String?
    var owl: UIImage?
    var contact: ContactPrefs { didSet { save(contact, "gryt.contactPrefs"); connections.values.forEach { $0.setContactPrefs(contact) } } }
    private(set) var you: GrytSession?
    var account: GrytAccount?
    private var accountKnown = false
    private var webSignIn: ASWebAuthenticationSession?
    private var youListener: Task<Void, Never>?
    var youPath: [YouPage] = []
    var words: [String]?
    private var revealing = false
    var restoreError: String?
    var restores = 0
    var scanning: String?
    var scanHint: String?
    var cameraBlocked = false
    var scannedWords: String?
    private var scanPending: String?
    private var scanRefused: String?
    private var linkCommitted = false
    private var scanTurn = 0
    private var approving = false
    var link: Pairing?
    var linkMatched = false
    var linkRole: LinkRole?
    var linkQr: UIImage?
    private var linkHosts: [String] = []
    private var pairing: GrytSession?
    private var pairingListener: Task<Void, Never>?
    let systemCalls = SystemCalls()
    private(set) var connections: [String: ServerConnection] = [:]

    init() {
        let defaults = UserDefaults.standard
        servers = (defaults.data(forKey: "gryt.servers")).flatMap { try? JSONDecoder().decode([JoinedServer].self, from: $0) } ?? []
        activeHost = defaults.string(forKey: "gryt.activeServer")
        welcomeSeen = defaults.bool(forKey: "gryt.welcome")
        tourSeen = defaults.bool(forKey: "gryt.onboardingTour")
        ownerTourSeen = defaults.bool(forKey: "gryt.ownerTour")
        appearance = defaults.string(forKey: "gryt.appearance") ?? "system"
        lastChannels = defaults.dictionary(forKey: "gryt.lastChannels") as? [String: String] ?? [:]
        pushToTalk = defaults.bool(forKey: "gryt.pushToTalk")
        playSounds = defaults.object(forKey: "gryt.sounds") as? Bool ?? true
        messageLayout = defaults.string(forKey: "gryt.messageLayout") ?? "bubbles"
        ownSide = defaults.string(forKey: "gryt.ownSide") ?? "right"
        trustedPictureHosts = defaults.stringArray(forKey: "gryt.trustedPictureHosts") ?? []
        authIssuer = defaults.string(forKey: "gryt.authIssuer") ?? ""
        authIdentity = defaults.string(forKey: "gryt.authIdentity") ?? ""
        themeId = defaults.string(forKey: "gryt.theme")
        contact = (defaults.data(forKey: "gryt.contactPrefs")).flatMap { try? JSONDecoder().decode(ContactPrefs.self, from: $0) } ?? ContactPrefs()
        switch defaults.string(forKey: "devOpen") {
        case "switcher": switcherOpen = true
        case "add": addServerOpen = true
        case let open?: tab = Tab(rawValue: open) ?? .server
        case nil: break
        }
        if activeHost == nil || !servers.contains(where: { $0.host == activeHost }) { activeHost = servers.first?.host }
        servers.forEach(connect)
        systemCalls.shell = self
        startYou()
    }

    private func startYou() {
        guard let session = try? GrytSession(storage: .app) else { return }
        you = session
        youListener = Task { [weak self] in
            for await event in session.events { self?.applyYou(event) }
        }
        if let dev = ProcessInfo.processInfo.environment["GRYT_DEV_NICKNAME"] { named(dev) } else { try? session.send(.profile) }
        try? session.send(.account)
        try? session.send(.notifyPrefs)
        try? session.send(.theme(id: themeId))
        try? session.send(.themePresets)
    }

    private func applyYou(_ event: Event) {
        switch event {
        case let .profile(name): named(name)
        case let .account(signedIn, email, error):
            let changed = accountKnown && signedIn != (account != nil)
            account = signedIn ? GrytAccount(email: email) : nil
            accountKnown = true
            if let error { show(error) }
            if changed { connections.values.forEach { $0.reconnect() } }
        case let .accountSignIn(url): openSignIn(url)
        case let .theme(id, _, _, error?) where id == themeId:
            show(error)
            themeId = nil
        case let .theme(id, dark, light, nil) where id == themeId: Palette.shared.apply(dark: dark, light: light)
        case let .themePresets(list, yours):
            themePresets = list
            yourThemes = yours
        case let .themeRead(name, swatches, error): themeReading = ThemeReading(name: name, swatches: swatches, error: error)
        case let .notifyPrefs(prefs): notify = prefs
        case let .micLevel(db, _): micCheck.push(db)
        case let .themeEditor(editor, edited):
            themeEditor = editor
            guard edited else { break }
            if let id = editor.id, id != themeId { themeId = id } else { try? you?.send(.theme(id: themeId)) }
            try? you?.send(.themePresets)
        case let .themeSaved(_, error?): show(error)
        case let .themeSaved(id?, nil):
            importingTheme = false
            themeReading = nil
            themeId = id
            try? you?.send(.themePresets)
        case let .art("owl", key, png?) where key == owlName: owl = UIImage(data: png)
        case let .seedWords(list) where revealing:
            revealing = false
            words = list.split(separator: " ").map(String.init)
        case let .seedRestored(ok, message):
            restoreError = ok ? nil : message
            connections.values.forEach { $0.reconnect() }
            if ok {
                restores += 1
                show("Restored", "Gryt is joining your servers with it now.")
            }
        case let .scanned(want, ok, text):
            guard let pending = scanPending, want == scanning else { return }
            scanPending = nil
            guard ok else { scanRefused = pending; scanHint = text; return }
            scanning = nil
            scanHint = nil
            if want == "words" { scannedWords = pending } else { try? openPairing(.approver)?.send(.approveStart(relay: relay, qr: pending)) }
        case let .error(message): show(message)
        default: break
        }
    }

    func signIn(register: Bool = false) {
        let env = ProcessInfo.processInfo.environment
        try? you?.send(.accountSignIn(device: UIDevice.current.name, platform: "ios", register: register, issuer: env["GRYT_DEV_ISSUER"] ?? authIssuer, identityService: env["GRYT_DEV_IDENTITY_SERVICE"] ?? authIdentity))
    }

    func setAuthServer(_ issuer: String, _ identity: String) {
        (authIssuer, authIdentity) = (issuer, identity)
        if account != nil { signOut() }
    }

    func signOut() {
        try? you?.send(.accountSignOut)
    }

    private func openSignIn(_ url: URL) {
        let web = ASWebAuthenticationSession(url: url, callbackURLScheme: "gryt") { [weak self] callback, _ in
            Task { @MainActor in
                self?.webSignIn = nil
                if let callback { try? self?.you?.send(.accountCallback(url: callback.absoluteString)) }
            }
        }
        web.presentationContextProvider = SignInAnchor.shared
        webSignIn = web
        web.start()
    }

    func revealWords() {
        revealing = true
        try? you?.send(.seedWords)
    }

    func hideWords() {
        revealing = false
        words = nil
    }

    func restore(_ entry: String) {
        if inCall != nil { return show("Leave the call first", "Restoring reconnects to every server.") }
        guard let you else { return show("Gryt couldn’t open your identity on this phone.") }
        connections.values.forEach { $0.stop() }
        do { try you.send(.seedRestore(words: entry, hosts: servers.map(\.host))) } catch {
            connections.values.forEach { $0.reconnect() }
            show("Gryt couldn’t restore from those words.")
        }
    }

    func startScan(_ want: String) {
        scanTurn += 1
        #if DEBUG
        if let fake = ProcessInfo.processInfo.environment["GRYT_TEST_SCAN"] {
            (scanning, scanHint) = (want, nil)
            return scanned(fake)
        }
        #endif
        let turn = scanTurn
        Camera.ask { [weak self] allowed in
            guard let self, turn == scanTurn else { return }
            switch allowed {
            case .yes: (scanning, scanHint, scanPending, scanRefused, cameraBlocked) = (want, nil, nil, nil, false)
            case .no:
                (scanning, cameraBlocked) = (want, true)
                show("Gryt can’t use the camera", "Allow it for Gryt in Settings, or type it instead.")
            case .noCamera: show("This phone has no camera Gryt can use", "Type it instead.")
            }
        }
    }

    func scanned(_ text: String) {
        guard let want = scanning, scanPending == nil, text != scanRefused else { return }
        guard let you else {
            stopScan()
            return show("Gryt couldn’t read that code.")
        }
        scanPending = text
        try? you.send(.scan(text: text, want: want))
    }

    func stopScan() {
        scanTurn += 1
        (scanning, scanHint, scanPending, scanRefused) = (nil, nil, nil, nil)
    }

    private var relay: String {
        #if DEBUG
        if let dev = ProcessInfo.processInfo.environment["GRYT_DEV_RELAY"] { return dev }
        #endif
        return "https://id.gryt.chat"
    }

    private func openPairing(_ role: LinkRole) -> GrytSession? {
        if pairing != nil, linkCommitted, !["done", "ended"].contains(link?.phase ?? "") {
            show("Linking is still finishing", "Try again once it’s done.")
            return nil
        }
        cancelPairing()
        guard let session = try? GrytSession(storage: .app) else { show("Gryt couldn’t start linking."); return nil }
        (pairing, linkRole, link, linkQr, linkCommitted, approving) = (session, role, nil, nil, false, false)
        pairingListener = Task { [weak self] in
            for await event in session.events { self?.applyPairing(event) }
        }
        return session
    }

    func linkThisDevice(anyway: Bool = false) {
        try? openPairing(.newDevice)?.send(.linkStart(relay: relay, name: UIDevice.current.name, app: "Gryt", platform: "ios", hosts: servers.map(\.host), anyway: anyway))
    }

    func approveDevice(code: String) {
        let code = code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !code.isEmpty else { return show("Type the code from the other device first") }
        try? openPairing(.approver)?.send(.approveStart(relay: relay, code: code))
    }

    func answerMatch(_ match: Bool) {
        guard link?.phase == "confirming", !approving else { return }
        guard match else { try? pairing?.send(.approveStop(reason: "mismatch")); return }
        approving = true
        let session = pairing
        OwnerCheck.ask("Link \(link?.device?.name ?? "this device")") { [weak self] ok in
            guard let self, session === pairing, link?.phase == "confirming" else { return }
            approving = false
            guard ok else { return show("Not linked yet", "Unlock to approve it, or tap They don't match.") }
            linkCommitted = true
            let servers = servers.map { ApprovedServer(host: $0.host, name: $0.name, secure: $0.secure, nickname: connections[$0.host]?.mine?.name) }
            try? pairing?.send(.approve(servers: servers, name: UIDevice.current.name))
        }
    }

    func linkMatch() {
        guard link?.phase == "comparing", linkRole == .newDevice else { return }
        try? pairing?.send(.linkMatch)
        linkMatched = true
    }

    func mismatch() {
        guard link?.phase == "comparing" else { return }
        try? pairing?.send(.linkStop(reason: "mismatch"))
    }

    func leaveLink() {
        if !linkCommitted || ["done", "ended"].contains(link?.phase ?? "") { cancelPairing() }
    }

    func cancelPairing() {
        if let ended = link?.phase, ["done", "ended"].contains(ended) {} else {
            try? pairing?.send(linkRole == .approver ? .approveStop(reason: "cancelled") : .linkStop(reason: "cancelled"))
        }
        pairingListener?.cancel()
        pairing?.stop()
        (pairing, linkRole, link, linkQr, linkHosts) = (nil, nil, nil, nil, [])
    }

    private func applyPairing(_ event: Event) {
        switch event {
        case let .link(state), let .approve(state):
            link = state
            if state.phase == "comparing" { linkMatched = false }
            if state.phase == "showing", let qr = state.qr { try? pairing?.send(.qr(text: qr, px: 512)) }
            if state.phase == "joining" { sendReady(force: false) }
            if state.phase == "browser", let url = state.url.flatMap(URL.init(string:)) { UIApplication.shared.open(url) }
            if state.phase == "joining" {
                Task { [weak self] in
                    try? await Task.sleep(for: .seconds(30))
                    self?.sendReady(force: true)
                }
            }
        case let .art("qr", _, png?): linkQr = UIImage(data: png)
        case .linkCommitting: linkCommitted = true
        case let .linkCommit(linked):
            linkCommitted = true
            linkHosts = linked.map(\.host)
            try? you?.send(.account)
            try? you?.send(.profile)
            connections.values.forEach { $0.reconnect() }
            for s in linked where !servers.contains(where: { $0.host == s.host }) {
                let server = JoinedServer(host: s.host, name: s.name, secure: s.scheme.map { $0 != "http" })
                servers.append(server)
                connect(server)
            }
            if activeHost == nil { activeHost = servers.first?.host }
            try? pairing?.send(.linkCommitted(ok: true))
        case .linkHistory: try? pairing?.send(.linkHistoryKept(ok: true))
        case let .error(message): show(message)
        default: break
        }
    }

    private func sendReady(force: Bool) {
        guard link?.phase == "joining", !linkHosts.isEmpty else { return }
        let devices = linkHosts.compactMap { host in connections[host]?.mlsDevice.map { LinkedDevice(host: host, deviceId: $0) } }
        guard force || devices.count == linkHosts.count else { return }
        linkHosts = []
        try? pairing?.send(.linkReady(devices: devices))
    }

    private func named(_ name: String) {
        nickname = name
        drawOwl()
    }

    var shownName: String? { connection?.mine?.name ?? nickname }
    var picture: URL? { connection?.mine?.picture.flatMap(URL.init(string:)) }
    private var owlName: String?

    func drawOwl() {
        guard let name = shownName, name != owlName else { return }
        owlName = name
        try? you?.send(.owl(nickname: name, px: 192))
    }

    func setPicture(_ data: Data) {
        guard let connection else { return }
        let (bytes, mime) = Self.uploadable(data)
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        guard let bytes, (try? bytes.write(to: file)) != nil else { return show("Couldn't read that picture") }
        connection.setPicture(path: file.path, mime: mime)
    }

    static func uploadable(_ data: Data) -> (Data?, String) {
        let head = [UInt8](data.prefix(12))
        if head.starts(with: [0xFF, 0xD8]) { return (data, "image/jpeg") }
        if head.starts(with: [0x89, 0x50, 0x4E, 0x47]) { return (data, "image/png") }
        if head.starts(with: Array("GIF8".utf8)) { return (data, "image/gif") }
        if head.count == 12, head[8...].elementsEqual("WEBP".utf8) { return (data, "image/webp") }
        return (UIImage(data: data)?.jpegData(compressionQuality: 0.9), "image/jpeg")
    }

    func setNickname(_ typed: String) {
        let name = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty, name != shownName else { return }
        if let connection { connection.setNickname(name) } else { try? you?.send(.setNickname(name)) }
    }

    var server: JoinedServer? { servers.first { $0.host == activeHost } }
    var connection: ServerConnection? { activeHost.flatMap { connections[$0] } }

    func show(_ title: String, _ detail: String? = nil) {
        toast = Toast(title: title, detail: detail)
    }

    func answerApprove(_ approve: Bool) {
        guard !approveAsks.isEmpty else { return }
        let asking = approveAsks.removeFirst()
        if approve {
            tab = .you
            youPath = [.linkOther]
        } else {
            connections[asking.host]?.approveDeny(asking.ask.askId)
            show(asking.ask.notMeTitle, asking.ask.notMeBody)
        }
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
        var secure: Bool?
        for (scheme, isSecure) in [("https://", true), ("http://", false), ("wss://", true), ("ws://", false)] where host.lowercased().hasPrefix(scheme) {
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
    var lastChannel: String? { activeHost.flatMap { lastChannels[$0] } }

    var inCall: ServerConnection? { connections.values.first { $0.call != nil } }

    func startCall(_ connection: ServerConnection, _ conversation: Conversation) {
        if connection.calling?.conversationId == conversation.id { return leaveCall() }
        callOpen = true
        guard connection.call?.channelId != conversation.id else { return }
        withMic { [self] in
            let was = inCall?.call
            inCall?.leaveVoice()
            connection.ring(conversation.id)
            connection.joinVoice(conversation.id, name: conversation.title, conversation: true, muted: was?.muted ?? false, deafened: was?.deafened ?? false, waitForAudio: true)
            systemCalls.startOutgoing(host: connection.server.host, conversationId: conversation.id, title: conversation.title) { connection.startAudio(system: false) }
        }
    }

    func answer(host: String, conversationId: String) {
        guard connections[host] != nil else { return }
        callOpen = true
        if systemCalls.answer(host: host, conversationId: conversationId) { return }
        withMic { [self] in join(host: host, conversationId: conversationId, waitForAudio: false) }
    }

    func answered(host: String, conversationId: String) {
        callOpen = true
        join(host: host, conversationId: conversationId, waitForAudio: true)
    }

    func callAudioReady(host: String, conversationId: String) {
        guard let connection = connections[host], connection.call?.channelId == conversationId else { return }
        connection.startAudio(system: true)
    }

    private func join(host: String, conversationId: String, waitForAudio: Bool) {
        guard let connection = connections[host], connection.call?.channelId != conversationId else { return }
        inCall?.leaveVoice()
        connection.answer(conversationId, name: connection.title(of: conversationId, or: connection.ringing?.from.nickname ?? "Call"), waitForAudio: waitForAudio)
    }

    func hangUp(host: String, conversationId: String, ringing: Bool) {
        guard let connection = connections[host] else { return }
        if ringing { return connection.decline(conversationId) }
        if connection.call?.channelId == conversationId { leaveCall() }
    }

    func setMuted(host: String, conversationId: String, muted: Bool) {
        guard let connection = connections[host], let call = connection.call, call.channelId == conversationId, call.muted != muted else { return }
        connection.setVoice(muted: muted, deafened: call.deafened)
    }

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

    func micTest(_ on: Bool) {
        micCheck.reset(running: on)
        guard on else {
            try? you?.send(.micTest(false))
            return
        }
        Task {
            let dev = ProcessInfo.processInfo.environment["GRYT_DEV_MIC"]
            let allowed = dev != nil ? true : await AVAudioApplication.requestRecordPermission()
            guard micCheck.running else { return }
            if allowed { try? you?.send(.micTest(true, mic: dev)) } else { micCheck.blocked = true }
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
        if let c = inCall, let id = c.call?.channelId { systemCalls.ended(host: c.server.host, conversationId: id, reason: .remoteEnded) }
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

    func goToChannel(host: String, id: String) {
        guard connections[host] != nil else { return }
        (activeHost, tab, switcherOpen) = (host, .server, false)
        openChannels[host] = id
    }

    func pick(_ server: JoinedServer) {
        if server.host != activeHost { openChannels[server.host] = lastChannels[server.host] }
        activeHost = server.host
        tab = .server
        switcherOpen = false
    }

    func leave(_ host: String) {
        connections.removeValue(forKey: host)?.stop()
        servers.removeAll { $0.host == host }
        if activeHost == host { activeHost = servers.first?.host }
    }

    func copyAddress(_ host: String) {
        UIPasteboard.general.string = host
    }

    private func connect(_ server: JoinedServer) {
        let connection = ServerConnection(server: server)
        connection.pushToTalk = pushToTalk
        connection.onName = { [weak self] name in
            guard let self, let i = servers.firstIndex(where: { $0.host == server.host }), servers[i].name != name else { return }
            servers[i].name = name
        }
        connection.onChatError = { [weak self] in self?.show($0) }
        connection.onApproveAsk = { [weak self] in self?.approveAsks.append((server.host, $0)) }
        connection.onMlsReady = { [weak self] in
            self?.sendReady(force: false)
            self?.pushReady(connection)
        }
        connection.onChannels = { [weak self] in self?.pushReady(connection) }
        connection.onSound = { [weak self] name in
            // The leave and failure sounds wait until the call has let go of the audio.
            if self?.playSounds == true { Sounds.play(name, after: ["disconnect", "voice-failed"].contains(name) ? 0.4 : 0) }
        }
        connection.onNotice = { [weak self] notice in
            guard let self, foreground, activeHost != server.host else { return }
            if playSounds { Sounds.play("message-\(notice.sound)") }
            show(notice.channel.map { "\(server.name) · #\($0)" } ?? server.name, notice.sender.isEmpty ? notice.text : "\(notice.sender): \(notice.text)")
        }
        connection.onReady = { [weak self] in
            guard let self else { return }
            connection.setBackground(background)
            pushReady(connection)
        }
        connection.onRing = { [weak self] ring in
            guard let self, !self.foreground else { return }
            systemCalls.reportIncoming(host: server.host, conversationId: ring.conversationId, title: connection.title(of: ring.conversationId, or: ring.from.nickname ?? "Gryt"), expiresAt: Date(timeIntervalSince1970: ring.expiresAt / 1000))
        }
        connection.onCallConnected = { [weak self] id in self?.systemCalls.connected(host: server.host, conversationId: id) }
        connection.onRingEnded = { [weak self] id, message in
            guard let self else { return }
            if connection.call?.channelId != id { systemCalls.ended(host: server.host, conversationId: id, reason: .remoteEnded) }
            if let message { show(message) }
        }
        connection.onMuted = { [weak self] id, muted in self?.systemCalls.setMuted(host: server.host, conversationId: id, muted: muted) }
        connection.onCallEnded = { [weak self] id, message in
            self?.systemCalls.ended(host: server.host, conversationId: id, reason: message == nil ? .remoteEnded : .failed)
            self?.callOpen = false
            if let message { self?.show(message) }
        }
        connection.onOpenDm = { [weak self] id in
            self?.openDm = DmTarget(host: server.host, id: id)
            self?.tab = .messages
        }
        connections[server.host] = connection
        connection.contact = contact
        connection.start()
    }

    private func save<T: Encodable>(_ value: T, _ key: String) {
        UserDefaults.standard.set(try? JSONEncoder().encode(value), forKey: key)
    }
}

struct ThemeReading: Equatable {
    let name: String?
    let swatches: [String?]
    let error: String?
}

struct FilesSent: Equatable {
    let id = UUID()
    let error: String?
}
