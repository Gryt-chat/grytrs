import AuthenticationServices
import AVFAudio
import Foundation
import Gryt
import Network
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
    var look: ServerLook?
    var id: String { host }
}

struct DmFiles: Equatable {
    let id: String
    let text: String
    let replyTo: String?
    let files: [OutgoingFile]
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
    var screen = ScreenShare.off
}

enum ScreenShare { case off, asked, live }

private let unreachable = msg("It might be down, or this network can’t see it. Gryt keeps trying in the background.")

@MainActor @Observable
final class ServerConnection {
    let server: JoinedServer
    var status = ConnectionStatus.connecting
    var online = false
    var channels: [Channel] = []
    var kinds: [ChannelKind] = []
    var sidebar: [SidebarRow] = []
    var posters: [String: ChannelPoster] = [:]
    var members: [Member] = [] { didSet { people = Dictionary(members.map { ($0.id, $0) }) { a, _ in a } } }
    private(set) var people: [String: Member] = [:]
    var messages: [String: [Message]] = [:]
    var loaded: Set<String> = []
    var pins: [String: [Message]] = [:]
    var me: String?
    var pictureSaving = false
    var pendingDrafts: [String: String] = [:]
    var filesSent: [String: FilesSent] = [:]
    var linkCards: [String: LinkCard?] = [:]
    @ObservationIgnored var invite: String?
    var cards: [String: MemberCardArt] = [:]
    var mine: Member? { me.flatMap { people[$0] } }
    func emojiPicture(_ src: String) -> URL? {
        src.count > 2 && src.hasPrefix(":") && src.hasSuffix(":") ? customEmojis[String(src.dropFirst().dropLast())] : nil
    }

    // Somebody who left the server is still in their conversations.
    func picture(of id: String?) -> URL? {
        guard let id else { return nil }
        return (people[id]?.picture ?? met[id]).flatMap(URL.init(string:))
    }
    var conversations: [Conversation] = [] {
        didSet { met = Dictionary(conversations.flatMap { c in ([c.other].compactMap { $0 } + c.members).compactMap { p in p.picture.map { (p.id, $0) } } }) { a, _ in a } }
    }
    private var met: [String: String] = [:]
    // Nil until the server says, and a server too old to remember never does.
    var ownerTourSeen: Bool?
    var dmHits: (query: String, hits: [DmHit]) = ("", [])
    @ObservationIgnored var onInbox: (Inbox) -> Void = { _ in }
    var dms: [String: [Message]] = [:]
    private var opened: [String: String] = [:]
    @ObservationIgnored private var opening: Set<String> = []
    var dmLoaded: Set<String> = []
    var dmOlder: Set<String> = []
    var dmParents: [String: [Message]] = [:]
    var dmImporters: [String: Set<String>] = [:]
    var dmPictures: [String: [MessageFile]] = [:]
    @ObservationIgnored private var dmAsking: Set<String> = []
    var discord = DiscordImport()
    var threads: [String: ThreadSummary] = [:]
    var thread: OpenThread? {
        didSet { if thread == nil, oldValue != nil { ask(.threadClose) } }
    }
    var chain: ReplyChain?
    var threadUnread: [String: Int] = [:]
    var unread = Unread()
    var notifyMenu: NotifyMenu?
    var scope: ScopeView?
    var scopeChannel: Channel?
    @ObservationIgnored var pendingRoot: String?
    var forum: ForumView?
    var readme: ReadmeView?
    var readmeEdit: ReadmeEdit?
    var readmePage: String?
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
    @ObservationIgnored private(set) var searched = ""
    var hasOlder: Set<String> = []
    var detached: Set<String> = []
    var newBelow: [String: Int] = [:]
    var openedAt: OpenAt?
    var notifyFromChannel = false
    var dmModes: [String: DmMode] = [:]
    var dmFiles: [String: DmFiles] = [:]
    var cameraWanted = false
    var dmNotices: [String: DmNotice] = [:]
    var dmCodes: [String: DmCodes] = [:]
    var reachable: Set<String>?
    var mlsReady = false
    var mlsError: String?
    var needsLink = false
    var mlsLine: String? {
        if mlsReady { return nil }
        return needsLink ? tr("This phone doesn't have your message key yet. Link it from a device you already use.") : mlsError
    }
    var friends: [Person] = []
    var blocked: [Person] = []
    // What a blocked person writes in a shared chat stays out of sight, as on desktop.
    func unblocked(_ list: [Message]) -> [Message] { blocked.isEmpty ? list : list.filter { m in !blocked.contains { $0.id == m.senderId } } }
    var unconfirmed: [Person] = []
    var incoming: [Person] = []
    var outgoing: [Person] = []
    var hideMuted = false
    var messageRequests: [MessageRequest] = []
    var held: HeldSend?
    var privateDrafts: [String: String] = [:]
    var returned: [String: String] = [:]
    var replying: [String: Message] = [:]
    var editing: [String: Message] = [:]
    var shared: [String: IncomingShare] = [:]
    var voiceSeats: [String: [Seat]] = [:]
    var call: VoiceCall? {
        didSet {
            if call?.camera != true { cameraSender?.stop(); cameraSender = nil }
            if call == nil || call?.screen == .off { screenSender?.stop(); screenSender = nil }
        }
    }
    private var cameraSender: CameraSender?
    private var screenSender: ScreenSender?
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
    var onThemeWorn: (String?) -> Void = { _ in }
    var onApproveAsk: (ApproveAsk) -> Void = { _ in }
    var onOpenDm: (String) -> Void = { _ in }
    var onLook: (ServerLook) -> Void = { _ in }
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
    var settingsPages: [String: SettingsForm] = [:]
    // The page whose own button did its job, so it closes.
    var settingsDone: String?
    // A sheet the core wants opened, now that it has something in it.
    var settingsNext: String?
    var inviteList: InviteList?
    var refusals = 0
    var bans: (loaded: Bool, bans: [Ban])?
    var volumes: [String: Int] = [:]
    var memberActions: (id: String, items: [MemberAction], report: Bool)?
    var onReady: () -> Void = {}
    var onBackupUnreachable: () -> Void = {}
    private var session: GrytSession?
    private var listener: Task<Void, Never>?

