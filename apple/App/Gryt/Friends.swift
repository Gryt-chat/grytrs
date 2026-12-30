import Gryt
import SwiftUI

extension Shell {
    var inDm: Bool { tab == .messages && openDm != nil }
}

struct FriendEntry: Identifiable {
    let host: String
    let connection: ServerConnection
    let person: Person
    var id: String { "\(host)/\(person.id)" }
    let name: String
    @MainActor var presence: String? { connection.members.first { $0.id == person.id }?.presence }
}

let presenceLabel = ["in_voice": msg("In Voice"), "online": msg("Online"), "afk": msg("AFK"), "offline": msg("Offline")]

private extension Shell {
    func friendEntries(_ list: (ServerConnection) -> [Person]) -> [FriendEntry] {
        servers.compactMap { s in connections[s.host].map { (s.host, $0) } }
            .flatMap { host, c in list(c).map { p in FriendEntry(host: host, connection: c, person: p, name: p.nickname ?? c.members.first { $0.id == p.id }?.name ?? tr("Somebody")) } }
    }
}

struct RequestsScreen: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        let incoming = shell.friendEntries(\.incoming)
        let unconfirmed = shell.friendEntries(\.unconfirmed)
        FriendsPage(title: tr("Friend requests"), empty: incoming.isEmpty && unconfirmed.isEmpty ? tr("No friend requests.") : nil, back: { shell.requestsOpen = false }) {
            ForEach(incoming) { f in
                request(f, tr("Wants to be friends")) {
                    GrytButton(title: tr("Accept"), size: .small) { f.connection.friend("accept", f.person.id) }
                    GrytButton(title: tr("Decline"), tone: .neutral, size: .small) { f.connection.friend("decline", f.person.id) }
                }
            }
            ForEach(unconfirmed) { f in
                request(f, tr("The server says you’re friends. Until you add them here, they can’t call you on this phone.")) {
                    GrytButton(title: tr("Add"), size: .small) { f.connection.confirmFriend(f.person.id) }
                    GrytButton(title: tr("Remove"), tone: .neutral, size: .small) { f.connection.friend("remove", f.person.id) }
                }
            }
        }
    }

    private func request(_ f: FriendEntry, _ line: String, @ViewBuilder actions: () -> some View) -> some View {
        AskRow(entry: f) { Text(line).font(Theme.font(13)).foregroundStyle(Theme.muted) } actions: { actions() }
    }
}

struct MessageRequestsScreen: View {
    private struct Waiting: Identifiable {
        let from: FriendEntry
        let request: MessageRequest
        var id: String { "\(from.host)/\(request.id)" }
    }

    @Environment(Shell.self) private var shell
    @State private var held: Waiting?

    var body: some View {
        let waiting = shell.servers.compactMap { s in shell.connections[s.host].map { (s.host, $0) } }.flatMap { host, c in
            c.messageRequests.map { Waiting(from: FriendEntry(host: host, connection: c, person: $0.person, name: $0.person.nickname ?? tr("Somebody")), request: $0) }
        }
        FriendsPage(title: tr("Message requests"), empty: waiting.isEmpty ? tr("No message requests.") : nil, back: { shell.messageRequestsOpen = false }) {
            ForEach(waiting) { w in row(w).contentShape(Rectangle()).holds { held = w } }
        }
        .onChange(of: shell.openDm) { if shell.openDm != nil { shell.messageRequestsOpen = false } }
        .confirmationDialog(held?.from.name ?? "", isPresented: Binding(get: { held != nil }, set: { if !$0 { held = nil } }), titleVisibility: .visible, presenting: held) { w in
            Button(tr("Accept")) { w.from.connection.answer(w.request, accept: true) }
            Button(tr("Delete")) { w.from.connection.answer(w.request, accept: false) }
            if !w.request.group { Button(tr("Block"), role: .destructive) { w.from.connection.ask(.block(serverUserId: w.request.person.id)) } }
            Button(tr("Cancel"), role: .cancel) {}
        }
    }

    private func row(_ w: Waiting) -> some View {
        AskRow(entry: w.from) {
            if let text = w.request.text { EmojiText(text, size: 15).font(Theme.font(15)).foregroundStyle(Theme.text).lineLimit(8) }
        } actions: {
            GrytButton(title: tr("Accept"), size: .small) { w.from.connection.answer(w.request, accept: true) }
            GrytButton(title: tr("Delete"), tone: .neutral, size: .small) { w.from.connection.answer(w.request, accept: false) }
        }
        .accessibilityActions { if !w.request.group { Button(tr("Block")) { w.from.connection.ask(.block(serverUserId: w.request.person.id)) } } }
    }
}

