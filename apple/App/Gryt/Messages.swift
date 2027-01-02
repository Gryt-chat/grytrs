import Gryt
import SwiftUI
import UIKit

struct DmEntry: Identifiable {
    let host: String
    let connection: ServerConnection
    let conversation: Conversation
    var id: String { "\(host)/\(conversation.id)" }
}

extension Shell {
    var allDms: [DmEntry] {
        servers.flatMap { server in
            connections[server.host].map { c in c.conversations.map { DmEntry(host: server.host, connection: c, conversation: $0) } } ?? []
        }
    }

    var dmEntries: [DmEntry] {
        allDms.sorted { ($0.conversation.lastMessageAt ?? "") > ($1.conversation.lastMessageAt ?? "") }
    }

    func serverName(_ host: String) -> String { servers.first { $0.host == host }?.name ?? host }
}

struct MessagesTab: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        MessagesScreen()
    }
}

// Over the tabs rather than in one: a paged tab stops at the home bar, and the chat fills the screen.
struct DmLayer: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        ZStack {
            if shell.tab == .messages, let target = shell.openDm, let connection = shell.connections[target.host],
               let server = shell.servers.first(where: { $0.host == target.host }),
               let conversation = connection.conversations.first(where: { $0.id == target.id }) {
                DmScreen(server: server, connection: connection, conversation: conversation).environment(\.emojiServer, connection)
                    .swipeBack(enabled: shell.dmDraft?.trying != true, anywhere: true) { shell.openDm = nil }
                    .id("\(target.host) \(target.id)")
                    .transition(.page)
            }
        }
        .animation(.easeOut(duration: 0.25), value: shell.openDm)
    }
}

struct SectionLabel: View {
    let title: String

    var body: some View {
        Text(title).font(Theme.font(13, 600)).foregroundStyle(Theme.muted)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 6)
    }
}

struct SearchField: View {
    @Binding var text: String
    let label: String

    var body: some View {
        HStack(spacing: 8) {
            IconView(.magnifyingGlass, size: 16, color: Theme.muted)
            TextField("", text: $text, prompt: Text(label).foregroundStyle(Theme.muted))
                .font(Theme.font(15)).foregroundStyle(Theme.text)
                .autocorrectionDisabled()
                .accessibilityLabel(label)
        }
        .padding(.horizontal, 12)
        .frame(height: 42)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Theme.border))
    }
}

func shortWhen(_ iso: String?) -> String {
    guard let iso, let at = MessageTimes.parse(iso) else { return "" }
    let days = Date().timeIntervalSince(at) / 86_400
    if days < 1 { return at.formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: Lang.locale)) }
    if days < 7 { return at.formatted(.dateTime.weekday(.abbreviated).locale(Lang.locale)) }
    return at.formatted(.dateTime.day().month(.abbreviated).locale(Lang.locale))
}