    init(server: JoinedServer) {
        self.server = server
    }

    func start() {
        guard let session = try? GrytSession(storage: .app) else {
            status = .error(code: nil, message: tr("Gryt couldn’t start a connection."))
            return
        }
        self.session = session
        dmNotices = [:]
        session.onVideo { VideoFeed.shared.frame(user: $0, track: $1, codec: $2, data: $3) }
        let env = ProcessInfo.processInfo.environment
        try? session.send(.connect(host: server.host, secure: server.secure, nickname: env["GRYT_DEV_NICKNAME"], secret: env["GRYT_DEV_SEED"], invite: invite))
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

    private func connected() {
        call?.phase = .connected
        if cameraWanted {
            cameraWanted = false
            setCamera(on: true) { [weak self] in self?.onChatError($0) }
        }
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

    // The others hear of it at the first frame: the system's sheet can still be cancelled.
    func shareScreen(failed: @escaping (String) -> Void) {
        guard call?.screen == .off, let session, let me else { return }
        let sender = ScreenSender(session: session, me: me)
        call?.screen = .asked
        screenSender = sender
        sender.start(live: { [weak self] in
            guard let self, self.screenSender === sender else { return }
            self.call?.screen = .live
            try? session.send(.screen(on: true))
        }, ended: { [weak self] problem in
            if let self, self.screenSender === sender { self.stopScreen() }
            if let problem { failed(problem) }
        })
    }

    func stopScreen() {
        if call?.screen == .live { try? session?.send(.screen(on: false)) }
        call?.screen = .off
    }

    func open(_ channelId: String) {
        if openChannel != channelId { (thread, chain) = (nil, nil) }
        openChannel = channelId
        try? session?.send(.join(conversationId: channelId))
        fetchPins(channelId)
    }

    func markRead(_ conversationId: String? = nil) {
        try? session?.send(.markRead(conversationId: conversationId))
    }

    func close(_ channelId: String) {
        if openChannel == channelId { openChannel = nil }
        if chain?.conversationId == channelId { chain = nil }
        try? session?.send(.channelClose(conversationId: channelId))
    }

    @ObservationIgnored var cardsAsked: Set<String> = []
    func preview(_ url: String, in conversationId: String, hosts: [String], theme: String?, open: Bool = false) {
        try? session?.send(.linkPreview(url: url, conversationId: conversationId, hosts: hosts, theme: theme, open: open))
    }

    // A sealed picture or video opens into the cache the first time it's drawn, and draws from there.
    func opened(_ files: [MessageFile]?) -> [MessageFile]? {
        files?.map { f in
            guard f.sealed == true, ["image", "video", "voice"].contains(f.state) else { return f }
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
        if threadId == nil { toPresent(channelId) }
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
        refreshDm(conversation.id)
        if let peer = conversation.other?.id { try? session?.send(.dmMode(conversationId: conversation.id, peer: peer)) }
    }

    // What's shown already stays, and anything newer comes with it.
    func refreshDm(_ id: String, through: String? = nil) {
        try? session?.send(.dmHistory(conversationId: id, from: dms[id]?.first?.messageId, through: through))
    }

    func olderDm(_ id: String) {
        guard dmOlder.contains(id), dmAsking.insert(id).inserted else { return }
        try? session?.send(.dmHistory(conversationId: id, from: dms[id]?.first?.messageId, older: true))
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

    func sendFiles(_ text: String, _ files: [OutgoingFile], to conversation: Conversation, replyTo: String?) {
        let id = UUID().uuidString.lowercased()
        dmFiles[conversation.id] = DmFiles(id: id, text: text, replyTo: replyTo, files: files)
        ask(conversation.kind == "group" ? .groupSend(conversationId: conversation.id, id: id, text: text, plaintextOk: false, replyTo: replyTo, files: files) : .dmSend(conversationId: conversation.id, id: id, text: text, replyTo: replyTo, files: files))
    }

    // The composer keeps the files until the message is out, so a failure can be tried again.
    private func dmFilesDone(_ conversationId: String, id: String? = nil, error: String?) -> Bool {
        guard let sent = dmFiles[conversationId], id == nil || sent.id == id else { return false }
        dmFiles[conversationId] = nil
        if error == nil { sent.files.forEach { try? FileManager.default.removeItem(atPath: $0.path) } }
        filesSent[conversationId] = FilesSent(error: error)
        return true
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

    // Deleted, so no message box can edit or answer it.
    private func forget(_ id: String) {
        editing = editing.filter { $0.value.messageId != id }
        replying = replying.filter { $0.value.messageId != id }
    }

    func retrySend(_ m: Message) {
        discardSend(m.messageId, in: m.conversationId)
        if dms[m.conversationId] == nil { sendGroup(m.text, to: m.conversationId, replyTo: m.replyTo) } else { sendDm(m.text, to: m.conversationId, replyTo: m.replyTo) }
    }

    private func echo(_ id: String, _ conversationId: String, _ text: String, _ replyTo: String?) -> Message {
        var m = Message(conversationId: conversationId, messageId: id, senderId: me, nickname: nil, text: text, createdAt: Date.now.formatted(.iso8601))
        (m.replyTo, m.quote) = (replyTo, text.split(whereSeparator: \.isWhitespace).joined(separator: " "))
        return m
    }

    func sendHeld(_ unencrypted: Bool) {
        guard let h = held else { return }
        held = nil
        if let sent = dmFiles[h.conversationId], sent.id == h.id {
            if unencrypted { return ask(.groupSend(conversationId: h.conversationId, id: h.id, text: sent.text, plaintextOk: true, replyTo: sent.replyTo, files: sent.files)) }
            _ = dmFilesDone(h.conversationId, id: h.id, error: tr("Not sent."))
            return
        }
        if unencrypted {
            let replyTo = messages[h.conversationId]?.first { $0.messageId == h.id }?.replyTo
            try? session?.send(.groupSend(conversationId: h.conversationId, id: h.id, text: h.text, plaintextOk: true, replyTo: replyTo))
        } else {
            messages[h.conversationId]?.removeAll { $0.messageId == h.id }
            (dmStates[h.id], returned[chain?.key ?? h.conversationId]) = (nil, h.text)
            echoes.remove(h.id)
        }
    }

    func friend(_ action: String, _ serverUserId: String) {
        try? session?.send(.friend(action: action, serverUserId: serverUserId))
    }

    func confirmFriend(_ serverUserId: String) {
        try? session?.send(.friendConfirm(serverUserId: serverUserId))
    }

    // Accepting opens the chat once the server hands it over.
    func answer(_ request: MessageRequest, accept: Bool) {
        if accept { dmWanted = request.id }
        try? session?.send(.messageRequest(conversationId: request.id, accept: accept))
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
        if gaveUp { callFailed(tr("Lost the connection to the server.")) } else if call?.phase == .connected { call?.phase = .connecting }
        if gaveUp, let r = ringing {
            ringing = nil
            onRingEnded(r.conversationId, nil)
        }
        if status != .ready || gaveUp { status = .error(code: nil, message: tr(unreachable)) }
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

    func findDms(_ query: String) {
        if query.isEmpty { dmHits = ("", []) } else { try? session?.send(.dmFind(query: query)) }
    }

    // Only the newest search is answered, so an answer always belongs to `searched`.
    func search(_ query: String, in channel: String? = nil) {
        (searchAnswer, searched) = (nil, query)
        if !query.isEmpty { try? session?.send(.search(query: query, conversationId: channel)) }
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
        (mlsError, needsLink) = (nil, false)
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
        case let .fileLink(url, fresh): ServerFiles.shared.answer(url, fresh.flatMap(URL.init(string:)))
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
        case let .channels(list, may, roles, kinds):
            self.kinds = kinds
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
            forget(id)
        case let .threads(kind, list): threadsChanged(kind, list)
        case let .notifyMenu(menu): notifyMenu = menu
        case let .scope(view): scope = view
        case let .unread(counts):
            unread = counts
            threadUnread = counts.threads
        case let .forum(view):
            if view.created == true { composingTopic = false }
            forum = view
        case let .readme(view): readme = view
        case let .readmeNews(news): readmeNews(news)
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
        case let .themeWorn(error): onThemeWorn(error)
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
            if let wanted = dmWanted, let match = list.first(where: { $0.id == wanted || $0.kind != "group" && $0.other?.id == wanted }) {
                dmWanted = nil
                onOpenDm(match.id)
            }
        case let .dmFound(query, hits): dmHits = (query, hits)
        case let .notices(inbox): onInbox(inbox)
        case let .ownerTour(seen): ownerTourSeen = seen
        case let .dmPictures(conversationId, files): dmPictures[conversationId] = files
        case let .dmHistory(conversationId, page):
            let (list, pending) = (page.messages, page.pending)
            let row = { (m: DirectMessage) in Message(conversationId: conversationId, messageId: m.id, senderId: m.senderId, nickname: nil, text: m.text, links: m.links, createdAt: m.createdAt, blocks: m.blocks, files: m.files, reactions: m.reactions).replying(m.replyTo, m.quote).marked(edited: m.edited, draft: m.draft, imported: m.importedFrom).shared(by: m.sharedBy) }
            dmAsking.remove(conversationId)
            if page.hasOlder { dmOlder.insert(conversationId) } else { dmOlder.remove(conversationId) }
            dmParents[conversationId] = page.parents.map(row)
            dmImporters[conversationId] = Set(page.importers)
            let failed = (dms[conversationId] ?? []).filter { if case .failed = dmStates[$0.messageId] { true } else { false } }
            dms[conversationId] = list.map(row)
                + pending.map { Message(conversationId: conversationId, messageId: $0.id, senderId: me, nickname: nil, text: $0.text, links: $0.links, createdAt: $0.createdAt, blocks: $0.blocks).replying($0.replyTo, $0.quote) }
            for waiting in pending { dmStates[waiting.id] = .waiting }
            dms[conversationId, default: []] += failed.filter { f in !list.contains { $0.id == f.messageId } }
            dmLoaded.insert(conversationId)
        case let .dmMessage(conversationId, message):
            if dms[conversationId]?.contains(where: { $0.messageId == message.id }) != true {
                dms[conversationId, default: []].append(Message(conversationId: conversationId, messageId: message.id, senderId: message.senderId, nickname: nil, text: message.text, links: message.links, createdAt: message.createdAt, blocks: message.blocks, files: message.files).replying(message.replyTo, message.quote).marked(edited: nil, draft: message.draft, imported: message.importedFrom).shared(by: message.sharedBy))
            }
            if let notice = message.notice, message.senderId != me {
                onNotice(Notice(channel: nil, sender: people[message.senderId]?.name ?? "", text: notice.text, sound: notice.sound))
            }
        case let .dmSent(conversationId, id, text, createdAt, blocks, replyTo, quote, draft, links):
            dmStates[id] = nil
            if dmFilesDone(conversationId, id: id, error: nil) { refreshDm(conversationId) }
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
                forget(id)
            } else if kind == "edit", let text, let old = dms[conversationId]?[i] {
                dms[conversationId]?[i] = Message(conversationId: conversationId, messageId: id, senderId: old.senderId, nickname: nil, text: text, links: links, createdAt: old.createdAt, blocks: blocks, files: old.files, reactions: old.reactions)
                    .replying(old.replyTo, quote).marked(edited: true, draft: draft)
            }
        case let .dmWaiting(_, id):
            dmStates[id] = .waiting
        case let .dmFailed(conversationId, id, error):
            if dmFilesDone(conversationId, id: id, error: sendFailure(error)) { break }
            dmStates[id] = .failed(error)
            echoes.remove(id)
        case let .groupSent(conversationId, id):
            dmStates[id] = nil
            _ = dmFilesDone(conversationId, id: id, error: nil)
        case let .groupPlaintext(conversationId, id, blocked):
            let text = messages[conversationId]?.first { $0.messageId == id }?.text ?? ""
            held = HeldSend(conversationId: conversationId, id: id, text: text, blocked: blocked)
        case let .dmMode(conversationId, mode, reason):
            dmModes[conversationId] = DmMode(mode: mode, reason: reason)
        case let .friends(confirmed, unconfirmed, incoming, outgoing):
            (friends, self.unconfirmed, self.incoming, self.outgoing) = (confirmed, unconfirmed, incoming, outgoing)
        case let .messageRequests(list): messageRequests = list
        case let .blocks(list): blocked = list
        case let .mlsReady(deviceId):
            mlsReady = true
            mlsDevice = deviceId
            (mlsError, needsLink) = (nil, false)
            onMlsReady()
        case let .mlsError(message):
            mlsError = message
        case let .mlsOtherIdentity(registered):
            needsLink = !registered
        case let .dmDevices(list, message):
            (ownDevices, ownDevicesError) = (list, message)
        case let .dmDeviceRemoved(_, message):
            onChatError(message ?? tr("Device removed"))
            listDevices()
        case .dmDevicesChanged:
            if ownDevices != nil { listDevices() }
        case let .dmNotice(conversationId, peer, text, actions):
            dmNotices[conversationId] = text.map { DmNotice(peer: peer, text: $0, actions: actions) }
        case let .dmCodes(codes): dmCodes[codes.peer] = codes
        case let .dmTold(text):
            onChatError(text)
        case let .approveAsk(ask):
            onApproveAsk(ask)
        case let .reachable(ids):
            reachable = Set(ids)
        case let .identityRefused(_, message):
            status = .refused(message)
        case let .sidebar(rows, hiding):
            (sidebar, hideMuted) = (rows, hiding)
            voiceSeats = Dictionary(rows.compactMap(\.channel).map { ($0.id, $0.voice) }) { a, _ in a }
        case let .channelPoster(poster): posters[poster.channelId] = poster
        case .voiceGranted:
            if call?.phase == .asking { call?.phase = .connecting }
        case let .voiceStarted(ok):
            if ok { connected() } else { callFailed(tr("The voice engine didn’t start.")) }
            if ok, call?.since == nil { call?.since = .now }
        case let .userVolumes(all): volumes = all
        case let .voiceReport(speaking, micSpeaking):
            guard call != nil else { break }
            if call?.speaking != Set(speaking) { call?.speaking = Set(speaking) }
            if call?.micSpeaking != micSpeaking { call?.micSpeaking = micSpeaking }
        case .voiceReconnecting:
            if call != nil { call?.phase = .connecting }
        case .voiceResumed:
            if call?.phase == .connecting { connected() }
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
        case let .settingsPage(page, toast, done, open):
            settingsPages[page.value] = page
            if let done { settingsDone = done }
            if let open { settingsNext = open }
            if let toast { onChatError(toast) }
        case let .serverSettings(o):
            overview = o
            onLook(o.look)
            if !o.name.isEmpty { onName(o.name) }
        case let .invites(list):
            inviteList = list
        case let .bans(loaded, list):
            bans = (loaded, list)
        case let .memberActions(id, items, report):
            memberActions = (id, items, report)
        case let .moderationDone(message), let .reportUser(_, message):
            onChatError(message)
        case let .filesSent(conversationId, error):
            if dmFilesDone(conversationId, error: error) { break }
            if let key = pendingDrafts.removeValue(forKey: conversationId), error == nil {
                UserDefaults.account.removeObject(forKey: key)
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
            refreshDm(conversationId)
        case let .pictureSaved(error):
            pictureSaving = false
            if let error { onChatError(error) }
        case .backupUnreachable: onBackupUnreachable()
        case let .error(message):
            status = .error(code: nil, message: message)
        default:
            break
        }
    }
}

enum Tab: String, CaseIterable {
    case server, messages, notices, you
}

struct DmTarget: Hashable {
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
    var activeHost: String? { didSet { UserDefaults.account.set(activeHost, forKey: "gryt.activeServer") } }
    var welcomeSeen: Bool { didSet { UserDefaults.account.set(welcomeSeen, forKey: "gryt.welcome") } }
    var tourSeen: Bool { didSet { UserDefaults.account.set(tourSeen, forKey: "gryt.onboardingTour") } }
    var termsWaiting: (() -> Void)?
    var playingLink: UUID?
    var loadedLinks: Set<String> = []
    // The link whose Load was just tapped. A post, or one with no picture to show first, opens at once.
    var openedLink: String?
    var touring: TourKind?
    var tourAsks = false

    var linking: Bool { linkRole != nil && !["done", "ended"].contains(link?.phase ?? "") }

    // A tour takes the whole screen, so it waits for the server's own page with nothing else going on.
    var tourDue: TourKind? {
        guard welcomeSeen, foreground, tab == .server, touring == nil, !linking, pushAsking == nil, openChannel == nil, !settingsOpen, let connection, connection.status == .ready else { return nil }
        if !tourSeen { return .first }
        return connection.rights?.owner == true && connection.ownerTourSeen == false ? .owner : nil
    }
    var appearance: String { didSet { UserDefaults.account.set(appearance, forKey: "gryt.appearance") } }
    var language: String { didSet { UserDefaults.account.set(language, forKey: "gryt.language"); speak() } }
    private(set) var languageOffers: [LanguageOffer] = []
    var addingLanguage = false
    // The first launch only, while the phone's own language is on its way.
    var awaitingLanguage = false
    private(set) var languageCame = 0
    let micCheck = MicCheck()
    var messageLayout: String { didSet { UserDefaults.account.set(messageLayout, forKey: "gryt.messageLayout") } }
    var ownSide: String { didSet { UserDefaults.account.set(ownSide, forKey: "gryt.ownSide") } }
    var trustedPictureHosts: [String] { didSet { UserDefaults.account.set(trustedPictureHosts, forKey: "gryt.trustedPictureHosts") } }
    var authIssuer: String { didSet { UserDefaults.account.set(authIssuer, forKey: "gryt.authIssuer") } }
    var authIdentity: String { didSet { UserDefaults.account.set(authIdentity, forKey: "gryt.authIdentity") } }
    var playSounds: Bool { didSet { UserDefaults.account.set(playSounds, forKey: "gryt.sounds") } }
    var pushToTalk: Bool {
        didSet {
            UserDefaults.account.set(pushToTalk, forKey: "gryt.pushToTalk")
            connections.values.forEach { $0.pushToTalk = pushToTalk }
        }
    }
    var themeId: String? {
        didSet {
            UserDefaults.account.set(themeId, forKey: "gryt.theme")
            try? you?.send(.theme(id: themeId))
        }
    }
    var showDmThemes: Bool { didSet { UserDefaults.account.set(showDmThemes, forKey: "gryt.dmThemes") } }
    var dmDraft: DmDraft? { didSet { if dmDraft == nil { making = nil } } }
    var making: ThemeMaking?
    var themePrompt = ""
    var recordings: [String: VoiceRecorder] = [:]
    let voicePlayer = VoicePlayer()
    var dmThemes: [DmThemeSection] = []
    var dmPictures: [DmArtId: UIImage] = [:]
    @ObservationIgnored var dmAsked: Set<DmArtId> = []
    @ObservationIgnored var dmLarge: [DmArtId] = []
    @ObservationIgnored let network = NWPathMonitor()
    var themePresets: [ThemeCollection] = []
    var yourThemes: [ThemeCollection.Entry] = []
    var themeReading: ThemeReading?
    var importingTheme = false
    var themeEditor: ThemeEditor?
    var notify: NotifyPrefs?
    var themeName: String { Palette.shared.chat?.name ?? (themePresets.flatMap(\.themes) + yourThemes).first { $0.id == (themeId ?? "preset:gryt") }?.name ?? "Gryt" }

    func loadThemePresets() {
        if themePresets.isEmpty { try? you?.send(.themePresets) }
        if dmThemes.isEmpty { try? you?.send(.dmThemes) }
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
        show(tr("Link copied"), tr("It opens the theme in the generator."))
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
    var heldServer: HeldServer?
    var levelFor: JoinedServer?
    var leaving: JoinedServer?
    var reportForm: ReportForm?
    var reportResult: ReportResult?
    var channelEditing: ChannelEditing?
    var toast: Toast?
    var approveAsks: [(host: String, ask: ApproveAsk)] = []
    var openChannels: [String: String] = [:] {
        didSet {
            lastChannels.merge(openChannels) { $1 }
            for (host, id) in openChannels where oldValue[host] != id { readInbox(host, id) }
        }
    }
    var lastChannels: [String: String] { didSet { UserDefaults.account.set(lastChannels, forKey: "gryt.lastChannels") } }
    var closedFolders: [String: [String]] { didSet { UserDefaults.account.set(closedFolders, forKey: "gryt.closedFolders") } }
    var openDm: DmTarget? { didSet { if let openDm { readDm(openDm) } } }
    var jumpTo: Spot?
    var requestsOpen = false
    var messageRequestsOpen = false
    var heldDm: HeldRow?
    var inbox = Inbox() { didSet { unreadInbox = Set(unreadItems.compactMap { i in i.conversationId.map { DmTarget(host: i.host, id: $0) } }) } }
    private(set) var unreadInbox: Set<DmTarget> = []
    var pinnedDms: [String] { didSet { UserDefaults.account.set(pinnedDms, forKey: "gryt.pinnedDms") } }
    var unreadDms: [String] { didSet { UserDefaults.account.set(unreadDms, forKey: "gryt.unreadDms") } }
    // Hidden until somebody writes: the key, and when the last message was.
    var hiddenDms: [String: String] { didSet { UserDefaults.account.set(hiddenDms, forKey: "gryt.hiddenDms") } }
    var newMessageOpen = false
    var share: IncomingShare?
    var pushToken: String? { didSet { if let pushToken { registerPush(pushToken) } } }
    var pushAsks: [String] = []
    var background = false { didSet { connections.values.forEach { $0.setBackground(background) } } }
    var groupSettings: DmTarget?
    var card: CardOpen?
    func openCard(_ id: String?, _ connection: ServerConnection) {
        if let member = connection.members.first(where: { $0.id == id }) { card = CardOpen(host: connection.server.host, member: member) }
    }
    var callOpen = false
    var foreground = true
    var nickname: String?
    var owl: UIImage?
    var contact: ContactPrefs { didSet { save(contact, "gryt.contactPrefs"); connections.values.forEach { $0.setContactPrefs(contact) } } }
    private(set) var you: GrytSession?
    var account: GrytAccount?
    private var accountKnown = false
    @ObservationIgnored weak var accounts: Accounts?
    @ObservationIgnored private var pushLeft = false
    private var webSignIn: ASWebAuthenticationSession?
    private var youListener: Task<Void, Never>?
    var youPath: [YouPage] = []
    var words: [String]?
    private var revealing = false
    var restoreError: String?
    var restores = 0
    var backupUnreachable = false
    private var startingNew = false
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
    var linkSteps: [LinkStep] = []
    var linkRole: LinkRole?
    var linkQr: UIImage?
    private var linkHosts: [String] = []
    private var pairing: GrytSession?
    private var pairingListener: Task<Void, Never>?
    let systemCalls = SystemCalls()
    private(set) var connections: [String: ServerConnection] = [:]
    static let termsVersion = "2026-09-03"

    // Runs now if this phone has agreed to the current terms, else after Agree.
    func whenTermsAgreed(_ then: @escaping () -> Void) {
        let held = UserDefaults.account.dictionary(forKey: "gryt.terms")?["version"] as? String
        if let held, held >= Self.termsVersion { return then() }
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        termsWaiting = then
    }

    func agreeToTerms() {
        UserDefaults.account.set(["version": Self.termsVersion, "agreedAt": Date.now.ISO8601Format()], forKey: "gryt.terms")
        let then = termsWaiting
        termsWaiting = nil
        then?()
    }

    // Before anything connects or asks for a name, which would make new ones.
    private static func takeOldApp(_ defaults: UserDefaults) -> Bool {
        guard !defaults.bool(forKey: "gryt.oldAppTaken") else { return false }
        do {
            let old = try OldApp.carryOver(device: UIDevice.current.name)
            if let old, defaults.data(forKey: "gryt.servers") == nil {
                defaults.set(try JSONEncoder().encode(old.servers.map { JoinedServer(host: $0.host, name: $0.name, secure: $0.secure) }), forKey: "gryt.servers")
                defaults.set(old.active, forKey: "gryt.activeServer")
                defaults.set(old.welcome, forKey: "gryt.welcome")
                defaults.set(old.tour, forKey: "gryt.onboardingTour")
                defaults.set(old.lastChannels, forKey: "gryt.lastChannels")
                defaults.set(old.pushToTalk, forKey: "gryt.pushToTalk")
                if let auth = old.authServer {
                    defaults.set(auth.issuer, forKey: "gryt.authIssuer")
                    defaults.set(auth.identity, forKey: "gryt.authIdentity")
                }
            }
            if let old { takeOldSettings(old, defaults) }
            defaults.set(true, forKey: "gryt.oldAppTaken")
            return false
        } catch {
            NSLog("The old app's data couldn't be read: \(error)")
            return true
        }
    }

    // Before contact is read, so the servers are only ever told the old answer.
    private static func takeOldSettings(_ old: OldApp, _ defaults: UserDefaults) {
        func keep(_ value: Any?, _ key: String) {
            if let value, defaults.object(forKey: key) == nil { defaults.set(value, forKey: key) }
        }
        keep(old.terms.map { ["version": $0.version, "agreedAt": $0.agreedAt] }, "gryt.terms")
        keep(old.contactPrefs.flatMap { try? JSONEncoder().encode(ContactPrefs(messages: $0.messages, calls: $0.calls)) }, "gryt.contactPrefs")
        keep(old.appearance?.appearance, "gryt.appearance")
        keep(old.appearance?.messageLayout, "gryt.messageLayout")
        keep(old.appearance?.ownSide, "gryt.ownSide")
        keep(old.appearance?.sounds, "gryt.sounds")
        keep(old.appearance?.dmThemes, "gryt.dmThemes")
        keep(old.pinnedDms, "gryt.pinnedDms")
        keep(old.trustedPictureHosts.map { firstPictureHosts + $0.filter { !firstPictureHosts.contains($0) } }, "gryt.trustedPictureHosts")
        if let taken = old.pushChoices {
            let mine = defaults.dictionary(forKey: "gryt.pushChoice") as? [String: Bool] ?? [:]
            defaults.set(taken.merging(mine) { _, mine in mine }, forKey: "gryt.pushChoice")
        }
    }

    static let firstPictureHosts = ["youtube-nocookie.com", "twitch.tv"]

    // Apart from the rest, so a failure here only leaves the messages for the next start.
    private static func takeOldMessages(_ defaults: UserDefaults) {
        guard defaults.bool(forKey: "gryt.oldAppTaken"), !defaults.bool(forKey: "gryt.oldMessagesTaken") else { return }
        do {
            let skipped = try OldApp.takeMessages()
            if skipped > 0 { NSLog("\(skipped) of the old app's messages couldn't be opened") }
            defaults.set(true, forKey: "gryt.oldMessagesTaken")
        } catch {
            NSLog("The old app's messages couldn't be read: \(error)")
        }
    }

    init() {
        let defaults = UserDefaults.account
        var oldAppFailed = false
        if DeviceStorage.app === DeviceStorage.of(AccountList.first) {
            oldAppFailed = Self.takeOldApp(defaults)
            Self.takeOldMessages(defaults)
        }
        servers = (defaults.data(forKey: "gryt.servers")).flatMap { try? JSONDecoder().decode([JoinedServer].self, from: $0) } ?? []
        activeHost = defaults.string(forKey: "gryt.activeServer")
        welcomeSeen = defaults.bool(forKey: "gryt.welcome")
        tourSeen = defaults.bool(forKey: "gryt.onboardingTour")
        appearance = defaults.string(forKey: "gryt.appearance") ?? "system"
        language = defaults.string(forKey: "gryt.language") ?? "system"
        pinnedDms = defaults.stringArray(forKey: "gryt.pinnedDms") ?? []
        unreadDms = defaults.stringArray(forKey: "gryt.unreadDms") ?? []
        hiddenDms = defaults.dictionary(forKey: "gryt.hiddenDms") as? [String: String] ?? [:]
        closedFolders = defaults.dictionary(forKey: "gryt.closedFolders") as? [String: [String]] ?? [:]
        lastChannels = defaults.dictionary(forKey: "gryt.lastChannels") as? [String: String] ?? [:]
        pushToTalk = defaults.bool(forKey: "gryt.pushToTalk")
        playSounds = defaults.object(forKey: "gryt.sounds") as? Bool ?? true
        messageLayout = defaults.string(forKey: "gryt.messageLayout") ?? "bubbles"
        ownSide = defaults.string(forKey: "gryt.ownSide") ?? "right"
        trustedPictureHosts = defaults.stringArray(forKey: "gryt.trustedPictureHosts") ?? Self.firstPictureHosts
        authIssuer = defaults.string(forKey: "gryt.authIssuer") ?? ""
        authIdentity = defaults.string(forKey: "gryt.authIdentity") ?? ""
        themeId = defaults.string(forKey: "gryt.theme")
        showDmThemes = defaults.object(forKey: "gryt.dmThemes") as? Bool ?? true
        // Not saved: the next start tries the old app's rule again.
        let untilOldRule = oldAppFailed ? ContactPrefs(messages: "nobody", calls: "nobody") : ContactPrefs()
        contact = (defaults.data(forKey: "gryt.contactPrefs")).flatMap { try? JSONDecoder().decode(ContactPrefs.self, from: $0) } ?? untilOldRule
        switch defaults.string(forKey: "devOpen") {
        case "switcher": switcherOpen = true
        case "add": addServerOpen = true
        case "requests": (tab, messageRequestsOpen) = (.notices, true)
        case "channel": openChannels = lastChannels
        case let open?: tab = Tab(rawValue: open) ?? .server
        case nil: break
        }
        speak()
        awaitingLanguage = !welcomeSeen && Lang.settling
        NotificationCenter.default.addObserver(forName: NSLocale.currentLocaleDidChangeNotification, object: nil, queue: .main) { [weak self] _ in MainActor.assumeIsolated { self?.speak() } }
        if activeHost == nil || !servers.contains(where: { $0.host == activeHost }) { activeHost = servers.first?.host }
        servers.forEach { connect($0) }
        systemCalls.shell = self
        ServerFiles.shared.ask = { [weak self] url in
            let host = [url.host(), url.port.map(String.init)].compactMap { $0 }.joined(separator: ":")
            guard let there = self?.connections[host], there.status == .ready else { return false }
            there.ask(.fileLink(url: url.absoluteString))
            return true
        }
        voicePlayer.quiet = { [weak self] in self?.inCall != nil }
        startYou()
    }

    func speak() {
        AppGroup.defaults?.set(language, forKey: "gryt.language")
        #if DEBUG
        let changed = Lang.set(language, unfinished: true)
        #else
        let changed = Lang.set(language)
        #endif
        if changed { languageCame += 1 }
        languageOffers = Lang.offers
        if !Lang.settling { awaitingLanguage = false }
    }

    // The one in use goes back to English, even when the phone's own language would pick it again.
    func removeLanguage(_ code: String) {
        if language == code || Lang.code == code { language = "en" }
        Lang.remove(code)
        speak()
    }

    private func startYou() {
        guard let session = try? GrytSession(storage: .app) else { return }
        you = session
        if network.queue == nil { network.start(queue: .global()) }
        youListener = Task { [weak self] in
            for await event in session.events { self?.applyYou(event) }
        }
        if let dev = ProcessInfo.processInfo.environment["GRYT_DEV_NICKNAME"] { named(dev) } else { try? session.send(.profile) }
        try? session.send(.account)
        try? session.send(.notifyPrefs)
        askInbox()
        try? session.send(.themeStore(dir: AppGroup.themes.path, previews: Bundle.main.path(forResource: "thumbs", ofType: nil)))
        // It may have come before there was anybody to tell.
        if awaitingLanguage { speak() }
        try? session.send(.theme(id: themeId))
        try? session.send(.themePresets)
    }

    private func applyYou(_ event: Event) {
        switch event {
        case .language: speak()
        case let .languages(offers, settling):
            languageOffers = offers
            if !settling { awaitingLanguage = false }
        case let .profile(name): named(name)
        case let .reportForm(form): reportForm = form
        case let .reportSent(error): reportResult = ReportResult(error: error)
        case let .account(signedIn, email, error, _):
            let changed = accountKnown && signedIn != (account != nil)
            account = signedIn ? GrytAccount(email: email) : nil
            accountKnown = true
            if let error { show(error) }
            if changed { connections.values.forEach { $0.reconnect() } }
            noteAccount()
        case .pushLeft: pushLeft = true
        case let .accountSignIn(url): openSignIn(url)
        case let .theme(id, _, _, _, error?) where id == themeId:
            show(error)
            themeId = nil
        case let .theme(id, dark, light, chat, nil) where id == themeId: Palette.shared.apply(dark: dark, light: light, chat: chat)
        case let .dmThemes(sections, prompt): (dmThemes, themePrompt) = (sections, prompt)
        case let .themeMade(theme, leads, error): themeMade(theme, leads, error)
        case let .themeTurned(path, ok): themeTurned(path, ok)
        case let .dmArt(key, width, height, png, path):
            let id = DmArtId(key: key, width: width, height: height)
            Task {
                let image = await Task.detached { () -> UIImage? in
                    let image = png.flatMap { UIImage(data: $0) } ?? path.flatMap(UIImage.init(contentsOfFile:))
                    return id.fills ? image?.preparingForDisplay() : image
                }.value
                if let image { gotDmArt(id, image) } else { dmAsked.remove(id) }
            }
        case let .themePresets(list, yours):
            themePresets = list
            yourThemes = yours
        case let .themeRead(name, swatches, error): themeReading = ThemeReading(name: name, swatches: swatches, error: error)
        case let .notifyPrefs(prefs): notify = prefs
        case let .notices(inbox): gotInbox(inbox)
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
            if ok { backupUnreachable = false }
            connections.values.forEach { $0.reconnect() }
            if ok, !startingNew {
                tourSeen = true
                restores += 1
                show(tr("Restored"), tr("Gryt is joining your servers with it now."))
            }
            startingNew = false
        case .backupUnreachable: backupUnreachable = true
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
        try? you?.send(signInCommand(register: register))
    }

    func signInCommand(register: Bool, adding accounts: String? = nil) -> Command {
        let env = ProcessInfo.processInfo.environment
        return .accountSignIn(device: UIDevice.current.name, platform: "ios", register: register, issuer: env["GRYT_DEV_ISSUER"] ?? authIssuer, identityService: env["GRYT_DEV_IDENTITY_SERVICE"] ?? authIdentity, accounts: accounts)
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
        if inCall != nil { return show(tr("Leave the call first"), tr("Restoring reconnects to every server.")) }
        guard let you else { return show(tr("Gryt couldn’t open your identity on this phone.")) }
        connections.values.forEach { $0.stop() }
        do { try you.send(.seedRestore(words: entry, hosts: servers.map(\.host))) } catch {
            connections.values.forEach { $0.reconnect() }
            show(tr("Gryt couldn’t restore from those words."))
        }
    }

    func retryBackup() {
        (backupUnreachable, restoreError) = (false, nil)
        // Asks for the key again, also with no server to join.
        askInbox()
        connections.values.forEach { $0.reconnect() }
    }

    func startNew() {
        startingNew = true
        connections.values.forEach { $0.stop() }
        try? you?.send(.seedNew(hosts: servers.map(\.host)))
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
                show(tr("Gryt can’t use the camera"), tr("Allow it for Gryt in Settings, or type it instead."))
            case .noCamera: show(tr("This phone has no camera Gryt can use"), tr("Type it instead."))
            }
        }
    }

    func scanned(_ text: String) {
        guard let want = scanning, scanPending == nil, text != scanRefused else { return }
        guard let you else {
            stopScan()
            return show(tr("Gryt couldn’t read that code."))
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

    // The other device has said yes and this one is still keeping what it got.
    var linkFinishing: Bool { pairing != nil && linkCommitted && !["done", "ended"].contains(link?.phase ?? "") }

    func showLinking() { show(tr("Linking is still finishing"), tr("Try again once it’s done.")) }

    private func openPairing(_ role: LinkRole) -> GrytSession? {
        if linkFinishing {
            showLinking()
            return nil
        }
        cancelPairing()
        guard let session = try? GrytSession(storage: .app) else { show(tr("Gryt couldn’t start linking.")); return nil }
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
        guard !code.isEmpty else { return show(tr("Type the code from the other device first")) }
        try? openPairing(.approver)?.send(.approveStart(relay: relay, code: code))
    }

    func answerMatch(_ match: Bool) {
        guard link?.phase == "confirming", !approving else { return }
        guard match else { try? pairing?.send(.approveStop(reason: "mismatch")); return }
        approving = true
        let session = pairing
        OwnerCheck.ask((link?.device?.name).map { trf("Link {device}", ["device": $0]) } ?? tr("Link this device")) { [weak self] ok in
            guard let self, session === pairing, link?.phase == "confirming" else { return }
            approving = false
            guard ok else { return show(tr("Not linked yet"), tr("Unlock to approve it, or tap They don't match.")) }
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
        (pairing, linkRole, link, linkQr, linkHosts, linkSteps) = (nil, nil, nil, nil, [], [])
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
        case let .linkSteps(steps): linkSteps = steps
        case .linkCommitting: linkCommitted = true
        case let .linkCommit(linked):
            // Somebody with another device has been shown around already.
            tourSeen = true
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
        try? pairing?.send(.linkJoined(count: devices.count))
        guard force || devices.count == linkHosts.count else { return }
        linkHosts = []
        try? pairing?.send(.linkReady(devices: devices))
    }

    private func named(_ name: String) {
        nickname = name
        drawOwl()
    }

    func noteAccount() {
        guard accountKnown, let name = shownName else { return }
        accounts?.note(name, account.map { $0.email ?? msg("Signed in") })
    }

    // Everything this account has going. Its servers go first, so nothing registers for notifications again after push_leave.
    func close() async {
        if let face = connection?.mine?.picture.flatMap(URL.init(string:)).flatMap({ ServerFiles.shared.ready($0, side: ServerFiles.face) }) { DeviceStorage.app.face = face.pngData() }
        leaveCall()
        micTest(false)
        stopLooking()
        stopScan()
        cancelPairing()
        voicePlayer.stop()
        recordings.values.forEach { $0.drop() }
        webSignIn?.cancel()
        connections.values.forEach { $0.stop() }
        connections = [:]
        network.cancel()
        systemCalls.close()
        try? you?.send(.pushLeave(relay: ProcessInfo.processInfo.environment["GRYT_DEV_PUSH_RELAY"]))
        for _ in 0 ..< 30 where !pushLeft { try? await Task.sleep(for: .milliseconds(100)) }
        youListener?.cancel()
        you?.stop()
        await GrytSession.settled()
    }

    var shownName: String? { connection?.mine?.name ?? nickname }
    var picture: URL? { connection?.mine?.picture.flatMap(URL.init(string:)) }
    private var owlName: String?

    func drawOwl() {
        guard let name = shownName, name != owlName else { return }
        owlName = name
        noteAccount()
        try? you?.send(.owl(nickname: name, px: 192))
    }

    func setPicture(_ data: Data) {
        guard let connection else { return }
        let (bytes, mime) = Self.uploadable(data)
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        guard let bytes, (try? bytes.write(to: file)) != nil else { return show(tr("Couldn't read that picture")) }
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
        guard let typed = Tour.server(input), !typed.host.isEmpty else { return show(tr("Type an address first")) }
        join(typed.host, code: typed.code, secure: typed.secure)
        activeHost = typed.host
        addServerOpen = false
        tab = .server
    }

    private func join(_ host: String, name: String? = nil, code: String, secure: Bool?) {
        if !servers.contains(where: { $0.host == host }) {
            let server = JoinedServer(host: host, name: name ?? host, secure: secure)
            servers.append(server)
            connect(server, invite: code.isEmpty ? nil : code)
        } else if !code.isEmpty, let c = connections[host], c.status != .ready {
            c.invite = code
            c.reconnect()
        }
    }

    var openChannel: String? { activeHost.flatMap { openChannels[$0] } }
    var lastChannel: String? { activeHost.flatMap { lastChannels[$0] } }

    var inCall: ServerConnection? { connections.values.first { $0.call != nil } }

    func startCall(_ connection: ServerConnection, _ conversation: Conversation, video: Bool = false) {
        if connection.calling?.conversationId == conversation.id { return leaveCall() }
        callOpen = true
        guard connection.call?.channelId != conversation.id else { return }
        withMic { [self] in
            let was = inCall?.call
            inCall?.leaveVoice()
            connection.cameraWanted = video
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
        connection.answer(conversationId, name: connection.title(of: conversationId, or: connection.ringing?.from.nickname ?? tr("Call")), waitForAudio: waitForAudio)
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
        guard channel.locked != true else { return show(tr("You can’t join this voice channel.")) }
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
            show(tr("Gryt needs the microphone for voice."))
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

    func openVoiceChat(_ connection: ServerConnection, _ channel: Channel) {
        callOpen = false
        goToChannel(host: connection.server.host, id: channel.id)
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
        openChannels[server.host] = nil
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

    func accept(_ invite: InviteLink) {
        join(invite.host, name: invite.name, code: invite.code, secure: invite.secure)
        if let server = servers.first(where: { $0.host == invite.host }) { pick(server) }
    }

    private func connect(_ server: JoinedServer, invite: String? = nil) {
        let connection = ServerConnection(server: server)
        connection.invite = invite
        connection.pushToTalk = pushToTalk
        connection.onName = { [weak self] name in
            guard let self, let i = servers.firstIndex(where: { $0.host == server.host }), servers[i].name != name else { return }
            servers[i].name = name
        }
        connection.onLook = { [weak self] look in
            guard let self, let i = servers.firstIndex(where: { $0.host == server.host }), servers[i].look != look else { return }
            servers[i].look = look
        }
        connection.onChatError = { [weak self] in self?.show($0) }
        connection.onThemeWorn = { [weak self] in self?.themeWorn($0) }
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
        connection.onInbox = { [weak self] in self?.gotInbox($0) }
        connection.onBackupUnreachable = { [weak self] in self?.backupUnreachable = true }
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
        UserDefaults.account.set(try? JSONEncoder().encode(value), forKey: key)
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
