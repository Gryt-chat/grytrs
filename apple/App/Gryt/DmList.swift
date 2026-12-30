import Gryt
import SwiftUI

func shortAgo(_ iso: String?, now: Date = .now) -> String {
    guard let iso, let at = MessageTimes.parse(iso) else { return "" }
    let minutes = Int(max(0, now.timeIntervalSince(at)) / 60)
    switch minutes {
    case 0: return tr("now")
    case ..<60: return trf("{count}m", ["count": minutes])
    case ..<1440: return trf("{count}h", ["count": minutes / 60])
    case ..<10080: return trf("{count}d", ["count": minutes / 1440])
    default: return trf("{count}w", ["count": minutes / 10080])
    }
}

struct DmRows {
    var pinned: [DmEntry] = []
    var rest: [DmEntry] = []
}

extension Shell {
    // Pins in the order they were made, and hidden ones left out until somebody writes.
    static func rows(_ all: [DmEntry], pins: [String], hidden: [String: String]) -> DmRows {
        let shown = all.filter { ($0.conversation.kind == "group" || $0.conversation.lastMessageAt != nil) && (hidden[$0.id] == nil || hidden[$0.id]! < ($0.conversation.lastMessageAt ?? "")) }
        return DmRows(pinned: pins.compactMap { id in shown.first { $0.id == id } }, rest: shown.filter { !pins.contains($0.id) })
    }

    func unread(_ entry: DmEntry) -> Bool {
        unreadDms.contains(entry.id) || (entry.connection.unread.unread[entry.conversation.id] ?? 0) > 0
            || inboxUnread(entry.host, entry.conversation.id)
    }

    var dmsWaiting: Int { allDms.count { !muted($0) && unread($0) } }

    func muted(_ entry: DmEntry) -> Bool { notify?.level(entry.host, entry.conversation.id) == "none" }

    func readDm(_ target: DmTarget) {
        let key = "\(target.host)/\(target.id)"
        if unreadDms.contains(key) { unreadDms.removeAll { $0 == key } }
        if connections[target.host]?.unread.unread[target.id] != nil { connections[target.host]?.markRead(target.id) }
        readInbox(target.host, target.id)
    }
}

struct MessagesScreen: View {
    @Environment(Shell.self) private var shell
    @State private var query = ""
    @FocusState private var typing: Bool

