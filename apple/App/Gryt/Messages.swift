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
    var dmEntries: [DmEntry] {
        servers.flatMap { server in
            connections[server.host].map { c in c.conversations.map { DmEntry(host: server.host, connection: c, conversation: $0) } } ?? []
        }
        .sorted { ($0.conversation.lastMessageAt ?? "") > ($1.conversation.lastMessageAt ?? "") }
    }

    func serverName(_ host: String) -> String { servers.first { $0.host == host }?.name ?? host }
}

struct MessagesTab: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        ZStack {
            MessagesScreen()
            if let target = shell.openDm, let connection = shell.connections[target.host],
               let server = shell.servers.first(where: { $0.host == target.host }),
               let conversation = connection.conversations.first(where: { $0.id == target.id }) {
                DmScreen(server: server, connection: connection, conversation: conversation)
                    .id("\(target.host) \(target.id)")
                    .transition(.move(edge: .trailing))
            }
        }
        .animation(.easeOut(duration: 0.25), value: shell.openDm)
    }
}

struct MessagesScreen: View {
    @Environment(Shell.self) private var shell
    @State private var query = ""

    var body: some View {
        @Bindable var shell = shell
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("Messages").font(Theme.font(28, 700)).foregroundStyle(Theme.text)
                Spacer()
                if shell.server != nil {
                    GrytButton(title: "New", size: .small, icon: .plus) { shell.newMessageOpen = true }
                        .accessibilityLabel("New message")
                }
            }
            .padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 12)
            Segments(friends: $shell.friendsTab, waiting: shell.friendsWaiting).padding(.horizontal, 16).padding(.bottom, 10)
            SearchField(text: $query, label: shell.friendsTab ? "Find a friend" : "Find a person").padding(.horizontal, 16).padding(.bottom, 4)
            let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
            if shell.friendsTab {
                FriendsList(needle: needle)
            } else {
                chats(needle)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
    }

    @ViewBuilder private func chats(_ needle: String) -> some View {
        let all = shell.dmEntries
        if all.isEmpty {
            Text("No conversations yet. Start one with New, or from somebody in a member list.")
                .font(Theme.font(14)).foregroundStyle(Theme.muted).padding(16)
            Spacer()
        } else {
            let shown = all.filter { needle.isEmpty || $0.conversation.title.lowercased().contains(needle) || shell.serverName($0.host).lowercased().contains(needle) }
            let clashes = Dictionary(grouping: all.filter { $0.conversation.kind != "group" }, by: \.conversation.title).filter { $0.value.count > 1 }.keys
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    SectionLabel(title: "Messages")
                    ForEach(shown) { entry in
                        ConversationRow(entry: entry, serverName: clashes.contains(entry.conversation.title) ? shell.serverName(entry.host) : nil)
                    }
                }
                .padding(.bottom, TabBar.space + 24)
            }
        }
    }
}

struct SectionLabel: View {
    let title: String
    var count: Int?

    var body: some View {
        HStack {
            Text(title).font(Theme.font(13, 600)).foregroundStyle(Theme.muted)
            Spacer()
            if let count { Text("\(count)").font(Theme.font(13)).foregroundStyle(Theme.muted) }
        }
        .padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 6)
    }
}

private struct Segments: View {
    @Binding var friends: Bool
    let waiting: Int

    var body: some View {
        HStack(spacing: 4) {
            segment("Chats", selected: !friends) { friends = false }
            segment("Friends", selected: friends, count: waiting) { friends = true }
        }
        .padding(4)
        .background(Theme.surface, in: Capsule())
        .overlay(Capsule().strokeBorder(Theme.border))
    }

    private func segment(_ title: String, selected: Bool, count: Int = 0, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 6) {
                Text(title).font(Theme.font(14, 500)).foregroundStyle(selected ? Theme.onAccent : Theme.muted)
                if count > 0 {
                    Text("\(count)").font(Theme.font(11, 700)).foregroundStyle(selected ? Theme.accent : Theme.onAccent)
                        .padding(.horizontal, 5).frame(minWidth: 18, minHeight: 18)
                        .background(selected ? Theme.onAccent : Theme.accent, in: Capsule())
                }
            }
            .frame(maxWidth: .infinity, minHeight: 34)
            .background(selected ? Theme.accent : .clear, in: Capsule())
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(count > 0 ? "\(title), \(count) waiting" : title)
        .accessibilityAddTraits(selected ? [.isSelected, .isButton] : .isButton)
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
    guard let iso, let at = ISO8601DateFormatter.lenient(iso) else { return "" }
    let days = Date().timeIntervalSince(at) / 86_400
    if days < 1 { return at.formatted(date: .omitted, time: .shortened) }
    if days < 7 { return at.formatted(.dateTime.weekday(.abbreviated)) }
    return at.formatted(.dateTime.day().month(.abbreviated))
}

