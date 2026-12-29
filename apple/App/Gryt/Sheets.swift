import Gryt
import SwiftUI

struct ServerSwitcher: View {
    @Environment(Shell.self) private var shell
    @Environment(\.twoPane) private var twoPane
    @State private var there = false
    // How far out it is, from the finger or on its way to open or shut.
    @State private var out: CGFloat = 0

    // Only from the list of channels, with nothing on top of it.
    private var pullable: Bool {
        shell.tab == .server && (twoPane || shell.openChannel == nil) && !shell.switcherOpen && !shell.settingsOpen && !shell.membersOpen && !shell.addServerOpen && !shell.callOpen && shell.card == nil && shell.welcomeSeen
    }

    var body: some View {
        GeometryReader { geo in
            let width = geo.size.width * 0.74
            ZStack(alignment: .leading) {
                if there {
                    Theme.scrim.opacity(out / max(width, 1)).ignoresSafeArea()
                        .onTapGesture { shell.switcherOpen = false }
                        .accessibilityLabel("Close")
                    panel
                        .frame(width: width)
                        .background(Theme.surface.ignoresSafeArea())
                        .overlay(alignment: .trailing) { Rectangle().fill(Theme.border).frame(width: 1).ignoresSafeArea() }
                        .geometryGroup()
                        .offset(x: out - width)
                }
            }
            .background { EdgePan(enabled: pullable, anywhere: true) { x in
                there = true
                out = min(max(x, 0), width)
            } ended: { speed in
                if SwipeBack.leaves(at: out, speed: speed, width: width) { shell.switcherOpen = true } else { slide(to: 0) }
            } }
            .background { EdgePan(enabled: shell.switcherOpen, closing: true) { out = min(max(width + $0, 0), width) } ended: { speed in
                if SwipeBack.leaves(at: out, speed: speed, width: width) { slide(to: width) } else { shell.switcherOpen = false }
            } }
            .onChange(of: shell.switcherOpen) { slide(to: shell.switcherOpen ? width : 0) }
        }
    }

    private func slide(to end: CGFloat) {
        there = true
        withAnimation(.easeOut(duration: 0.25)) { out = end } completion: { if out == 0 { there = false } }
    }

