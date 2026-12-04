import Gryt
import SwiftUI

struct ServerScreen: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        ZStack {
            Theme.bg.ignoresSafeArea()
            if let server = shell.server, let connection = shell.connection {
                VStack(spacing: 0) {
                    ServerHeader(server: server, connection: connection)
                    switch connection.status {
                    case .ready: ChannelList(connection: connection)
                    case let .error(code, message) where !needsAccount(code): Unreachable(server: server, coded: code != nil, message: message, retry: connection.reconnect)
                    default: Status(status: connection.status)
                    }
                }
            } else {
                NoServers()
            }
        }
    }
}

private func needsAccount(_ code: String?) -> Bool {
    code == "account_required" || code == "identity_tier_refused"
}

struct ServerIcon: View {
    let server: JoinedServer
    var size: CGFloat = 48

    var body: some View {
        AsyncImage(url: URL(string: "\(server.secure ? "https" : "http")://\(server.host)/icon")) { image in
            image.resizable().scaledToFill()
        } placeholder: {
            Theme.surfaceHover
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
        .accessibilityLabel(server.name)
    }
}

private struct ServerHeader: View {
    @Environment(Shell.self) private var shell
    @Environment(\.twoPane) private var twoPane
    @Environment(\.membersColumn) private var membersColumn
    let server: JoinedServer
    let connection: ServerConnection

    var body: some View {
        HStack(spacing: 8) {
            Button { if twoPane { shell.menuFor = server } else { shell.switcherOpen = true } } label: {
                HStack(spacing: 8) {
                    if !twoPane { ServerIcon(server: server, size: 44).opacity(isError ? 0.6 : 1) }
                    VStack(alignment: .leading, spacing: 0) {
                        HStack(spacing: 6) {
                            Text(server.name).font(Theme.font(24, 700)).tracking(-0.4).foregroundStyle(Theme.text).lineLimit(1)
                            if !twoPane { IconView(.caretDownBold, size: 18, color: Theme.muted) }
                        }
                        if let line {
                            HStack(spacing: 6) {
                                Circle().fill(line.colour).frame(width: 8, height: 8)
                                Text(line.text).font(Theme.font(13, 500)).foregroundStyle(line.colour).lineLimit(1)
                            }
                        } else if online > 0 {
                            Text("\(online) online").font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
                        }
                    }
                    Spacer(minLength: 0)
                }
                .padding(4)
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .simultaneousGesture(LongPressGesture().onEnded { _ in shell.menuFor = server })
            .accessibilityLabel("\(server.name). Switch server, or hold for more")

            if !membersColumn {
                Button { shell.membersOpen = true } label: {
                    IconView(.usersThreeBold, size: 20)
                        .frame(width: 42, height: 42)
                        .background(Theme.surface, in: Circle())
                        .overlay(Circle().strokeBorder(Theme.border))
                }
                .buttonStyle(PressScale())
                .opacity(connection.status == .ready ? 1 : 0.35)
                .accessibilityLabel("Who's about")
            }
        }
        .padding(.top, 6)
        .padding(.bottom, 8)
        .padding(.horizontal, 12)
    }

    private var isError: Bool {
        if case .error = connection.status { true } else { false }
    }

    private var online: Int {
        connection.members.filter { $0.presence != "offline" }.count
    }

    private var line: (text: String, colour: Color)? {
        switch connection.status {
        case let .error(code, _): (code != nil ? "Couldn’t join" : "Can’t reach it", Theme.warning)
        case .ready where !connection.online: ("Reconnecting…", Theme.warning)
        case .connecting: ("Connecting…", Theme.muted)
        default: nil
        }
    }
}

private struct Status: View {
    @Environment(Shell.self) private var shell
    let status: ConnectionStatus

    var body: some View {
        VStack(spacing: 12) {
            switch status {
            case .connecting: ProgressView().tint(Theme.muted)
            case .refused: IconView(.shieldWarningFill, size: 36, color: Theme.danger)
            default: IconView(.plugs, size: 36, color: Theme.muted)
            }
            Text(title).font(Theme.font(18, 600)).foregroundStyle(isRefused ? Theme.danger : Theme.text).multilineTextAlignment(.center)
            Text(detail).font(Theme.font(15)).lineSpacing(3).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
            if case .error = status {
                GrytButton(title: "Sign in to join", size: .large) { shell.signIn() }
            }
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var isRefused: Bool {
        if case .refused = status { true } else { false }
    }

    private var title: String {
        switch status {
        case .connecting: "Connecting"
        case .refused: "This is not the same server"
        case .error: "Could not join"
        case .ready: "Not connected"
        }
    }

    private var detail: String {
        switch status {
        case .connecting: "Opening a socket to the server."
        case let .refused(detail): detail
        case let .error(_, message): message
        case .ready: "No server selected."
        }
    }
}

private struct Unreachable: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    let coded: Bool
    let message: String
    let retry: () -> Void
    @State private var trying = false

    var body: some View {
        VStack(spacing: 12) {
            IconView(.plugs, size: 28, color: Theme.muted)
                .frame(width: 64, height: 64)
                .background(Theme.surface, in: Circle())
            Text(coded ? "Couldn’t join \(server.name)" : "\(server.name) isn’t answering")
                .font(Theme.font(19, 700)).foregroundStyle(Theme.text).multilineTextAlignment(.center).padding(.top, 4)
            Text(message).font(Theme.font(15)).lineSpacing(3).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
            HStack(spacing: 10) {
                GrytButton(title: "Try now", icon: .arrowClockwiseBold) {
                    guard !trying else { return }
                    trying = true
                    retry()
                }
                GrytButton(title: "Switch server", tone: .neutral) { shell.switcherOpen = true }
            }
            .padding(.top, 8)
            if server.name != server.host {
                Text(server.host).font(Theme.font(12)).foregroundStyle(Theme.muted).padding(.top, 8)
            }
        }
        .padding(.horizontal, 32)
        .padding(.bottom, TabBar.space)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: trying) {
            guard trying else { return }
            try? await Task.sleep(for: .seconds(1.5))
            trying = false
        }
    }
}

private struct ChannelList: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection

    var body: some View {
        if connection.channels.isEmpty {
            Text("This server has no channels yet.")
                .font(Theme.font(15)).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                .padding(32).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(Array(connection.channels.enumerated()), id: \.element.id) { index, channel in
                        let seats = connection.voiceSeats[channel.id] ?? []
                        ChannelRow(channel: channel, last: index == connection.channels.count - 1 && seats.isEmpty, live: connection.call?.channelId == channel.id,
                                   unread: (connection.unread.unread[channel.id] ?? 0) + (connection.unread.threadUnread[channel.id] ?? 0), mentions: connection.unread.mentions[channel.id] ?? 0)
                        if !seats.isEmpty { VoiceSeats(seats: seats) { connection.picture(of: $0) }.overlay(alignment: .bottom) { if index < connection.channels.count - 1 { Rectangle().fill(Theme.border).frame(height: 1) } } }
                    }
                }
                .background(Theme.surface)
                .clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
                .padding(.horizontal, 16)
                .padding(.top, 16)
                .padding(.bottom, 8 + TabBar.space)
                .opacity(connection.online ? 1 : 0.45)
                if !connection.online {
                    Text("The connection dropped a moment ago. The channels stay as they were until it’s back.")
                        .font(Theme.font(13)).lineSpacing(6).foregroundStyle(Theme.muted)
                        .padding(.horizontal, 26).padding(.top, 14)
                }
            }
            .confirmationDialog("Notifications", isPresented: Binding(get: { connection.notifyMenu != nil }, set: { if !$0 { connection.notifyMenu = nil } }), titleVisibility: .visible, presenting: connection.notifyMenu) { menu in
                ForEach(menu.choices, id: \.label) { choice in
                    Button(choice.label) { shell.setNotify(.notifyConversation(host: menu.host, id: menu.conversationId, level: choice.level)) }
                }
            } message: { Text($0.message) }
            .fullScreenCover(isPresented: Binding(get: { connection.scopeChannel != nil }, set: { if !$0 { connection.scopeChannel = nil } })) {
                if let channel = connection.scopeChannel { ChannelPermissions(connection: connection, channel: channel) }
            }
        }
    }
}

private struct ChannelRow: View {
    @Environment(Shell.self) private var shell
    let channel: Channel
    let last: Bool
    var live = false
    var unread = 0
    var mentions = 0

    var body: some View {
        let loud = unread + mentions > 0
        Button {
            if voice { shell.joinVoice(channel) } else { shell.open(channel) }
        } label: {
            HStack(spacing: 12) {
                IconView(voice ? .speakerHighFill : channel.forum == true ? .chatsTeardropFill : .hashBold, size: 17, color: live ? Theme.success : loud ? Theme.text : Theme.muted)
                    .frame(width: 34, height: 34)
                    .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 11))
                HStack(spacing: 8) {
                    Text(channel.name).font(Theme.font(16, loud || live ? 700 : 500)).foregroundStyle(Theme.text).lineLimit(1)
                    Spacer(minLength: 0)
                    UnreadPill(count: unread, mentions: mentions)
                }
                .padding(.trailing, 14)
                .frame(minHeight: 52)
                .overlay(alignment: .bottom) { if !last { Rectangle().fill(Theme.border).frame(height: 1) } }
            }
            .padding(.leading, 14)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .contextMenu {
            if loud {
                Button("Mark as read") { shell.connection?.markRead(channel.id) }
            }
            if shell.connection?.may(channel.id, "manage_channels") == true {
                Button("Channel permissions") { shell.connection?.openScope(channel) }
            }
            Button("Notifications") { shell.connection?.ask(.notifyMenu(conversationId: channel.id)) }
        }
        .accessibilityLabel(channel.name)
    }

    private var voice: Bool { channel.kind == "voice" }
}

struct RowPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.background(configuration.isPressed ? Theme.surfaceHover : .clear)
    }
}

private struct NoServers: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        VStack(spacing: 16) {
            IconView(.planetFill, size: 40, color: Theme.muted)
                .frame(width: 88, height: 88)
                .background(Theme.surfaceRaised, in: Circle())
            VStack(spacing: 8) {
                Text("No servers yet").font(Theme.font(24, 700)).foregroundStyle(Theme.text)
                Text("Every Gryt server is run by somebody who uses it. Join one with an invite, or with its address if you know it.")
                    .font(Theme.font(16)).lineSpacing(6).foregroundStyle(Theme.muted)
            }
            .multilineTextAlignment(.center)
            VStack(spacing: 4) {
                GrytButton(title: "Add a server", size: .large) { shell.addServerOpen = true }
                GrytButton(title: "Link this device", tone: .ghost, size: .large) {
                    shell.tab = .you
                    shell.youPath = [.linkThis]
                }
            }
        }
        .padding(32)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