struct DmScreen: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    let connection: ServerConnection
    let conversation: Conversation
    @State private var held: HeldMessage?
    @State private var infoOpen = false
    @State private var comparing = false
    @State private var jump: String?
    @State private var atEnd = true

    private func may(_ permission: String) -> Bool { connection.may(conversation.id, permission) }
    private func pinned(_ id: String) -> Bool { connection.pins[conversation.id]?.contains { $0.messageId == id } == true }

    var body: some View {
        // The chat runs under the bars, so its theme fills the whole screen.
        messages
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .safeAreaInset(edge: .top, spacing: 0) {
                VStack(spacing: 0) {
                    DmHeader(server: server, connection: connection, conversation: conversation, openInfo: { infoOpen = true })
                    if let pins = connection.pins[conversation.id], !pins.isEmpty { DmPins(pins: pins) { jump = $0 } }
                    ConnectionNotice(connection: connection)
                    if let notice {
                        VStack(spacing: 8) {
                            Text(notice).font(Theme.font(13)).foregroundStyle(Theme.dangerText).multilineTextAlignment(.center)
                            ForEach(problem?.actions ?? [], id: \.action) { a in
                                GrytButton(title: a.label, tone: .neutral, size: .small) { act(a.action) }
                            }
                            if link {
                                GrytButton(title: tr("Link this device"), tone: .neutral, size: .small) {
                                    shell.tab = .you
                                    shell.youPath = [.linkThis]
                                }
                            }
                        }
                        .padding(.vertical, 8).padding(.horizontal, 16).frame(maxWidth: .infinity).background(Theme.surfaceRaised)
                    }
                }
                .background { Rectangle().fill(.regularMaterial).overlay(Palette.shared.worn.map { $0.light.picture == nil || $0.light.art } ?? true ? Theme.bg : Theme.text.opacity(0.08)).ignoresSafeArea() }
            }
            .safeAreaInset(edge: .bottom, spacing: 0) {
                DmComposer(server: server, connection: connection, conversation: conversation)
            }
            .chatGround()
            .modifier(ThemeTrial(on: shell.dmDraft?.trying == true, name: shell.dmDraft?.theme?.name ?? tr("Default")))
            .onAppear { shell.voicePlayer.next = follows }
            .onDisappear { shell.voicePlayer.stop(); (shell.dmDraft, connection.chain) = (nil, nil) }
            .sheet(isPresented: Binding { shell.dmDraft?.trying == false } set: { if !$0, shell.dmDraft?.trying == false { shell.dmDraft = nil } }) {
                DmThemeSheet().sheetLook([.fraction(0.45), .large], at: Binding { shell.dmDraft?.size ?? .fraction(0.45) } set: { shell.dmDraft?.size = $0 })
            }
        .modifier(CompareCodes(connection: connection, conversation: conversation, open: $comparing))
        .overlay { DmInfoSheet(server: server, connection: connection, conversation: conversation, open: $infoOpen) { jump = $0 } }
        .sheet(isPresented: Binding { connection.picking != nil } set: { if !$0 { connection.picking = nil } }) {
            EmojiPicker(connection: connection, quick: connection.quickReactions) { src in if let m = connection.picking { connection.react(m, src, record: true) } }
        }
        .modifier(HoldMenu(held: $held, connection: connection, pinned: pinned) { allowed($0) })
        .modifier(ThreadPages(server: server, connection: connection, conversation: conversation, pinned: pinned, can: allowed))
        .onChange(of: conversation.id) { (held, infoOpen, comparing) = (nil, false, false) }
        .alert(tr("Send this without encryption?"), isPresented: Binding(get: { connection.held?.conversationId == conversation.id }, set: { _ in }), presenting: connection.held) { _ in
            Button(tr("Send unencrypted"), role: .destructive) { connection.sendHeld(true) }
            Button(tr("Cancel"), role: .cancel) { connection.sendHeld(false) }
        } message: { held in
            Text(plaintextWarning(held.blocked))
        }
        .task(id: "\(connection.status == .ready) \(connection.mlsReady) \(conversation.id)") {
            guard connection.status == .ready else { return }
            connection.open(conversation.id)
            if !group { connection.openDm(conversation) }
        }
    }

    private func allowed(_ m: Message, _ key: String? = nil) -> MessageCan {
        let id = conversation.id
        var can = connection.can(m, in: id, key: key)
        can.thread = connection.threadItem(m)
        if connection.dmStates[m.messageId] != nil { can.reply = nil }
        if connection.dms[id] != nil && !connection.mlsReports { can.report = nil }
        if group, m.canReply, connection.acknowledged(m.messageId) { can.pin = { connection.setPinned(m, $0) } }
        return can
    }

    private var group: Bool { conversation.kind == "group" }
    @State private var glide = Glide()
    private var bubbles: Bool { shell.messageLayout == "bubbles" }

    // A one-to-one chat keeps its messages on the phone; the server's own lines, like a new theme, come from the server.
    private var list: [Message] {
        let served = connection.messages[conversation.id] ?? []
        guard !group else { return served }
        let own = connection.dms[conversation.id] ?? []
        // Lines from before the oldest message shown wait until it's scrolled to.
        let from = connection.dmOlder.contains(conversation.id) ? own.first.map { MessageTimes.date($0.createdAt) } : nil
        let lines = served.filter { $0.senderId == "system" && $0.placeholder != true && (from == nil || MessageTimes.date($0.createdAt) >= from!) }
        if lines.isEmpty { return own }
        return (own + lines).map { (at: MessageTimes.date($0.createdAt), message: $0) }.enumerated().sorted { ($0.element.at, $0.offset) < ($1.element.at, $1.offset) }.map(\.element.message)
    }

    private func follows(_ id: String) -> MessageFile? {
        let list = list
        guard let i = list.firstIndex(where: { $0.files?.first?.id == id }), i + 1 < list.count, list[i + 1].senderId == list[i].senderId else { return nil }
        return connection.opened(list[i + 1].files)?.first { $0.voice != nil }
    }

    private var problem: DmNotice? { connection.dmNotices[conversation.id] }
    private var notice: String? { problem?.text ?? dmNotice(connection.dmModes[conversation.id], conversation) ?? connection.mlsLine }
    private var link: Bool { connection.needsLink && problem == nil && dmNotice(connection.dmModes[conversation.id], conversation) == nil && notice != nil }

    private var themeable: Bool { conversation.themes && held == nil && shell.dmDraft == nil }
    private var themesAfter: Double { bubbles ? 0.5 : 0.65 }
    private func openThemes() { shell.openDmThemes(DmTarget(host: server.host, id: conversation.id), conversation.theme) }

    private func act(_ action: String) {
        if action == "compare" { comparing = true; return }
        guard action == "remove_devices" else { return connection.dmAsk(conversation.id, action, peer: problem?.peer ?? conversation.title) }
        shell.tab = .you
        shell.youPath = [.devices]
    }

    private func plaintextWarning(_ blocked: [Blocked]) -> String {
        let who = blocked.map { b in
            let person = connection.name(b.memberId, in: conversation) ?? tr("Somebody in this conversation")
            return switch b.reason {
            case "changed": trf("{who} changed their key", ["who": person])
            case "unusable": trf("{who}'s key did not check out", ["who": person])
            default: trf("{who} has not published a key", ["who": person])
            }
        }
        let base = tr("This conversation cannot be encrypted right now, so whoever runs this server will be able to read what you send, in the clear.")
        return who.isEmpty ? base : "\(base) \(who.joined(separator: ", "))."
    }

    @ViewBuilder private var messages: some View {
        let list = list
        if !(group ? connection.loaded : connection.dmLoaded).contains(conversation.id) && !list.contains(where: { $0.senderId != "system" }) {
            ProgressView().tint(Theme.muted).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if list.isEmpty {
            Text(tr("No messages yet. Say something."))
                .font(Theme.font(15)).lineSpacing(6).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                .onPill().padding(32).frame(maxWidth: .infinity, maxHeight: .infinity)
                .contentShape(Rectangle()).holds(after: themesAfter, enabled: themeable, openThemes)
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    let places = ChatLayout.places(list)
                    let byId = Dictionary((list + (connection.dmParents[conversation.id] ?? [])).map { ($0.messageId, $0) }) { first, _ in first }
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(list.enumerated()), id: \.element.messageId) { index, m in
                            let shown = connection.shown(m, in: conversation)
                            let parent = m.replyTo.flatMap { byId[$0] }.map { Message(conversationId: $0.conversationId, messageId: $0.messageId, senderId: $0.senderId, nickname: connection.name($0.senderId, in: conversation), text: $0.text, files: bubbles ? connection.opened($0.files) : nil).replying($0.replyTo, $0.quote) }
                            VStack(alignment: .leading, spacing: 0) {
                                if index > 0, list[index - 1].importedFrom != nil, m.importedFrom == nil { DayDivider(label: tr("Discord history ends here")) }
                                MessageView(message: shown, place: places[index], connection: connection, parent: parent, named: group, pinned: group && pinned(m.messageId), lit: jump == m.messageId,
                                        themes: openThemes,
                                        jump: { if let id = m.replyTo { shell.jumpTo = Spot(conversation: conversation.id, message: id) } },
                                        reply: m.canReply && connection.dmStates[m.messageId] == nil && may("send_messages") ? { connection.replying[conversation.id] = shown } : nil) { held = $0 }.equatable()
                            }
                            .id(m.messageId)
                            .onAppear { if index == list.count - 1 { atEnd = true }; if index < 5 { connection.olderDm(conversation.id) } }
                            .onDisappear { if index == list.count - 1 { atEnd = false } }
                        }
                        // The space under the newest message, so going to the end shows it too.
                        Color.clear.frame(height: 12).id(ScrollViewProxy.end)
                    }
                    .padding(.top, 12)
                    .background { GlideFinder(glide: glide) }
                }
                .defaultScrollAnchor(.bottom)
                .scrollDismissesKeyboard(.interactively)
                .contentShape(Rectangle())
                .holds(after: themesAfter, enabled: themeable, openThemes)
                .overlay(alignment: .bottomTrailing) {
                    if !atEnd {
                        Button {
                            glide.stop()
                            proxy.toEnd(glide: glide)
                        } label: {
                            IconView(.arrowDownBold, size: 20).frame(width: 44, height: 44).glass(in: Circle())
                        }
                        .buttonStyle(PressScale()).padding(.trailing, 16).padding(.bottom, 12).transition(.opacity)
                        .accessibilityLabel(tr("Go to the newest message"))
                    }
                }
                .animation(.easeOut(duration: 0.15), value: atEnd)
                .modifier(KeepsEnd(atEnd: atEnd) { proxy.scrollTo(ScrollViewProxy.end, anchor: .bottom) })
                .onChange(of: Tail(last: list.last?.messageId, count: list.count)) { old, new in
                    guard new.last != nil, new.last != old.last else { return }
                    // The whole history arriving is no new message: start at its end rather than scroll there.
                    let loaded = new.count > old.count + 3
                    let mine = list.last?.senderId == connection.me
                    if loaded { proxy.scrollTo(ScrollViewProxy.end, anchor: .bottom) }
                    if mine { glide.stop() }
                    if loaded || mine || atEnd { proxy.toEnd(animated: !loaded, glide: glide) }
                }
                .onChange(of: list.reduce(0) { $0 + ($1.reactions?.isEmpty == false ? 1 : 0) }) {
                    if atEnd { withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo(ScrollViewProxy.end, anchor: .bottom) } }
                }
                .onChange(of: shell.jumpTo.flatMap { to in to.conversation == conversation.id && list.contains { $0.messageId == to.message } ? to.message : nil }, initial: true) { _, id in
                    guard let id else { return }
                    (shell.jumpTo, connection.chain) = (nil, nil)
                    // Opening the chat scrolls to its end first.
                    Task { try? await Task.sleep(for: .milliseconds(400)); jump = id }
                }
                .modifier(Jumps(jump: $jump, proxy: proxy))
                .modifier(NeverBlank(glide: glide, proxy: proxy, elsewhere: jump != nil || shell.jumpTo != nil))
                .task(id: "\(list.first?.messageId ?? "") \(list.last?.messageId ?? "")") { shell.fetchCards(connection, list) }
                .modifier(KeepsPlace(first: list.first?.messageId, has: { id in list.contains { $0.messageId == id } }, proxy: proxy))
                .task(id: shell.jumpTo) {
                    guard let to = shell.jumpTo, to.conversation == conversation.id, !group, !list.contains(where: { $0.messageId == to.message }) else { return }
                    connection.refreshDm(conversation.id, through: to.message)
                    try? await Task.sleep(for: .seconds(3))
                    if shell.jumpTo == to { shell.jumpTo = nil; shell.show(tr("That message isn’t there any more")) }
                }
            }
        }
    }
}