    var body: some View {
        let searching = typing || !query.isEmpty
        VStack(spacing: 0) {
            if !searching {
                ZStack {
                    EmojiText(shell.shownName ?? tr("Messages"), size: 20).font(Theme.font(20, 700)).foregroundStyle(Theme.text).lineLimit(1).padding(.horizontal, 56).accessibilityAddTraits(.isHeader)
                    HStack {
                        Spacer()
                        HeaderButton(icon: .plusBold, label: tr("New message")) { shell.server == nil ? shell.show(tr("Join a server first"), tr("People you can write to are on your servers.")) : (shell.newMessageOpen = true) }
                    }
                }
                .padding(.horizontal, 16).frame(height: TabHeader.height)
            }
            HStack(spacing: 12) {
                SearchPill(text: $query, label: tr("Search")).focused($typing)
                if searching {
                    Button(tr("Cancel")) { query = ""; typing = false }.font(Theme.font(16)).foregroundStyle(Theme.text).buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 16).padding(.top, searching ? 8 : 0).padding(.bottom, 6)
            if searching { DmResults(query: query.trimmingCharacters(in: .whitespaces)) { typing = false } } else { list }
        }
        .animation(.easeOut(duration: 0.2), value: searching)
        .background(Theme.bg.ignoresSafeArea())
        .onChange(of: shell.tab) { if shell.tab != .messages { (query, typing) = ("", false) } }
    }

    private var list: some View {
        let all = shell.dmEntries
        let rows = Shell.rows(all, pins: shell.pinnedDms, hidden: shell.hiddenDms)
        let friends = shell.friends(without: rows.pinned + rows.rest)
        let names = Dictionary(grouping: all.filter { $0.conversation.kind != "group" }, by: \.conversation.title).filter { $0.value.count > 1 }.keys
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                let empty = rows.pinned.isEmpty && rows.rest.isEmpty
                if !empty || friends.isEmpty || shell.asked { heading(tr("Messages")) }
                AskEntries()
                if empty && friends.isEmpty {
                    Text(tr("No conversations yet.")).font(Theme.font(14)).foregroundStyle(Theme.muted).padding(16)
                }
                ForEach(rows.pinned + rows.rest) { entry in
                    ChatRow(entry: entry, server: names.contains(entry.conversation.title), pinned: shell.pinnedDms.contains(entry.id)) { shell.heldDm = HeldRow(entry: entry, frame: $0) }
                }
                if !friends.isEmpty {
                    heading(tr("Friends"))
                    ForEach(friends) { f in FriendRow(entry: f, server: names.contains(f.name) || friends.contains { $0.name == f.name && $0.id != f.id }) }
                }
            }
            .padding(.bottom, TabBar.space + 24)
        }
    }

    private func heading(_ title: String) -> some View {
        Text(title).font(Theme.font(17, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
            .padding(.horizontal, 16).padding(.top, 14).padding(.bottom, 8)
    }
}

struct HeldRow {
    let entry: DmEntry
    let frame: CGRect
}

// The held chat lifts off the list, with what you can do under it.
struct ChatRowMenu: View {
    @Environment(Shell.self) private var shell
    let row: HeldRow

    var body: some View {
        let e = row.entry, group = e.conversation.kind == "group"
        let (unread, pinned, muted) = (shell.unread(e), shell.pinnedDms.contains(e.id), shell.muted(e))
        let actions: [DmAction] = [
            unread ? DmAction(icon: .checkCircleFill, label: tr("Mark as read")) { shell.readDm(DmTarget(host: e.host, id: e.conversation.id)) }
                : DmAction(icon: .chatCircleDotsFill, label: tr("Mark as unread")) { shell.unreadDms.append(e.id) },
            DmAction(icon: pinned ? .pushPinSlashFill : .pushPinFill, label: pinned ? tr("Unpin") : tr("Pin")) {
                if pinned { shell.pinnedDms.removeAll { $0 == e.id } } else { shell.pinnedDms.append(e.id) }
            },
            DmAction(icon: muted ? .bellFill : .bellSlashFill, label: muted ? tr("Unmute") : tr("Mute")) {
                shell.setNotify(.notifyConversation(host: e.host, id: e.conversation.id, level: muted ? nil : "none"))
            },
            group ? DmAction(icon: .usersThreeFill, label: tr("Group settings")) { shell.groupSettings = DmTarget(host: e.host, id: e.conversation.id) } : nil,
            DmAction(icon: .eyeSlashFill, label: tr("Hide"), danger: true) {
                shell.hiddenDms[e.id] = e.conversation.lastMessageAt ?? ""
                shell.show(tr("Hidden on this phone"), tr("It comes back when either of you writes. Search finds it too."))
            },
        ].compactMap { $0 }
        return HoldLift(frame: row.frame, actions: actions) { shell.heldDm = nil } held: {
            ChatRow(entry: e, server: false, pinned: pinned)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: 18)).padding(.horizontal, 10)
        }
    }
}

struct SearchPill: View {
    @Binding var text: String
    let label: String

    var body: some View {
        HStack(spacing: 10) {
            IconView(.magnifyingGlassBold, size: 18, color: Theme.muted)
            TextField("", text: $text, prompt: Text(label).foregroundStyle(Theme.muted))
                .font(Theme.font(16)).foregroundStyle(Theme.text).autocorrectionDisabled().submitLabel(.search).accessibilityLabel(label)
        }
        .padding(.horizontal, 16).frame(height: 44)
        .background(Theme.text.opacity(0.07), in: Capsule())
    }
}

struct DmFace: View {
    let connection: ServerConnection
    let conversation: Conversation
    var size: CGFloat = 56

    var body: some View {
        if conversation.kind == "group", conversation.members.count > 1 {
            Faces(pictures: conversation.members.prefix(2).map { connection.picture(of: $0.id) }, size: size)
        } else {
            Faces(pictures: [connection.picture(of: conversation.other?.id ?? conversation.members.first?.id)], size: size)
        }
    }
}

