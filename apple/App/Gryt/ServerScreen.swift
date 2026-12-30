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
        AsyncImage(url: URL(string: "\(server.secure == false ? "http" : "https")://\(server.host)/icon")) { image in
            image.resizable().scaledToFill()
        } placeholder: {
            Theme.surfaceHover.overlay { IconView(.planetFill, size: size / 2, color: Theme.muted) }
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: min(Theme.radiusMd, size * 0.3)))
        .accessibilityLabel(server.name)
    }
}

private struct ServerBanner: View {
    let look: ServerLook?

    var body: some View {
        if let look, let art = look.banner.flatMap(URL.init(string:)) {
            Theme.surfaceRaised
                .overlay { ServerImage(url: art) { $0.resizable().scaledToFill() } waiting: { _ in Color.clear } }
                .overlay { if let video = look.video.flatMap(URL.init(string:)) { BannerVideo(url: video).id(video) } }
                .overlay { LinearGradient(stops: [.init(color: .black.opacity(0.06), location: 0.3), .init(color: .black.opacity(0.72), location: 1)], startPoint: .top, endPoint: .bottom) }
                .allowsHitTesting(false).accessibilityHidden(true)
        } else if let look, let fill = color(look.colour) {
            fill
        }
    }
}

private struct ServerHeader: View {
    @Environment(Shell.self) private var shell
    @Environment(\.twoPane) private var twoPane
    @Environment(\.membersColumn) private var membersColumn
    let server: JoinedServer
    let connection: ServerConnection

    var body: some View {
        let look = server.look, art = look?.banner != nil
        let ink = art ? Color.white : color(look?.ink)
        HStack(spacing: 8) {
            if !twoPane {
                Button { shell.switcherOpen = true } label: { ServerIcon(server: server, size: 44).opacity(isError ? 0.6 : 1) }
                    .buttonStyle(PressScale())
                    .accessibilityLabel("Switch server")
                    .tourTarget("server-switcher")
            }
            Menu { ServerActions(server: server) } label: {
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 6) {
                        Text(server.name).font(Theme.font(24, 700)).tracking(-0.4).foregroundStyle(ink ?? Theme.text).lineLimit(1)
                        IconView(.caretDownBold, size: 18, color: ink ?? Theme.muted)
                    }
                    if let line {
                        HStack(spacing: 6) {
                            Circle().fill(line.colour).frame(width: 8, height: 8)
                            Text(line.text).font(Theme.font(13, 500)).foregroundStyle(ink ?? line.colour).lineLimit(1)
                        }
                    } else if online > 0 {
                        Text("\(online) online").font(Theme.font(13)).foregroundStyle(ink ?? Theme.muted).lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
            }
            .accessibilityLabel("\(server.name). Server menu")
            .tourTarget("server-menu")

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
        .padding(ink == nil ? EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 0) : EdgeInsets(top: 8, leading: 8, bottom: 8, trailing: 8))
        .frame(height: art ? 128 : nil, alignment: .bottom)
        .background { ServerBanner(look: look).clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg)) }
        .animation(.easeOut(duration: 0.25), value: look)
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

// The list the way it's cut up on screen: runs of channels in one card, with folders, lines and gaps between them.
struct ListBlock: Identifiable {
    let row: SidebarRow
    var channels: [Channel] = []
    var id: String { row.id }
}

extension ServerConnection {
    func blocks(closed: [String]) -> [ListBlock] {
        let byId = Dictionary(channels.map { ($0.id, $0) }) { a, _ in a }
        let rows = sidebar.isEmpty && !hideMuted ? channels.map { SidebarRow(id: $0.id, channelId: $0.id) } : sidebar
        var out: [ListBlock] = []
        for row in rows {
            if row.depth > 0, let parent = row.parent, closed.contains(parent) { continue }
            guard row.kind == "channel" else { out.append(ListBlock(row: row)); continue }
            guard let channel = row.channel.flatMap({ byId[$0.id] }) else { continue }
            if let last = out.last, last.row.kind == "channel", last.row.depth == row.depth { out[out.count - 1].channels.append(channel) } else { out.append(ListBlock(row: row, channels: [channel])) }
        }
        return out
    }

    func waiting(_ id: String) -> (unread: Int, mentions: Int) {
        ((unread.unread[id] ?? 0) + (unread.threadUnread[id] ?? 0), unread.mentions[id] ?? 0)
    }
}

private struct FolderRow: View {
    @Environment(Shell.self) private var shell
    let row: SidebarRow
    let connection: ServerConnection
    let closed: Bool

    var body: some View {
        let inside = connection.sidebar.filter { $0.parent == row.id }.compactMap { $0.channel?.id }
        let waiting = inside.map(connection.waiting)
        let (unread, mentions) = (waiting.reduce(0) { $0 + $1.unread }, waiting.reduce(0) { $0 + $1.mentions })
        Button {
            let host = connection.server.host
            shell.closedFolders[host] = closed ? shell.closedFolders[host]?.filter { $0 != row.id } : (shell.closedFolders[host] ?? []) + [row.id]
        } label: {
            HStack(spacing: 8) {
                EmojiText(row.label?.isEmpty == false ? row.label! : "Folder", size: 13).font(Theme.font(13, 600)).lineLimit(1)
                    .foregroundStyle(closed && unread + mentions > 0 ? Theme.text : Theme.muted)
                Rectangle().fill(Theme.border).frame(height: 1).frame(minWidth: 8)
                if closed {
                    if !inside.isEmpty { Text("\(inside.count)").font(Theme.font(13)).foregroundStyle(Theme.muted) }
                    UnreadPill(count: unread, mentions: mentions)
                }
                IconView(closed ? .caretRightFill : .caretDownFill, size: 11, color: Theme.muted)
            }
            .padding(.horizontal, 6).frame(minHeight: 34).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .contextMenu {
            if unread + mentions > 0 { Button("Mark as read") { inside.forEach { connection.markRead($0) } } }
            if connection.managesChannels { Button("Create channel in this folder") { shell.channelEditing = ChannelEditing(folder: row.id) } }
            MoveButtons(connection: connection, row: row)
        }
        .accessibilityLabel("\(row.label ?? "Folder"), folder").accessibilityValue(closed ? "Closed" : "Open")
    }
}

private struct MoveButtons: View {
    let connection: ServerConnection
    let row: SidebarRow?