extension ISO8601DateFormatter {
    static func lenient(_ text: String) -> Date? {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let d = f.date(from: text) { return d }
        f.formatOptions = [.withInternetDateTime]
        return f.date(from: text)
    }
}

private struct ConversationRow: View {
    @Environment(Shell.self) private var shell
    let entry: DmEntry
    let serverName: String?

    var body: some View {
        let c = entry.conversation
        Button { shell.openDm = DmTarget(host: entry.host, id: c.id) } label: {
            HStack(spacing: 12) {
                Avatar(size: 40, picture: entry.connection.picture(of: c.other?.id))
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(c.title).font(Theme.font(15, 600)).foregroundStyle(Theme.text).lineLimit(1)
                        if let serverName { Text("· \(serverName)").font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1) }
                        Spacer(minLength: 0)
                        Text(shortWhen(c.lastMessageAt)).font(Theme.font(12)).monospacedDigit().foregroundStyle(Theme.muted)
                    }
                    Text(c.kind == "group" ? "\(c.members.count + 1) people" : " ").font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
                }
            }
            .padding(.horizontal, 16).padding(.vertical, 10)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .simultaneousGesture(LongPressGesture().onEnded { _ in if c.kind == "group" { shell.groupSettings = DmTarget(host: entry.host, id: c.id) } })
        .accessibilityLabel(c.title)
        .accessibilityAction(named: "Group settings") { if c.kind == "group" { shell.groupSettings = DmTarget(host: entry.host, id: c.id) } }
    }
}

struct NewMessageSheet: View {
    @Environment(Shell.self) private var shell
    @State private var query = ""
    @State private var settled = false
    @State private var group = false

    var body: some View {
        let people = everyone
        ZStack(alignment: .bottom) {
            Theme.scrim.ignoresSafeArea().onTapGesture { shell.newMessageOpen = false }.accessibilityLabel("Close")
            VStack(alignment: .leading, spacing: 12) {
                if group {
                    NewGroupForm { group = false }
                } else {
                    HStack {
                        Text("New message").font(Theme.font(21, 700)).foregroundStyle(Theme.text)
                        Spacer()
                        if shell.connection != nil { GrytButton(title: "New group", tone: .neutral, size: .small) { group = true } }
                        Button { shell.newMessageOpen = false } label: {
                            IconView(.xBold, size: 18, color: Theme.muted).frame(width: 34, height: 34)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Close")
                    }
                    SearchField(text: $query, label: "Search people")
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
                            let shown = people.filter { needle.isEmpty || $0.member.name.lowercased().contains(needle) || shell.serverName($0.host).lowercased().contains(needle) }
                            if shown.isEmpty {
                                Text(empty(people.isEmpty)).font(Theme.font(13)).foregroundStyle(Theme.muted).padding(.vertical, 8)
                            }
                            ForEach(shown, id: \.key) { person in
                                Button {
                                    shell.newMessageOpen = false
                                    person.connection.startDm(with: person.member.id)
                                } label: {
                                    HStack(spacing: 12) {
                                        Avatar(size: 36, picture: person.member.picture.flatMap(URL.init(string:)))
                                        VStack(alignment: .leading, spacing: 0) {
                                            Text(person.member.name).font(Theme.font(15, 600)).foregroundStyle(Theme.text).lineLimit(1)
                                            Text(place(person)).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
                                        }
                                        Spacer(minLength: 0)
                                    }
                                    .padding(8)
                                    .contentShape(Rectangle())
                                }
                                .buttonStyle(RowPress())
                                .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
                                .accessibilityLabel("Message \(person.member.name) on \(shell.serverName(person.host))")
                            }
                        }
                    }
                    .frame(maxHeight: 340)
                    Text("Somebody on any of your servers. When two people share a name, each shows where.")
                        .font(Theme.font(12)).foregroundStyle(Theme.muted)
                }
            }
            .padding(20)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 26))
            .overlay(RoundedRectangle(cornerRadius: 26).strokeBorder(Theme.border))
            .padding(.horizontal, 14)
            .padding(.bottom, 14)
        }
        .transition(.opacity)
        .task {
            for c in shell.connections.values where c.status == .ready { c.askReachable() }
            try? await Task.sleep(for: .seconds(3))
            settled = true
        }
    }

    private struct Pick {
        let host: String
        let connection: ServerConnection
        let member: Member
        var key: String { "\(host)/\(member.id)" }
    }

    private var answered: Bool {
        settled || shell.connections.values.filter { $0.status == .ready }.allSatisfy { $0.reachable != nil }
    }

    private var everyone: [Pick] {
        guard answered else { return [] }
        return shell.servers.compactMap { s in shell.connections[s.host].map { (s.host, $0) } }.flatMap { host, c in
            c.members.filter { $0.id != c.me && c.me != nil && c.reachable?.contains($0.id) != false }.map { Pick(host: host, connection: c, member: $0) }
        }
        .sorted { ($0.member.name.lowercased(), $0.host) < ($1.member.name.lowercased(), $1.host) }
    }

    private func place(_ person: Pick) -> String {
        let quiet = ["offline": "Offline", "afk": "AFK"][person.member.presence]
        return [shell.serverName(person.host), quiet].compactMap { $0 }.joined(separator: " \u{00b7} ")
    }

    private func empty(_ nobody: Bool) -> String {
        if !answered { return "Finding people…" }
        if !nobody { return "Nobody matches “\(query)”." }
        let others = shell.connections.values.contains { c in c.members.contains { $0.id != c.me } }
        return others ? "Nobody on your servers takes messages from you yet. Add them as a friend first." : "There’s nobody else on your servers yet."
    }
}