// Somebody asking for something: who, on which server, what, and the answers.
private struct AskRow<Line: View, Actions: View>: View {
    @Environment(Shell.self) private var shell
    let entry: FriendEntry
    @ViewBuilder let line: Line
    @ViewBuilder let actions: Actions

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            FriendFace(entry: entry) {
                HStack(spacing: 5) {
                    ServerIcon(server: JoinedServer(host: entry.host, name: shell.serverName(entry.host), secure: entry.connection.server.secure), size: 14)
                    Text(shell.serverName(entry.host)).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
                }
            }
            line.padding(.leading, 52)
            HStack(spacing: 8) { actions }.padding(.leading, 52)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 16).padding(.vertical, 8)
    }
}

// Who you've blocked, on every server you're on.
struct BlockedPeople: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        let blocked = shell.friendEntries(\.blocked)
        if !blocked.isEmpty {
            YouGroup(tr("Blocked")) {
                ForEach(blocked) { b in
                    HStack(spacing: 12) {
                        FriendFace(entry: b) { Text(shell.serverName(b.host)).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1) }
                        Spacer(minLength: 0)
                        GrytButton(title: tr("Unblock"), tone: .neutral, size: .small) { b.connection.ask(.unblock(serverUserId: b.person.id)) }
                            .accessibilityLabel(trf("Unblock {name}", ["name": b.name]))
                    }
                    .padding(.horizontal, 16).padding(.vertical, 10)
                }
            }
        }
    }
}

// The rows over your chats while somebody waits for an answer.
struct AskEntries: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        entry(.chatsTeardropFill, tr("Message requests"), shell.messagesAsked) { shell.messageRequestsOpen = true }
        entry(.userPlusFill, tr("Friend requests"), shell.friendsAsked) { shell.requestsOpen = true }
    }

    @ViewBuilder private func entry(_ icon: Icon, _ title: String, _ count: Int, _ open: @escaping () -> Void) -> some View {
        if count > 0 {
            Button(action: open) {
                ListLine(title: title) {
                    IconView(icon, size: 22, color: Theme.muted).frame(width: 56, height: 56).background(Theme.text.opacity(0.07), in: Circle())
                } tail: {
                    Text(verbatim: "\(count)").font(Theme.font(13, 700)).monospacedDigit().foregroundStyle(Theme.text)
                        .padding(.horizontal, 7).frame(minWidth: 22, minHeight: 22).background(Theme.text.opacity(0.07), in: Capsule())
                }
            }
            .buttonStyle(RowPress())
            .accessibilityElement(children: .combine)
        }
    }
}

extension Shell {
    var messagesAsked: Int { connections.values.reduce(0) { $0 + $1.messageRequests.count } }
    var friendsAsked: Int { connections.values.reduce(0) { $0 + $1.incoming.count + $1.unconfirmed.count } }
    var asked: Bool { messagesAsked + friendsAsked > 0 }

    // Friends with no chat in the list, who's around first. A chat you hid counts as none.
    func friends(without listed: [DmEntry]) -> [FriendEntry] {
        let written = Set(listed.filter { $0.conversation.kind != "group" }.compactMap { e in e.conversation.other.map { "\(e.host)/\($0.id)" } })
        let rank = ["in_voice": 0, "online": 1, "afk": 2]
        return friendEntries(\.friends).filter { !written.contains($0.id) }
            .map { (rank[$0.presence ?? ""] ?? 3, $0.name.lowercased(), $0) }.sorted { ($0.0, $0.1, $0.2.id) < ($1.0, $1.1, $1.2.id) }.map(\.2)
    }
}

struct FriendRow: View {
    @Environment(Shell.self) private var shell
    let entry: FriendEntry
    let server: Bool
    @State private var removing = false

    var body: some View {
        let f = entry, status = f.presence.flatMap { presenceLabel[$0].map(tr) } ?? shell.serverName(f.host)
        Button { f.connection.startDm(with: f.person.id) } label: {
            ListLine(title: f.name, server: server ? shell.serverName(f.host) : nil, line: status) {
                Avatar(size: 56, picture: f.connection.picture(of: f.person.id)).presenceDot(f.presence)
            } tail: {}
        }
        .buttonStyle(TapOnly())
        .holds { removing = true }
        .environment(\.emojiServer, f.connection)
        .accessibilityElement(children: .ignore).accessibilityAddTraits(.isButton)
        .accessibilityLabel("\(f.name), \(status)")
        .accessibilityAction { f.connection.startDm(with: f.person.id) }
        .accessibilityAction(named: tr("Remove friend")) { removing = true }
        .confirmationDialog(f.name, isPresented: $removing, titleVisibility: .visible) {
            Button(tr("Remove friend"), role: .destructive) { f.connection.friend("remove", f.person.id) }
            Button(tr("Cancel"), role: .cancel) {}
        }
    }
}

struct FriendStep: Identifiable {
    let icon: Icon
    let label: String
    let run: () -> Void
    var id: String { label }
}