// One person's picture, or two overlapping.
struct Faces: View {
    let pictures: [URL?]
    var size: CGFloat = 56

    var body: some View {
        if pictures.count > 1 {
            let small = size * 0.68
            ZStack {
                Avatar(size: small, picture: pictures[0]).frame(width: size, height: size, alignment: .topLeading)
                Avatar(size: small, picture: pictures[1]).padding(2).background(Theme.bg, in: Circle()).frame(width: size, height: size, alignment: .bottomTrailing)
            }
        } else {
            Avatar(size: size, picture: pictures.first ?? nil)
        }
    }
}

// One row of the list: a face, a name with a line under it, and what's marked at the end.
struct ListLine<Face: View, Tail: View>: View {
    let title: String
    var server: String?
    var line = ""
    var when = ""
    var unread = false
    @ViewBuilder let face: Face
    @ViewBuilder let tail: Tail

    var body: some View {
        HStack(spacing: 12) {
            face
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    EmojiText(title, size: 16).font(Theme.font(16, unread ? 700 : 500)).foregroundStyle(Theme.text).lineLimit(1)
                    if let server { Text("· \(server)").font(Theme.font(14)).foregroundStyle(Theme.muted).lineLimit(1) }
                }
                if !line.isEmpty || !when.isEmpty {
                    HStack(spacing: 4) {
                        if !line.isEmpty { EmojiText(line, size: 14.5).lineLimit(1) }
                        if !when.isEmpty { Text(verbatim: line.isEmpty ? when : "· \(when)").monospacedDigit().foregroundStyle(Theme.muted).fixedSize() }
                    }
                    .font(Theme.font(14.5, unread ? 600 : 400)).foregroundStyle(unread ? Theme.text : Theme.muted)
                }
            }
            Spacer(minLength: 0)
            tail
        }
        .padding(.horizontal, 16).padding(.vertical, 8)
        .contentShape(Rectangle())
    }
}

struct ChatRow: View {
    @Environment(Shell.self) private var shell
    let entry: DmEntry
    let server: Bool
    let pinned: Bool
    var hold: ((CGRect) -> Void)?
    @State private var frame = CGRect.zero

    var body: some View {
        let c = entry.conversation
        let muted = shell.muted(entry), unread = !muted && shell.unread(entry)
        let line = c.preview.flatMap { $0.isEmpty ? nil : $0.withoutMentionMarkup } ?? (c.kind == "group" ? trn(c.members.count + 1, "{count} person", "{count} people") : "")
        let when = shortAgo(c.lastMessageAt)
        let presence = c.kind == "group" ? nil : entry.connection.members.first { $0.id == c.other?.id }?.presence
        Button { if !shell.newMessageOpen { shell.openDm = DmTarget(host: entry.host, id: c.id) } } label: {
            ListLine(title: c.title, server: server ? shell.serverName(entry.host) : nil, line: line, when: when, unread: unread) {
                DmFace(connection: entry.connection, conversation: c).presenceDot(presence)
            } tail: {
                if muted { IconView(.bellSlashFill, size: 16, color: Theme.muted) }
                if pinned { IconView(.pushPinFill, size: 16, color: Theme.muted) }
                if unread { Circle().fill(Theme.accent).frame(width: 9, height: 9) }
            }
        }
        .buttonStyle(TapOnly())
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame = $0 }
        .holds(enabled: hold != nil) { hold?(frame) }
        .accessibilityElement(children: .ignore).accessibilityAddTraits(.isButton)
        .accessibilityLabel([c.title, unread ? tr("unread") : nil, presence.flatMap { presenceLabel[$0].map(tr) }, line, when].compactMap { $0 }.joined(separator: ", "))
        .accessibilityAction { shell.openDm = DmTarget(host: entry.host, id: c.id) }
        .accessibilityAction(named: tr("More")) { hold?(frame) }
        .environment(\.emojiServer, entry.connection)
    }
}

struct PersonPick: Identifiable {
    let host: String
    let connection: ServerConnection
    let id: String
    let name: String
    var key: String { "\(host)/\(id)" }
}

