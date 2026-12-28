import Gryt
import SwiftUI

extension Shell {
    var inDm: Bool { tab == .messages && openDm != nil }
}

private struct FriendEntry: Identifiable {
    let host: String
    let connection: ServerConnection
    let person: Person
    var id: String { "\(host)/\(person.id)" }
    let name: String
}

private let statusLabel = ["in_voice": msg("In Voice"), "online": msg("Online"), "afk": msg("AFK"), "offline": msg("Offline")]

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

struct FriendsScreen: View {
    @Environment(Shell.self) private var shell
    @State private var removing: FriendEntry?

    var body: some View {
        let friends = shell.friendEntries(\.friends)
        FriendsPage(title: tr("Friends"), empty: friends.isEmpty ? tr("No friends yet. Hold somebody’s name in a member list to add them.") : nil, back: { shell.friendsOpen = false }) {
            ForEach(friends) { friend($0) }
        }
        // Starting a chat from here opens it under this page.
        .onChange(of: shell.openDm) { if shell.openDm != nil { shell.friendsOpen = false } }
        .confirmationDialog(removing?.name ?? "", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }), titleVisibility: .visible, presenting: removing) { f in
            Button(tr("Remove friend"), role: .destructive) { f.connection.friend("remove", f.person.id) }
            Button(tr("Cancel"), role: .cancel) {}
        }
    }

    private func friend(_ f: FriendEntry) -> some View {
        let presence = f.connection.members.first { $0.id == f.person.id }?.presence
        return HStack(spacing: 12) {
            FriendFace(entry: f) { Text(presence.flatMap { statusLabel[$0].map(tr) } ?? shell.serverName(f.host)).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1) }
            Spacer(minLength: 0)
            Button { f.connection.startDm(with: f.person.id) } label: {
                IconView(.chatTeardropText, size: 16).frame(width: 36, height: 36).background(Theme.surfaceRaised, in: Circle())
            }
            .buttonStyle(PressScale())
            .holds { removing = f }
            .accessibilityLabel(trf("Message {name}", ["name": f.name]))
            .accessibilityAction(named: tr("Remove friend")) { removing = f }
        }
        .padding(.horizontal, 16).padding(.vertical, 8)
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
                if c.incoming.contains(where: { $0.id == member.id }) {
                    Button(tr("Accept")) { c.friend("accept", member.id) }
                    Button(tr("Decline")) { c.friend("decline", member.id) }
                } else if c.friends.contains(where: { $0.id == member.id }) || c.unconfirmed.contains(where: { $0.id == member.id }) {
                    Button(tr("Remove friend"), role: .destructive) { c.friend("remove", member.id) }
                } else {
                    Button(tr("Add friend")) { c.friend("request", member.id) }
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