extension ServerConnection {
    // What you can do about being friends with somebody who isn't yet.
    func friendSteps(_ id: String) -> [FriendStep] {
        let has = { (list: [Person]) in list.contains { $0.id == id } }
        if has(friends) { return [] }
        if has(unconfirmed) { return [FriendStep(icon: .userPlusFill, label: tr("Add friend")) { self.confirmFriend(id) }] }
        if has(outgoing) { return [FriendStep(icon: .clockFill, label: tr("Cancel friend request")) { self.friend("cancel", id) }] }
        if has(incoming) {
            return [FriendStep(icon: .checkBold, label: tr("Accept friend request")) { self.friend("accept", id) }, FriendStep(icon: .xBold, label: tr("Decline friend request")) { self.friend("decline", id) }]
        }
        return [FriendStep(icon: .userPlusFill, label: tr("Add friend")) { self.friend("request", id) }]
    }
}

@MainActor func presenceColor(_ presence: String?) -> Color {
    switch presence {
    case "in_voice": Theme.accent
    case "afk": Theme.warning
    case "offline": Theme.muted
    default: Theme.success
    }
}

extension View {
    func presenceDot(_ presence: String?) -> some View {
        overlay(alignment: .bottomTrailing) {
            if let presence { Circle().fill(presenceColor(presence)).frame(width: 10, height: 10).padding(3).background(Theme.bg, in: Circle()).offset(x: 1, y: 1) }
        }
    }
}

private struct FriendsPage<Rows: View>: View {
    let title: String
    let empty: String?
    let back: () -> Void
    @ViewBuilder let rows: Rows

    var body: some View {
        VStack(spacing: 0) {
            PageHeader(title: title, back: back)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    rows
                    if let empty { Text(empty).font(Theme.font(14)).foregroundStyle(Theme.muted).padding(16) }
                }
                .padding(.bottom, TabBar.space + 24)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
    }
}

private struct FriendFace<Line: View>: View {
    let entry: FriendEntry
    @ViewBuilder let line: Line

    var body: some View {
        HStack(spacing: 12) {
            Avatar(size: 40, picture: entry.connection.picture(of: entry.person.id))
            VStack(alignment: .leading, spacing: 0) {
                Text(entry.name).font(Theme.font(15, 600)).foregroundStyle(Theme.text).lineLimit(1)
                line
            }
        }
    }
}

struct MemberMenu: ViewModifier {
    @Environment(Shell.self) private var shell
    @Binding var held: Member?
    // The active server's, unless the member is in a conversation on another one.
    var on: ServerConnection?
    @State private var shown: Member?
    @State private var moderating: Moderating?

    private var connection: ServerConnection? { on ?? shell.connection }

    func body(content: Content) -> some View {
        content.sheet(isPresented: Binding { shown != nil } set: { if !$0 { close() } }) {
            if let shown, let connection { menu(shown, connection) }
        }
        .sheet(item: $moderating) { target in if let connection { ModerationSheet(connection: connection, target: target) } }
        .onChange(of: held) {
            guard let held else { return }
            guard held.id != connection?.me else { return close() }
            connection?.ask(.memberActions(serverUserId: held.id))
            Task {
                try? await Task.sleep(for: .milliseconds(500))
                if self.held == held, shown == nil { shown = held }
            }
        }
        .onChange(of: connection?.memberActions?.id) { if let held, held.id == connection?.memberActions?.id { shown = held } }
    }

    private func close() { (shown, held) = (nil, nil) }

    private func menu(_ member: Member, _ c: ServerConnection) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            EmojiText(member.name, size: 20).font(Theme.font(20, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
            VStack(spacing: 1) {
                if on == nil {
                    Button(tr("Message")) {
                        shell.membersOpen = false
                        c.startDm(with: member.id)
                    }
                }
                ForEach(c.friendSteps(member.id)) { step in Button(step.label, action: step.run) }
                if (c.friends + c.unconfirmed).contains(where: { $0.id == member.id }) {
                    Button(tr("Remove friend"), role: .destructive) { c.friend("remove", member.id) }
                }
                if c.blocked.contains(where: { $0.id == member.id }) {
                    Button(tr("Unblock")) { c.ask(.unblock(serverUserId: member.id)) }
                } else {
                    Button(tr("Block"), role: .destructive) { c.ask(.block(serverUserId: member.id)) }
                }
                MemberModeration(connection: c, member: member, moderating: $moderating)
            }
            .buttonStyle(MenuRow(close: close))
            .background(Theme.border).clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
        }
        .padding(.horizontal, 16).padding(.top, 20).padding(.bottom, 16)
        .sheetLook()
    }
}

// Closed first: iOS shows one sheet at a time, and some of these open another.
private struct MenuRow: PrimitiveButtonStyle {
    let close: () -> Void

    func makeBody(configuration: Configuration) -> some View {
        Button { close(); configuration.trigger() } label: {
            configuration.label.font(Theme.font(16)).foregroundStyle(configuration.role == .destructive ? Theme.dangerText : Theme.text)
                .frame(maxWidth: .infinity, minHeight: 50, alignment: .leading).padding(.horizontal, 16).contentShape(Rectangle())
        }
        .buttonStyle(RowPress()).background(Theme.surfaceRaised)
    }
}