    private var panel: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Your servers").font(Theme.font(22, 800)).foregroundStyle(Theme.text)
                        .padding(.horizontal, 8).padding(.bottom, 12)
                    ForEach(shell.servers) { server in
                        row(server)
                    }
                }
                .padding(.horizontal, 12)
                .padding(.top, 16)
            }
            VStack(spacing: 0) {
                Rectangle().fill(Theme.border).frame(height: 1).padding(.bottom, 8)
                Button {
                    shell.switcherOpen = false
                    shell.addServerOpen = true
                } label: {
                    HStack(spacing: 12) {
                        IconView(.plus, size: 22)
                        Text("Add a server").font(Theme.font(16, 500)).foregroundStyle(Theme.text)
                        Spacer()
                    }
                    .padding(.vertical, 12).padding(.horizontal, 8)
                    .contentShape(Rectangle())
                }
                .buttonStyle(RowPress())
                .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 8)
        }
    }

    private func row(_ server: JoinedServer) -> some View {
        let active = server.host == shell.activeHost
        return Button { shell.pick(server) } label: {
            HStack(spacing: 12) {
                ServerIcon(server: server, size: 48)
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.text, lineWidth: active ? 2 : 0))
                VStack(alignment: .leading, spacing: 0) {
                    Text(server.name).font(Theme.font(17, 700)).foregroundStyle(Theme.text)
                    Text(server.host).font(Theme.font(14)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
                if let counts = shell.connections[server.host]?.unread {
                    UnreadPill(count: counts.unread.values.reduce(0, +) + counts.threadUnread.values.reduce(0, +), mentions: counts.mentions.values.reduce(0, +))
                }
                Button { shell.menuFor = server } label: {
                    IconView(.dotsThreeVerticalBold, size: 20, color: Theme.muted).frame(width: 32, height: 32)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Options for \(server.name)")
            }
            .padding(8)
            .background(active ? Theme.surfaceHover : .clear, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .holds { shell.menuFor = server }
        .accessibilityAddTraits(active ? .isSelected : [])
    }
}

struct ServerMenu: ViewModifier {
    @Environment(Shell.self) private var shell

    func body(content: Content) -> some View {
        @Bindable var shell = shell
        content
            .confirmationDialog(shell.menuFor?.name ?? "", isPresented: present($shell.menuFor), titleVisibility: .visible, presenting: shell.menuFor) { server in
                ServerActions(server: server)
                Button("Cancel", role: .cancel) {}
            } message: { Text($0.host) }
            .alert("Leave \(shell.leaving?.name ?? "")?", isPresented: present($shell.leaving), presenting: shell.leaving) { server in
                Button("Leave", role: .destructive) {
                    shell.leave(server.host)
                    shell.switcherOpen = false
                }
                Button("Cancel", role: .cancel) {}
            } message: { Text("\($0.host)\n\nIt goes off your list. You will need an invite to come back, unless the server lets anyone join.") }
    }

    private func present(_ item: Binding<JoinedServer?>) -> Binding<Bool> {
        Binding(get: { item.wrappedValue != nil }, set: { if !$0 { item.wrappedValue = nil } })
    }
}

// What you can do with a server: under its name, and behind the dots in the list.
struct ServerActions: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    var menu = false

    var body: some View {
        let here = server.host == shell.activeHost, c = shell.connections[server.host]
        let pages = here ? (c?.rights?.tabs ?? []).compactMap { AdminPage.entry($0)?.page } : []
        if !here { Button("Switch to this server") { shell.pick(server) } }
        if pages.contains(.invites) {
            Button("Invite people") { shell.openSettings(at: .invites) }
        } else if let o = c?.overview, o.join == "open" {
            Button("Copy invite link") { shell.copyInvite(o.link) }
        }
        Button("Copy address") { shell.copyAddress(server.host) }
        if menu {
            Menu("Notifications") {
                Picker("Notifications", selection: Binding { shell.notify?.servers[server.host] } set: { shell.setNotify(.notifySet(host: server.host, level: $0)) }) {
                    Text("Default").tag(String?.none)
                    ForEach(notifyLevels, id: \.0) { Text($1).tag(String?.some($0)) }
                }
            }
        }
        if menu, let c {
            Toggle("Hide muted channels", isOn: Binding { c.hideMuted } set: { c.ask(.hideMuted($0)) })
        }
        if let c, c.unread.waiting > 0 { Button("Mark as read") { c.markRead() } }
        if here, c?.managesChannels == true { Button("Create channel") { shell.channelEditing = ChannelEditing() } }
        if !pages.isEmpty { Button("Server settings") { shell.openSettings() } }
        Button("Leave \(server.name)", role: .destructive) { shell.leaving = server }
    }
}

private struct SheetLook: ViewModifier {
    @Environment(Shell.self) private var shell
    @Environment(\.dismiss) private var dismiss
    let detents: Set<PresentationDetent>?
    let at: Binding<PresentationDetent>?
    @State private var height: CGFloat = 300

    func body(content: Content) -> some View {
        Group {
            if let detents {
                let filled = content.frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                if let at { filled.presentationDetents(detents, selection: at) } else { filled.presentationDetents(detents) }
            } else {
                ScrollView {
                    content.padding(.top, 8).frame(maxWidth: .infinity).onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
                }
                .scrollBounceBehavior(.basedOnSize).presentationDetents([.height(height)])
            }
        }
        .presentationDragIndicator(.visible).presentationCornerRadius(28).presentationBackground(Theme.surface)
        .onChange(of: shell.callOpen) { if shell.callOpen { dismiss() } }
    }
}

extension View {
    // Every sheet in the app. Without detents it's as tall as what's in it.
    func sheetLook(_ detents: Set<PresentationDetent>? = nil, at: Binding<PresentationDetent>? = nil) -> some View { modifier(SheetLook(detents: detents, at: at)) }
}

struct AddServerSheet: View {
    @Environment(Shell.self) private var shell
    @State private var input = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("Add a server").font(Theme.font(21, 700)).foregroundStyle(Theme.text)
                Spacer()
                Button { shell.addServerOpen = false } label: {
                    IconView(.xBold, size: 18, color: Theme.muted).frame(width: 34, height: 34)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Close")
            }
            TextField("", text: $input, prompt: Text("Invite link or address").foregroundStyle(Theme.muted))
                .font(Theme.font(14))
                .foregroundStyle(Theme.text)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(.URL)
                .submitLabel(.join)
                .focused($focused)
                .onSubmit { shell.add(input) }
                .padding(.horizontal, 14)
                .frame(minHeight: 40)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(focused ? Theme.accent : Theme.border))
                .accessibilityLabel("Invite link or server address")
            if input.trimmingCharacters(in: .whitespaces).isEmpty {
                Button {
                    let text = UIPasteboard.general.string?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    if text.isEmpty { shell.show("Nothing to paste. Copy an invite link first.") } else { input = text }
                } label: {
                    HStack(spacing: 6) {
                        IconView(.clipboardText, size: 15, color: Theme.muted)
                        Text("Paste invite link").font(Theme.font(13.5)).foregroundStyle(Theme.text)
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 32)
                    .overlay(Capsule().strokeBorder(Theme.border))
                }
                .buttonStyle(PressScale())
            } else {
                GrytButton(title: "Add this server", size: .large, wide: true) { shell.add(input) }
            }
            if shell.lanBlocked {
                Button {
                    if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                } label: {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Gryt cannot see your network").font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                        Text("Local network access is off, so nothing here can be found. Turn it on in Settings. You can still add a server by address.")
                            .font(Theme.font(12.5)).foregroundStyle(Theme.muted)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(14)
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                }
                .buttonStyle(PressScale())
            }
            ForEach(shell.lanServers) { found in
                let added = shell.servers.contains { $0.host == found.addr }
                Button { if added { shell.show("\(found.name) is already in your list") } else { input = found.addr } } label: {
                    HStack {
                        Text(found.name).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                        Spacer()
                        Text(added ? "\(found.addr) · already added" : found.addr).font(Theme.font(12)).foregroundStyle(Theme.muted)
                    }
                    .padding(.horizontal, 14)
                    .frame(minHeight: 40)
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                    .opacity(added ? 0.5 : 1)
                }
                .buttonStyle(PressScale())
            }
            if shell.looking && shell.lanServers.isEmpty {
                Text("Looking…").font(Theme.font(13.5)).foregroundStyle(Theme.muted)
            } else if !shell.looking && !shell.lanBlocked {
                if shell.lanNothing && shell.lanServers.isEmpty {
                    Text("Nothing found. A server only shows up here if it is discoverable.").font(Theme.font(13.5)).foregroundStyle(Theme.muted)
                }
                Button { shell.lookOnNetwork() } label: {
                    Text(shell.lanNothing ? "Look again" : "Look on this network").font(Theme.font(13.5)).foregroundStyle(Theme.text)
                        .padding(.horizontal, 12)
                        .frame(height: 32)
                        .overlay(Capsule().strokeBorder(Theme.border))
                }
                .buttonStyle(PressScale())
            }
        }
        .padding(20)
        .sheetLook()
        .onAppear { focused = true }
        .onDisappear { shell.stopLooking() }
    }
}

struct Welcome: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 12) {
                Avatar(size: 44, picture: OwlArt.url("Sivert"))
                VStack(alignment: .leading, spacing: 0) {
                    Text("Sivert").font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                    Text("Maintains Gryt").font(Theme.font(12)).foregroundStyle(Theme.muted)
                }
            }
            VStack(alignment: .leading, spacing: 12) {
                Text("Hey there! 👋 Welcome to Gryt!")
                Text("I’m really glad you’re here, and that you decided to give it a go. It’s all built by me, a senior product engineer from Norway 🇳🇴")
                Text("It’s just me keeping it running, so some things are still a bit rough around the edges. If something breaks, please tell me. There’s a Give feedback button in settings.")
                Text("Enjoy Gryt! 😊")
            }
            .font(Theme.font(14))
            .foregroundStyle(Theme.text)
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
            .padding(.top, 16)
            GrytButton(title: "Get started", wide: true) { shell.welcomeSeen = true }
                .padding(.top, 16)
        }
        .padding(20)
        .sheetLook()
    }
}