    var body: some View {
        if let row, row.up == true { Button(tr("Move up")) { connection.ask(.sidebarMove(id: row.id, up: true)) } }
        if let row, row.down == true { Button(tr("Move down")) { connection.ask(.sidebarMove(id: row.id, up: false)) } }
    }
}

private struct ChannelList: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    @State private var deleting: Channel?

    private var closed: [String] { shell.closedFolders[connection.server.host] ?? [] }

    @ViewBuilder private func block(_ block: ListBlock) -> some View {
        switch block.row.kind {
        case "folder": FolderRow(row: block.row, connection: connection, closed: closed.contains(block.row.id))
        case "spacer": Color.clear.frame(height: max(0, min(block.row.spacerHeight ?? 16, 500)))
        case "separator":
            HStack(spacing: 12) {
                Rectangle().fill(Theme.border).frame(height: 1)
                if let label = block.row.label, !label.isEmpty {
                    EmojiText(label, size: 13).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1).layoutPriority(1)
                    Rectangle().fill(Theme.border).frame(height: 1)
                }
            }
            .padding(.vertical, 6)
        default: card(block.channels).padding(.leading, block.row.depth > 0 ? 14 : 0)
        }
    }

    private func card(_ channels: [Channel]) -> some View {
        VStack(spacing: 0) {
            ForEach(Array(channels.enumerated()), id: \.element.id) { index, channel in
                let seats = connection.voiceSeats[channel.id] ?? []
                let waiting = connection.waiting(channel.id)
                ChannelRow(channel: channel, last: index == channels.count - 1 && seats.isEmpty, live: connection.call?.channelId == channel.id, unread: waiting.unread, mentions: waiting.mentions) { deleting = channel }
                if !seats.isEmpty { VoiceSeats(seats: seats) { connection.picture(of: $0) }.overlay(alignment: .bottom) { if index < channels.count - 1 { Rectangle().fill(Theme.border).frame(height: 1) } } }
            }
        }
        .background(Theme.surface)
        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
    }

    var body: some View {
        if connection.channels.isEmpty {
            Text("This server has no channels yet.")
                .font(Theme.font(15)).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                .padding(32).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                VStack(spacing: 10) {
                    ForEach(connection.blocks(closed: closed)) { block($0) }
                    if connection.hideMuted, !connection.sidebar.contains(where: { $0.kind == "channel" }) {
                        GrytButton(title: "Show muted channels", tone: .neutral) { connection.ask(.hideMuted(false)) }.padding(.top, 24)
                    }
                }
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
            .modifier(NotifyMenuDialog(connection: connection, fromChannel: false))
            .modifier(DeleteChannel(connection: connection, channel: $deleting))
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
    let delete: () -> Void

    var body: some View {
        let loud = unread + mentions > 0
        Button {
            if voice { shell.joinVoice(channel) } else { shell.open(channel) }
        } label: {
            HStack(spacing: 12) {
                ChannelGlyph(channel: channel, color: live ? Theme.success : loud ? Theme.text : Theme.muted, lock: true)
                    .frame(width: 34, height: 34)
                    .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 11))
                HStack(spacing: 8) {
                    EmojiText(channel.name, size: 16).font(Theme.font(16, loud || live ? 700 : 500)).foregroundStyle(Theme.text).lineLimit(1)
                    Spacer(minLength: 0)
                    ChannelBadges(badges: channel.badges ?? [])
                    UnreadPill(count: unread, mentions: mentions)
                }
                .padding(.trailing, 14)
                .frame(minHeight: 52)
                .overlay(alignment: .bottom) { if !last { Rectangle().fill(Theme.border).frame(height: 1) } }
            }
            .padding(.leading, 14)
            .opacity(channel.locked == true ? 0.55 : 1)
            .contentShape(Rectangle())
        }
        .background(Theme.surface)
        .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: 16))
        .buttonStyle(RowPress())
        .contextMenu {
            if loud {
                Button("Mark as read") { shell.connection?.markRead(channel.id) }
            }
            if live, channel.textInVoice == true, let connection = shell.connection { Button("Open the chat") { shell.openVoiceChat(connection, channel) } }
            Button("Notifications") { shell.connection?.ask(.notifyMenu(conversationId: channel.id)) }
            if shell.connection?.managesChannels == true {
                Button("Edit channel") { shell.channelEditing = ChannelEditing(channel: channel) }
                Button("Channel permissions") { shell.connection?.openScope(channel) }
                if let connection = shell.connection { MoveButtons(connection: connection, row: connection.sidebar.first { $0.channel?.id == channel.id }) }
                Button("Delete channel", role: .destructive, action: delete)
            }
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
