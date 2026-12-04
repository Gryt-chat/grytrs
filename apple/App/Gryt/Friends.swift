import Gryt
import SwiftUI

extension Shell {
    var friendsWaiting: Int { connections.values.reduce(0) { $0 + $1.incoming.count + $1.unconfirmed.count } }
}

private struct FriendEntry: Identifiable {
    let host: String
    let connection: ServerConnection
    let person: Person
    var id: String { "\(host)/\(person.id)" }
    let name: String
}

private let statusLabel = ["in_voice": "In Voice", "online": "Online", "afk": "AFK", "offline": "Offline"]

struct FriendsList: View {
    @Environment(Shell.self) private var shell
    let needle: String
    @State private var removing: FriendEntry?

    var body: some View {
        let each = { (list: (ServerConnection) -> [Person]) in
            shell.servers.compactMap { s in shell.connections[s.host].map { (s.host, $0) } }
                .flatMap { host, c in list(c).map { p in FriendEntry(host: host, connection: c, person: p, name: p.nickname ?? c.members.first { $0.id == p.id }?.name ?? "Somebody") } }
                .filter { needle.isEmpty || $0.name.lowercased().contains(needle) }
        }
        let incoming = each(\.incoming)
        let unconfirmed = each(\.unconfirmed)
        let friends = each(\.friends)
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if !incoming.isEmpty || !unconfirmed.isEmpty { SectionLabel(title: "Requests", count: incoming.count + unconfirmed.count) }
                ForEach(incoming) { f in
                    request(f, "Wants to be friends") {
                        GrytButton(title: "Accept", size: .small) { f.connection.friend("accept", f.person.id) }
                        GrytButton(title: "Decline", tone: .neutral, size: .small) { f.connection.friend("decline", f.person.id) }
                    }
                }
                ForEach(unconfirmed) { f in
                    request(f, "The server says you’re friends. Until you add them here, they can’t call you on this phone.") {
                        GrytButton(title: "Add", size: .small) { f.connection.confirmFriend(f.person.id) }
                        GrytButton(title: "Remove", tone: .neutral, size: .small) { f.connection.friend("remove", f.person.id) }
                    }
                }
                if !friends.isEmpty { SectionLabel(title: "Friends", count: friends.count) }
                ForEach(friends) { friend($0) }
                if incoming.isEmpty && unconfirmed.isEmpty && friends.isEmpty {
                    Text("No friends yet. Hold somebody’s name in a member list to add them.")
                        .font(Theme.font(14)).foregroundStyle(Theme.muted).padding(16)
                }
            }
            .padding(.bottom, TabBar.space + 24)
        }
        .confirmationDialog(removing?.name ?? "", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }), titleVisibility: .visible, presenting: removing) { f in
            Button("Remove friend", role: .destructive) { f.connection.friend("remove", f.person.id) }
            Button("Cancel", role: .cancel) {}
        }
    }

    private func face(_ f: FriendEntry) -> some View {
        HStack(spacing: 12) {
            Avatar(size: 40, picture: f.connection.picture(of: f.person.id))
            VStack(alignment: .leading, spacing: 0) {
                Text(f.name).font(Theme.font(15, 600)).foregroundStyle(Theme.text).lineLimit(1)
                HStack(spacing: 5) {
                    ServerIcon(server: JoinedServer(host: f.host, name: shell.serverName(f.host), secure: f.connection.server.secure), size: 14)
                    Text(shell.serverName(f.host)).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
                }
            }
        }
    }

    private func request(_ f: FriendEntry, _ line: String, @ViewBuilder actions: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            face(f)
            Text(line).font(Theme.font(13)).foregroundStyle(Theme.muted).padding(.leading, 52)
            HStack(spacing: 8) { actions() }.padding(.leading, 52)
        }
        .padding(.horizontal, 16).padding(.vertical, 8)
    }

    private func friend(_ f: FriendEntry) -> some View {
        let presence = f.connection.members.first { $0.id == f.person.id }?.presence
        return HStack(spacing: 12) {
            Avatar(size: 40, picture: f.connection.picture(of: f.person.id))
            VStack(alignment: .leading, spacing: 0) {
                Text(f.name).font(Theme.font(15, 600)).foregroundStyle(Theme.text).lineLimit(1)
                Text(presence.flatMap { statusLabel[$0] } ?? shell.serverName(f.host)).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
            }
            Spacer(minLength: 0)
            Button { f.connection.startDm(with: f.person.id) } label: {
                IconView(.chatTeardropText, size: 16).frame(width: 36, height: 36).background(Theme.surfaceRaised, in: Circle())
            }
            .buttonStyle(PressScale())
            .simultaneousGesture(LongPressGesture().onEnded { _ in removing = f })
            .accessibilityLabel("Message \(f.name)")
            .accessibilityAction(named: "Remove friend") { removing = f }
        }
        .padding(.horizontal, 16).padding(.vertical, 8)
    }
}

struct MemberMenu: ViewModifier {
    @Environment(Shell.self) private var shell
    @Binding var held: Member?
    @State private var shown: Member?

    func body(content: Content) -> some View {
        content.confirmationDialog(shown?.name ?? "", isPresented: Binding(get: { shown != nil }, set: { if !$0 { shown = nil; held = nil } }), titleVisibility: .visible, presenting: shown) { member in
            if let c = shell.connection, member.id != c.me {
                Button("Message") {
                    shell.membersOpen = false
                    c.startDm(with: member.id)
                }
                if c.incoming.contains(where: { $0.id == member.id }) {
                    Button("Accept") { c.friend("accept", member.id) }
                    Button("Decline") { c.friend("decline", member.id) }
                } else if c.friends.contains(where: { $0.id == member.id }) || c.unconfirmed.contains(where: { $0.id == member.id }) {
                    Button("Remove friend", role: .destructive) { c.friend("remove", member.id) }
                } else {
                    Button("Add friend") { c.friend("request", member.id) }
                }
                MemberModeration(connection: c, member: member)
            }
            Button("Cancel", role: .cancel) {}
        }
        .onChange(of: held) {
            guard let held else { return }
            shell.connection?.ask(.memberActions(serverUserId: held.id))
            Task {
                try? await Task.sleep(for: .milliseconds(500))
                if self.held == held, shown == nil { shown = held }
            }
        }
        .onChange(of: shell.connection?.memberActions?.id) { if let held, held.id == shell.connection?.memberActions?.id { shown = held } }
    }
}