struct DmScreen: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    let connection: ServerConnection
    let conversation: Conversation
    @State private var held: Message?
    @State private var infoOpen = false
    @State private var jump: String?

    private func may(_ permission: String) -> Bool { connection.may(conversation.id, permission) }
    private func pinned(_ id: String) -> Bool { connection.pins[conversation.id]?.contains { $0.messageId == id } == true }

    var body: some View {
        VStack(spacing: 0) {
            DmHeader(server: server, connection: connection, conversation: conversation, openInfo: { infoOpen = true })
            ConnectionNotice(connection: connection)
            if let notice {
                VStack(spacing: 8) {
                    Text(notice).font(Theme.font(13)).foregroundStyle(Theme.danger).multilineTextAlignment(.center)
                    ForEach(problem?.actions ?? [], id: \.action) { a in
                        GrytButton(title: a.label, tone: .neutral, size: .small) { act(a.action) }
                    }
                }
                .padding(.vertical, 8).padding(.horizontal, 16).frame(maxWidth: .infinity).background(Theme.surfaceRaised)
            }
            messages
            DmComposer(server: server, connection: connection, conversation: conversation)
        }
        .background(Theme.bg.ignoresSafeArea())
        .overlay { DmInfoSheet(server: server, connection: connection, conversation: conversation, open: $infoOpen) { jump = $0 } }
        .sheet(isPresented: Binding { connection.picking != nil } set: { if !$0 { connection.picking = nil } }) {
            EmojiPicker(connection: connection) { src in if let m = connection.picking { connection.react(m, src, record: true) } }
        }
        .overlay {
            if let held {
                let ours = held.canReply && connection.acknowledged(held.messageId)
                let mine = held.senderId == connection.me
                MessageActions(message: held, picture: connection.picture(of: held.senderId), pinned: pinned(held.messageId),
                               reply: held.canReply && connection.dmStates[held.messageId] == nil && may("send_messages") ? { connection.replying[conversation.id] = held } : nil,
                               edit: ours && mine && !held.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && held.sealed == nil && may("edit_own_messages")
                                   ? { (connection.replying[conversation.id], connection.editing[conversation.id]) = (nil, held) } : nil,
                               report: ours && !mine && (connection.dms[conversation.id] == nil || connection.mlsReports) && may("report_messages") ? { connection.report(held) } : nil,
                               delete: ours && mine && may("delete_own_messages") ? { connection.delete(held) } : nil,
                               close: { self.held = nil },
                               setPinned: ours && group ? { connection.setPinned(held, $0) } : nil,
                               quick: connection.quickReactions,
                               react: ours && may("add_reactions") ? { connection.react(held, $0, record: true) } : nil,
                               more: ours && may("add_reactions") ? { connection.pickEmoji(for: held) } : nil, emoji: connection.emojiPicture)
            }
        }
        .animation(.easeOut(duration: 0.15), value: held?.messageId)
        .onChange(of: held != nil) { _, covered in
            if covered { UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) }
        }
        .onChange(of: conversation.id) { (held, infoOpen) = (nil, false) }
        .alert("Send this without encryption?", isPresented: Binding(get: { connection.held?.conversationId == conversation.id }, set: { _ in }), presenting: connection.held) { _ in
            Button("Send unencrypted", role: .destructive) { connection.sendHeld(true) }
            Button("Cancel", role: .cancel) { connection.sendHeld(false) }
        } message: { held in
            Text(plaintextWarning(held.blocked))
        }
        .task(id: "\(connection.status == .ready) \(connection.mlsReady) \(conversation.id)") {
            guard connection.status == .ready else { return }
            if group { connection.open(conversation.id) } else { connection.openDm(conversation) }
        }
    }

    private var group: Bool { conversation.kind == "group" }

    private var problem: DmNotice? { connection.dmNotices[conversation.id] }
    private var notice: String? { problem?.text ?? dmNotice(connection.dmModes[conversation.id], conversation) }

    private func act(_ action: String) {
        guard action == "remove_devices" else { return connection.dmAsk(conversation.id, action, peer: problem?.peer ?? conversation.title) }
        shell.tab = .you
        shell.youPath = [.devices]
    }

    private func plaintextWarning(_ blocked: [Blocked]) -> String {
        let who = blocked.map { b in
            let person = name(b.memberId) ?? "Somebody in this conversation"
            return switch b.reason {
            case "changed": "\(person) changed their key"
            case "unusable": "\(person)'s key did not check out"
            default: "\(person) has not published a key"
            }
        }
        let base = "This conversation cannot be encrypted right now, so whoever runs this server will be able to read what you send, in the clear."
        return who.isEmpty ? base : "\(base) \(who.joined(separator: ", "))."
    }

    private func name(_ id: String?) -> String? {
        ([conversation.other].compactMap { $0 } + conversation.members).first { $0.id == id }?.nickname
            ?? connection.members.first { $0.id == id }?.name
    }

    @ViewBuilder private var messages: some View {
        let list = (group ? connection.messages : connection.dms)[conversation.id] ?? []
        if !(group ? connection.loaded : connection.dmLoaded).contains(conversation.id) && list.isEmpty {
            ProgressView().tint(Theme.muted).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if list.isEmpty {
            Text("No messages yet. Say something.")
                .font(Theme.font(15)).lineSpacing(6).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                .padding(32).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    let rows = MessageTimes.rows(list)
                    let byId = Dictionary(list.map { ($0.messageId, $0) }) { first, _ in first }
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(list.enumerated()), id: \.element.messageId) { index, m in
                            let state = connection.dmStates[m.messageId]
                            let shown = Message(conversationId: m.conversationId, messageId: m.messageId, senderId: m.senderId, nickname: name(m.senderId), text: m.text, sealedNote: m.sealedNote, links: m.links, createdAt: m.createdAt, files: connection.opened(m.files), reactions: m.reactions).replying(m.replyTo, m.quote).marked(edited: m.edited, sealed: m.sealed, draft: m.draft)
                            let parent = m.replyTo.flatMap { byId[$0] }.map { $0.named(name($0.senderId)) }
                            VStack(alignment: .leading, spacing: 2) {
                                if index > 0, list[index - 1].importedFrom != nil, m.importedFrom == nil { DayDivider(label: "Discord history ends here") }
                                if let day = rows[index].day { DayDivider(label: day, discord: m.importedFrom != nil) }
                                MessageRow(
                                    message: shown,
                                    showHeader: rows[index].header,
                                    picture: connection.picture(of: m.senderId),
                                    mine: m.senderId == connection.me,
                                    connection: connection,
                                    parent: parent,
                                    pinned: group && pinned(m.messageId)
                                ) { if let id = parent?.messageId { withAnimation { proxy.scrollTo(id, anchor: .center) } } }
                                .modifier(SwipeToReply(enabled: m.canReply && state == nil && may("send_messages")) { connection.replying[conversation.id] = shown })
                                .background(jump == m.messageId ? Theme.accent.opacity(0.15) : .clear)
                                .contentShape(Rectangle())
                                .onLongPressGesture { held = shown }
                                .accessibilityAction(named: "Actions") { held = shown }
                                .opacity(state == .sending || state == .waiting ? 0.5 : 1)
                                if case let .failed(code) = state {
                                    HStack(spacing: 8) {
                                        Text(sendFailure(code)).foregroundStyle(Theme.danger)
                                        Button("Try again") { connection.retrySend(m, group: group) }.font(Theme.font(13, 700)).foregroundStyle(Theme.text)
                                        Button("Discard") { connection.discardSend(m.messageId, in: m.conversationId) }.foregroundStyle(Theme.muted)
                                    }
                                    .font(Theme.font(13)).buttonStyle(.plain).padding(.leading, 16 + 52)
                                }
                            }
                            .id(m.messageId)
                        }
                    }
                    .padding(.vertical, 12)
                }
                .defaultScrollAnchor(.bottom)
                .scrollDismissesKeyboard(.interactively)
                .onChange(of: list.last?.messageId) { _, last in
                    if let last { withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo(last, anchor: .bottom) } }
                }
                .onChange(of: jump) { _, id in
                    guard let id else { return }
                    withAnimation { proxy.scrollTo(id, anchor: .center) }
                }
                .task(id: jump) {
                    try? await Task.sleep(for: .seconds(1.5))
                    jump = nil
                }
            }
        }
    }
}

