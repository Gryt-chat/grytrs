import SwiftUI

enum TwoPane {
    static let minWidth: CGFloat = 640
    static let sidebarWidth: CGFloat = 232
    static let railWidth: CGFloat = 64
    static let membersWidth: CGFloat = 220
    static let membersMinWidth: CGFloat = 1100
}

extension EnvironmentValues {
    @Entry var twoPane = false
    @Entry var membersColumn = false
    @Entry var sideways = false
}

struct ServerTab: View {
    @Environment(Shell.self) private var shell
    @Environment(\.twoPane) private var twoPane
    @Environment(\.membersColumn) private var membersColumn
    @Environment(\.sideways) private var sideways

    var body: some View {
        if twoPane {
            GeometryReader { geo in
                let column = sideways || geo.safeAreaInsets.top < 44
                HStack(spacing: 0) {
                    if column { ServerRail(row: false) }
                    ServerScreen()
                        .frame(width: TwoPane.sidebarWidth)
                        .overlay(alignment: .trailing) { Rectangle().fill(Theme.border).frame(width: 1).ignoresSafeArea() }
                    ChannelPane()
                    if membersColumn {
                        MembersList(members: shell.connection?.members ?? [], inline: true)
                            .frame(width: TwoPane.membersWidth)
                            .overlay(alignment: .leading) { Rectangle().fill(Theme.border).frame(width: 1).ignoresSafeArea() }
                    }
                }
                .overlay(alignment: .topLeading) {
                    if !column {
                        ServerRail(row: true)
                            .frame(width: max(0, geo.size.width - 130), height: geo.safeAreaInsets.top)
                            .offset(y: -geo.safeAreaInsets.top)
                    }
                }
            }
            .background(Theme.bg.ignoresSafeArea())
        } else {
            ZStack {
                ServerScreen()
                if let server = shell.server, let connection = shell.connection,
                   let channel = connection.channels.first(where: { $0.id == shell.openChannel }) {
                    ChannelScreen(server: server, connection: connection, channel: channel)
                        .transition(.move(edge: .trailing))
                }
            }
            .animation(.easeOut(duration: 0.25), value: shell.openChannel)
        }
    }
}

private struct ChannelPane: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        ZStack {
            Theme.bg.ignoresSafeArea()
            if let server = shell.server, let connection = shell.connection {
                let text = connection.channels.filter { $0.kind == "text" }
                if let channel = text.first(where: { $0.id == (shell.openChannel ?? shell.lastChannel) }) ?? text.first {
                    ChannelScreen(server: server, connection: connection, channel: channel).id("\(server.host) \(channel.id)")
                } else if connection.status == .ready {
                    Text("No channels to read here yet.").font(Theme.font(15)).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct ServerRail: View {
    @Environment(Shell.self) private var shell
    let row: Bool
    private let icon: CGFloat = 44

    var body: some View {
        if row {
            HStack(spacing: 8) {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) { items }.padding(.leading, 28).padding(.trailing, 8)
                }
                add
            }
            .padding(.trailing, 8)
        } else {
            VStack(spacing: 0) {
                ScrollView(showsIndicators: false) {
                    VStack(spacing: 8) { items }.frame(maxWidth: .infinity).padding(.vertical, 12)
                }
                add.padding(.vertical, 12)
            }
            .padding(.bottom, TabBar.space)
            .frame(width: TwoPane.railWidth)
            .overlay(alignment: .trailing) { Rectangle().fill(Theme.border).frame(width: 1).ignoresSafeArea() }
        }
    }

    private var items: some View {
        ForEach(shell.servers) { server in
            let active = server.host == shell.activeHost
            Button { shell.activeHost = server.host } label: {
                ServerIcon(server: server, size: icon).opacity(active ? 1 : 0.5)
            }
            .buttonStyle(PressScale())
            .accessibilityLabel(server.name)
            .accessibilityAddTraits(active ? [.isSelected, .isButton] : .isButton)
        }
    }

    private var add: some View {
        Button { shell.addServerOpen = true } label: {
            IconView(.plus, size: 20).frame(width: icon, height: icon).background(Theme.surface, in: Circle())
        }
        .buttonStyle(PressScale())
        .accessibilityLabel("Add a server")
    }
}