extension ServerConnection {
    func name(_ id: String?, in conversation: Conversation) -> String? {
        ([conversation.other].compactMap { $0 } + conversation.members).first { $0.id == id }?.nickname ?? id.flatMap { people[$0]?.name }
    }

    // A message in a DM comes without its sender's name, and its files are sealed.
    func shown(_ m: Message, in conversation: Conversation) -> Message {
        Message(conversationId: m.conversationId, messageId: m.messageId, senderId: m.senderId, nickname: name(m.senderId, in: conversation), text: m.text, sealedNote: m.sealedNote, links: m.links, createdAt: m.createdAt, blocks: m.blocks, files: opened(m.files), reactions: m.reactions).replying(m.replyTo, m.quote).marked(edited: m.edited, sealed: m.sealed, draft: m.draft, imported: m.importedFrom).shared(by: m.sharedBy, as: m.sharedBy.flatMap { name($0, in: conversation) })
    }
}

private struct Tail: Equatable {
    let last: String?
    let count: Int
}

func dmNotice(_ mode: DmMode?, _ conversation: Conversation) -> String? {
    guard let mode else { return nil }
    let peer = conversation.other?.nickname ?? conversation.title
    switch (mode.mode, mode.reason) {
    case ("refused", "not_ready"): return nil
    case ("refused", "peer_left_mls"): return trf("Can't send. {peer}'s app stopped using end-to-end encryption here.", ["peer": peer])
    case ("refused", "server_dropped_mls"): return tr("Can't send. This server stopped supporting end-to-end encryption.")
    case ("refused", _): return tr("Can't send yet. This phone isn't set up for end-to-end encryption here.")
    case ("sealed_v1", _): return trf("Can't send yet. {peer}'s app doesn't use end-to-end encryption here, and this app only sends encrypted.", ["peer": peer])
    default: return nil
    }
}

func sendFailure(_ code: String?) -> String {
    switch code {
    case "peer_unverified": tr("Not sent. Their keys couldn't be checked.")
    case "other_identity": tr("Not sent. This phone needs to be linked to your account's key first.")
    case "waiting_for_welcome": tr("Not sent. This phone isn't in this conversation yet. It's asked to be added, so try again in a bit.")
    default: tr("Not sent.")
    }
}