func dmNotice(_ mode: DmMode?, _ conversation: Conversation) -> String? {
    guard let mode else { return nil }
    let peer = conversation.other?.nickname ?? conversation.title
    switch (mode.mode, mode.reason) {
    case ("refused", "not_ready"): return nil
    case ("refused", "peer_left_mls"): return "Can't send. \(peer)'s app stopped using end-to-end encryption here."
    case ("refused", "server_dropped_mls"): return "Can't send. This server stopped supporting end-to-end encryption."
    case ("refused", _): return "Can't send yet. This phone isn't set up for end-to-end encryption here."
    case ("sealed_v1", _): return "Can't send yet. \(peer)'s app doesn't use end-to-end encryption here, and this app only sends encrypted."
    default: return nil
    }
}

func sendFailure(_ code: String?) -> String {
    switch code {
    case "peer_unverified": "Not sent. Their keys couldn't be checked."
    case "other_identity": "Not sent. This phone needs to be linked to your account's key first."
    case "waiting_for_welcome": "Not sent. This phone isn't in this conversation yet. It's asked to be added, so try again in a bit."
    default: "Not sent."
    }
}

private struct DmHeader: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    let connection: ServerConnection
    let conversation: Conversation
    let openInfo: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Button { shell.openDm = nil } label: {
                IconView(.caretLeftBold, size: 20)
                    .frame(width: 40, height: 40)
                    .background(Theme.surfaceRaised, in: Circle())
                    .overlay(Circle().strokeBorder(Theme.border))
            }
            .buttonStyle(PressScale())
            .accessibilityLabel("Back")
            HStack(spacing: 10) {
                Avatar(size: 32, picture: connection.picture(of: conversation.other?.id))
                VStack(alignment: .leading, spacing: 0) {
                    Text(conversation.title).font(Theme.font(17, 700)).foregroundStyle(Theme.text).lineLimit(1)
                    Text(server.name).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .contentShape(Rectangle())
            .onTapGesture(perform: openInfo)
            .accessibilityElement(children: .combine)
            .accessibilityAction(named: "Conversation info", openInfo)
            if conversation.kind == "group" {
                Button { shell.groupSettings = DmTarget(host: server.host, id: conversation.id) } label: {
                    IconView(.dotsThreeVerticalBold, size: 20, color: Theme.muted).frame(width: 40, height: 40).contentShape(Circle())
                }
                .buttonStyle(PressScale())
                .accessibilityLabel("Group settings")
            }
            let ringing = connection.calling?.conversationId == conversation.id
            Button { shell.startCall(connection, conversation) } label: {
                IconView(ringing ? .phoneDisconnectFill : .phoneFill, size: 20)
                    .frame(width: 40, height: 40)
                    .background(ringing ? Theme.accent : Theme.surfaceRaised, in: Circle())
            }
            .buttonStyle(PressScale())
            .accessibilityLabel(ringing ? "Cancel the call" : "Start a call")
        }
        .padding(.top, 4).padding(.bottom, 8).padding(.leading, 8).padding(.trailing, 16)
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
    }
}