extension Shell {
    // Everybody you can write to: friends first, then the ones you've written with, then the rest by name.
    var people: [PersonPick] {
        let written = Dictionary(dmEntries.filter { $0.conversation.kind != "group" }.enumerated().compactMap { i, e in e.conversation.other.map { ("\(e.host)/\($0.id)", i) } }) { a, _ in a }
        return servers.compactMap { s in connections[s.host].map { (s.host, $0) } }.flatMap { host, c -> [(Int, Int, String, PersonPick)] in
            let friends = Set(c.friends.map(\.id))
            return c.members.filter { $0.id != c.me && c.me != nil && (c.reachable?.contains($0.id) != false || friends.contains($0.id)) }.map { m in
                (friends.contains(m.id) ? 0 : 1, written["\(host)/\(m.id)"] ?? .max, m.name.lowercased(), PersonPick(host: host, connection: c, id: m.id, name: m.name))
            }
        }
        .sorted { ($0.0, $0.1, $0.2, $0.3.host) < ($1.0, $1.1, $1.2, $1.3.host) }
        .map(\.3)
    }

    func askReachable() {
        for c in connections.values where c.status == .ready { c.askReachable() }
    }
}

struct PersonRow: View {
    @Environment(Shell.self) private var shell
    let person: PersonPick
    var picked: Bool?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 14) {
                Avatar(size: 46, picture: person.connection.picture(of: person.id))
                VStack(alignment: .leading, spacing: 1) {
                    EmojiText(person.name, size: 16).environment(\.emojiServer, person.connection).font(Theme.font(16, 600)).foregroundStyle(Theme.text).lineLimit(1)
                    Text(shell.serverName(person.host)).font(Theme.font(14)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
                if let picked {
                    Circle().fill(picked ? Theme.accent : .clear).overlay(Circle().strokeBorder(picked ? .clear : Theme.muted, lineWidth: 2))
                        .overlay { if picked { IconView(.checkBold, size: 14, color: Theme.onAccent) } }
                        .frame(width: 26, height: 26)
                }
            }
            .padding(.horizontal, 16).padding(.vertical, 9).contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityLabel(trf("{name} on {server}", ["name": person.name, "server": shell.serverName(person.host)]))
        .accessibilityAddTraits(picked == true ? [.isSelected, .isButton] : .isButton)
    }
}

struct ListTitle: View {
    let title: String

    var body: some View {
        Text(title).font(Theme.font(17, 700)).foregroundStyle(Theme.text).padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 6).accessibilityAddTraits(.isHeader)
    }
}

// Friends and the people you write with before you type, then chats, people and the messages on this phone.
private struct DmResults: View {
    @Environment(Shell.self) private var shell
    let query: String
    let done: () -> Void

    // A message in a chat on this phone, or in a channel on one of the servers.
    private struct Hit: Identifiable {
        let host: String, connection: ServerConnection, spot: Spot, title: String, sender: String?, text: String, at: String
        var chat: DmEntry?
        var id: String { "\(host)/\(spot.message)" }
    }

    private func found(_ server: JoinedServer, _ chats: [String: DmEntry]) -> [Hit] {
        guard let c = shell.connections[server.host] else { return [] }
        func name(_ id: String, _ known: String? = nil) -> String? { id == c.me ? tr("You") : c.members.first { $0.id == id }?.name ?? known }
        let direct = c.dmHits.query != query ? [] : c.dmHits.hits.compactMap { h in
            chats["\(server.host)/\(h.conversationId)"].map { e in
                Hit(host: server.host, connection: c, spot: Spot(conversation: h.conversationId, message: h.messageId), title: e.conversation.title, sender: h.senderId == c.me || e.conversation.kind == "group" ? name(h.senderId) : nil, text: h.text, at: h.createdAt, chat: e)
            }
        }
        let hits = c.searchAnswer == nil || c.searched != query ? [] : c.searchAnswer!.hits
        return direct + hits.compactMap { h in
            guard h.senderId != "system", !c.blocked.contains(where: { $0.id == h.senderId }), let channel = c.channels.first(where: { $0.id == h.conversationId }) else { return nil }
            return Hit(host: server.host, connection: c, spot: Spot(conversation: h.conversationId, message: h.messageId, thread: h.threadId), title: channel.name, sender: name(h.senderId, h.name), text: h.snippet.isEmpty ? tr("Attachment") : h.snippet, at: h.createdAt)
        }
    }

