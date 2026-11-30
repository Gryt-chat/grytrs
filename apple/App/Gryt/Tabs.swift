import SwiftUI

struct MessagesScreen: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text("Messages").font(Theme.font(28, 700)).foregroundStyle(Theme.text)
                Spacer()
                if shell.server != nil {
                    GrytButton(title: "New", size: .small, icon: .plus) { shell.show("New messages aren’t in this build yet") }
                }
            }
            .padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 12)
            Text("No conversations yet. Start one with New, or from somebody in a member list.")
                .font(Theme.font(14)).foregroundStyle(Theme.muted).padding(16)
            Spacer()
        }
        .background(Theme.bg.ignoresSafeArea())
    }
}

struct SearchScreen: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        let nothing = shell.servers.isEmpty
        VStack(spacing: 12) {
            IconView(.magnifyingGlassBold, size: 40, color: Theme.muted)
            Text(nothing ? "Nothing to search yet" : "Search is not built yet").font(Theme.font(17, 600)).foregroundStyle(Theme.text)
            Text(hint).font(Theme.font(14)).lineSpacing(6).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
            if !nothing {
                FlowRow(servers: shell.servers).padding(.top, 8)
            }
        }
        .padding(.horizontal, 24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.bg.ignoresSafeArea())
    }

    private var hint: String {
        switch shell.servers.count {
        case 0: "Join a server and this will search across every one of them."
        case 1: "When it lands it will search your server."
        case let n: "When it lands it will search all \(n) of your servers at once."
        }
    }
}

private struct FlowRow: View {
    let servers: [JoinedServer]

    var body: some View {
        let columns = [GridItem(.adaptive(minimum: 28, maximum: 28), spacing: 8)]
        LazyVGrid(columns: columns, spacing: 8) {
            ForEach(servers) { ServerIcon(server: $0, size: 28) }
        }
        .frame(maxWidth: CGFloat(servers.count) * 36)
    }
}

struct YouScreen: View {
    var body: some View {
        VStack(spacing: 12) {
            Avatar(size: 64)
            Text(ProcessInfo.processInfo.environment["GRYT_DEV_NICKNAME"] ?? "Gryt").font(Theme.font(22, 700)).foregroundStyle(Theme.text)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.bg.ignoresSafeArea())
    }
}