private struct DmComposer: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    let connection: ServerConnection
    let conversation: Conversation
    @State private var draft = ""
    @State private var focused = false
    @State private var selection = NSRange(location: 0, length: 0)

    var body: some View {
        let label = editing == nil ? "Message \(conversation.title)" : "Edit your message"
        VStack(spacing: 8) {
            if focused { ComposerTools(text: $draft, selection: $selection, connection: connection, conversationId: conversation.id) }
            if let editing {
                ComposerContext(icon: .pencilSimpleFill, label: "Editing message", quote: editing.quote, cancelLabel: "Stop editing", cancel: stopEditing)
            } else if let parent = connection.replying[conversation.id] {
                ReplyBar(parent: parent) { connection.replying[conversation.id] = nil }
            }
            box(label)
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        .onChange(of: conversation.id, initial: true) { _, id in
            draft = connection.privateDrafts[id] ?? ""
        }
        .onChange(of: draft) { _, text in
            guard editing == nil else { return }
            connection.privateDrafts[conversation.id] = trimmed.isEmpty ? nil : text
        }
        .onChange(of: connection.returned[conversation.id], initial: true) { _, text in
            if let text { (draft, connection.returned[conversation.id]) = (text, nil) }
        }
        .onChange(of: connection.replying[conversation.id]?.messageId) { _, id in
            if id != nil { focused = true }
        }
        .onChange(of: editing?.messageId, initial: true) { _, id in
            if id != nil, let editing {
                (draft, focused) = (editing.draft ?? editing.text, true)
                selection = NSRange(location: draft.utf16.count, length: 0)
            }
        }
    }

    private var editing: Message? { connection.editing[conversation.id] }

    private func stopEditing() {
        (connection.editing[conversation.id], draft) = (nil, connection.privateDrafts[conversation.id] ?? "")
    }

    private func box(_ label: String) -> some View {
        HStack(alignment: .bottom, spacing: 4) {
            ComposerField(text: $draft, selection: $selection, focused: $focused, label: label)
                .overlay(alignment: .leading) {
                    if draft.isEmpty { Text(label).font(Theme.font(16)).foregroundStyle(Theme.muted).allowsHitTesting(false).accessibilityHidden(true) }
                }
                .padding(.horizontal, 12).padding(.vertical, 8)
            if !trimmed.isEmpty {
                Button(action: send) {
                    Group {
                        if editing != nil { IconView(.checkBold, size: 20, color: Theme.onAccent) } else { IconView(.arrowUpBold, size: 18, color: Theme.onAccent) }
                    }
                    .frame(width: 32, height: 32).background(Theme.accent, in: Circle())
                }
                .buttonStyle(PressScale())
                .padding(.bottom, 2)
                .accessibilityLabel(editing != nil ? "Save" : "Send")
            }
        }
        .padding(6)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 28))
        .overlay(RoundedRectangle(cornerRadius: 28).strokeBorder(Theme.border))
    }

    private var trimmed: String { draft.trimmingCharacters(in: .whitespacesAndNewlines) }

    private func send() {
        if let editing {
            connection.edit(editing, trimmed)
            return stopEditing()
        }
        if let notice = dmNotice(connection.dmModes[conversation.id], conversation) {
            return shell.show(notice, "Your message is still in the box.")
        }
        let replyTo = connection.replying[conversation.id]?.messageId
        if conversation.kind == "group" { connection.sendGroup(trimmed, to: conversation.id, replyTo: replyTo) } else { connection.sendDm(trimmed, to: conversation.id, replyTo: replyTo) }
        connection.privateDrafts[conversation.id] = nil
        (draft, connection.replying[conversation.id]) = ("", nil)
    }
}