    var body: some View {
        let needle = query.lowercased()
        let chats = needle.isEmpty ? [] : shell.dmEntries.filter { $0.conversation.title.lowercased().contains(needle) }
        let written = Set(chats.compactMap { e in e.conversation.other.map { "\(e.host)/\($0.id)" } })
        let people = shell.people.filter { needle.isEmpty || $0.name.lowercased().contains(needle) && !written.contains($0.key) }
        let entries = Dictionary(shell.dmEntries.map { ($0.id, $0) }) { a, _ in a }
        let hits = needle.isEmpty ? [] : shell.servers.flatMap { found($0, entries) }.sorted { $0.at > $1.at }
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if !chats.isEmpty { ListTitle(title: tr("Chats")) }
                ForEach(chats) { ChatRow(entry: $0, server: true, pinned: false).simultaneousGesture(TapGesture().onEnded(done)) }
                if !people.isEmpty { ListTitle(title: needle.isEmpty ? tr("Suggested") : tr("People")) }
                ForEach(people, id: \.key) { p in PersonRow(person: p) { done(); p.connection.startDm(with: p.id) } }
                if !hits.isEmpty { ListTitle(title: tr("Messages")) }
                ForEach(hits) { h in message(h) }
                if chats.isEmpty && people.isEmpty && hits.isEmpty {
                    Text(needle.isEmpty ? tr("Search your chats, people and messages.") : trf("Nothing matches “{query}”.", ["query": query])).font(Theme.font(14)).foregroundStyle(Theme.muted).padding(16)
                }
            }
            .padding(.bottom, TabBar.space + 24)
        }
        .scrollDismissesKeyboard(.immediately)
        .task { shell.askReachable() }
        .task(id: query) {
            try? await Task.sleep(for: .milliseconds(200))
            if !Task.isCancelled { shell.connections.values.forEach { $0.findDms(query); $0.search(query) } }
        }
    }

    private func message(_ h: Hit) -> some View {
        Button {
            done()
            shell.open(h.host, h.spot.conversation, at: h.spot, channel: h.chat == nil)
        } label: {
            HStack(spacing: 12) {
                if let chat = h.chat {
                    DmFace(connection: h.connection, conversation: chat.conversation, size: 46)
                } else if let server = shell.servers.first(where: { $0.host == h.host }) {
                    ServerIcon(server: server, size: 46)
                }
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        EmojiText(h.title, size: 16).font(Theme.font(16, 600)).foregroundStyle(Theme.text).lineLimit(1)
                        if h.chat == nil { Text(verbatim: "· \(shell.serverName(h.host))").font(Theme.font(14)).foregroundStyle(Theme.muted).lineLimit(1) }
                        Spacer(minLength: 0)
                        Text(shortAgo(h.at)).font(Theme.font(13)).monospacedDigit().foregroundStyle(Theme.muted)
                    }
                    EmojiText(AttributedString(h.sender.map { "\($0): " } ?? "") + Self.marked(h.text), size: 14.5).font(Theme.font(14.5)).foregroundStyle(Theme.muted).lineLimit(2)
                }
            }
            .padding(.horizontal, 16).padding(.vertical, 8).contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .environment(\.emojiServer, h.connection)
    }

    static func marked(_ text: String) -> AttributedString {
        let parts = text.split(separator: "\u{2}", maxSplits: 1, omittingEmptySubsequences: false)
        guard parts.count == 2 else { return AttributedString(text) }
        let rest = parts[1].split(separator: "\u{3}", maxSplits: 1, omittingEmptySubsequences: false)
        var hit = AttributedString(rest[0])
        (hit.font, hit.foregroundColor) = (Theme.font(14.5, 700), Theme.text)
        return AttributedString(parts[0]) + hit + AttributedString(rest.count > 1 ? rest[1] : "")
    }
}
