import SwiftUI

@main
struct GrytApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate

    init() {
        Theme.registerFonts()
    }

    var body: some Scene {
        WindowGroup {
            ShellView().environment(delegate.shell)
        }
    }
}

struct ShellView: View {
    @Environment(Shell.self) private var shell
    @Environment(\.scenePhase) private var phase
    @State private var window = CGSize.zero

    var body: some View {
        @Bindable var shell = shell
        let twoPane = window.width >= TwoPane.minWidth && !shell.servers.isEmpty
        content(tab: $shell.tab, twoPane: twoPane)
            .preferredColorScheme(shell.appearance == "light" ? .light : shell.appearance == "dark" ? .dark : nil)
            .environment(\.twoPane, twoPane)
            .environment(\.membersColumn, twoPane && window.width >= TwoPane.membersMinWidth)
            .environment(\.sideways, window.width > window.height)
            .background {
                GeometryReader { geo in Color.clear.onChange(of: geo.size, initial: true) { window = geo.size } }
                    .ignoresSafeArea(.keyboard)
            }
            .onChange(of: phase, initial: true) {
                shell.foreground = phase == .active
                shell.background = phase == .background
                if phase == .active { shell.takeShare() }
            }
            .onChange(of: shell.servers.isEmpty) { was, now in if was && !now && !shell.tourSeen { shell.touring = .first } }
            .onChange(of: shell.connection?.rights?.owner == true && shell.touring == nil && !shell.ownerTourSeen, initial: true) { _, due in
                if due { shell.touring = .owner }
            }
            .alert("Notifications from \(shell.pushAsking?.name ?? "")?", isPresented: Binding(get: { shell.pushAsking != nil }, set: { _ in }), presenting: shell.pushAsking) { server in
                Button("Not now", role: .cancel) { shell.answerPush(server.host, false) }
                Button("Turn on") { shell.answerPush(server.host, true) }
            } message: { _ in
                Text("Get the notifications you'd get with the app open, even when it's closed.")
            }
            .confirmationDialog(shell.approveAsking?.ask.title ?? "", isPresented: Binding(get: { shell.approveAsking != nil }, set: { if !$0 { shell.approveAsking = nil } }), titleVisibility: .visible, presenting: shell.approveAsking?.ask) { ask in
                Button(ask.approve) { shell.answerApprove(true) }
                Button(ask.notMe, role: .destructive) { shell.answerApprove(false) }
            } message: { ask in
                Text(ask.body)
            }
    }

    private func content(tab: Binding<Tab>, twoPane: Bool) -> some View {
        ZStack(alignment: .bottom) {
            Theme.bg.ignoresSafeArea()
            TabView(selection: tab) {
                ServerTab().tag(Tab.server)
                MessagesTab().tag(Tab.messages)
                SearchScreen().tag(Tab.search)
                YouScreen().tag(Tab.you)
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
            if (shell.openChannel == nil || twoPane) && (shell.openDm == nil || shell.tab != .messages) { TabBar().ignoresSafeArea(.all, edges: .bottom) }
        }
        .overlay(alignment: twoPane ? .bottomLeading : .bottomTrailing) {
            if !shell.callOpen, let c = shell.inCall, let call = c.call {
                CallButton(connection: c, call: call).padding(.horizontal, 21).padding(.bottom, TabBar.height + 21 + 12)
            }
        }
        .overlay { MembersDrawer() }
        .overlay { if let open = shell.card, let c = shell.connections[open.host] { MemberCardSheet(open: open, connection: c).transition(.opacity) } }
        .overlay { ServerSwitcher() }
        .overlay { if shell.addServerOpen { AddServerSheet() } }
        .overlay { if shell.newMessageOpen { NewMessageSheet() } }
        .overlay { if let share = shell.share { ShareSheet(share: share) } }
        .overlay {
            if let t = shell.groupSettings, let c = shell.connections[t.host], let group = c.conversations.first(where: { $0.id == t.id }) {
                GroupSettingsSheet(connection: c, group: group)
            }
        }
        .overlay {
            if shell.settingsOpen, let server = shell.server, let c = shell.connection {
                ServerSettingsScreen(server: server, connection: c).transition(.move(edge: .trailing))
            }
        }
        .overlay { if !shell.welcomeSeen { Welcome() } }
        .overlay { if let kind = shell.touring { TourOverlay(kind: kind).id(kind) } }
        .overlay { if let m = shell.moderating, let c = shell.connection { ModerationSheet(connection: c, target: m) } }
        .overlay {
            if shell.callOpen, let c = shell.inCall, let call = c.call {
                CallSheet(connection: c, call: call).transition(.move(edge: .bottom))
            }
        }
        .overlay(alignment: .top) {
            if let c = shell.connections.values.first(where: { $0.ringing != nil }), let ring = c.ringing {
                IncomingCallCard(connection: c, ring: ring).transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .overlay(alignment: .top) { ToastView() }
        .animation(.easeOut(duration: 0.25), value: shell.callOpen)
        .animation(.easeOut(duration: 0.2), value: shell.addServerOpen)
        .animation(.easeOut(duration: 0.2), value: shell.newMessageOpen)
        .animation(.easeOut(duration: 0.2), value: shell.share)
        .animation(.easeOut(duration: 0.2), value: shell.groupSettings)
        .animation(.easeOut(duration: 0.2), value: shell.welcomeSeen)
        .animation(.easeOut(duration: 0.25), value: shell.settingsOpen)
        .modifier(ServerMenu())
    }
}

struct TabBar: View {
    @Environment(Shell.self) private var shell
    static let height: CGFloat = 60
    static let space: CGFloat = 60 + 21 + 12 - 34

    var body: some View {
        GeometryReader { geo in
            let slot = geo.size.width / 4
            let index = CGFloat(Tab.allCases.firstIndex(of: shell.tab) ?? 0)
            ZStack(alignment: .leading) {
                Capsule().fill(Theme.glassCapsule)
                    .frame(width: slot - 12, height: Self.height - 12)
                    .offset(x: 6 + index * slot)
                HStack(spacing: 0) {
                    slotButton(.server, "Server") { IconView(.houseLine, size: 21.33, color: tint(.server)) }
                    slotButton(.messages, "Messages") { IconView(.chatTeardropText, size: 21.33, color: tint(.messages)) }
                    slotButton(.search, "Search") { IconView(.magnifyingGlass, size: 21.33, color: tint(.search)) }
                    slotButton(.you, "You") {
                        Avatar(size: 25.33, image: shell.owl, picture: shell.picture).overlay(Circle().strokeBorder(Theme.glassRing, lineWidth: 1.33))
                            .onChange(of: shell.shownName, initial: true) { shell.drawOwl() }
                    }
                }
            }
            .animation(.spring(duration: 0.3), value: shell.tab)
        }
        .frame(height: Self.height)
        .glass()
        .padding(.horizontal, 21)
        .padding(.bottom, 21)
    }

    private func tint(_ tab: Tab) -> Color { shell.tab == tab ? Theme.accent : Theme.text }

    private func slotButton(_ tab: Tab, _ label: String, @ViewBuilder content: () -> some View) -> some View {
        Button {
            if shell.tab != tab {
                shell.tab = tab
            } else if tab == .server {
                shell.switcherOpen = true
            }
        } label: {
            content().frame(maxWidth: .infinity, maxHeight: .infinity).contentShape(Rectangle())
        }
        .tourTarget(tab == .you ? "you-tab" : nil)
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityAddTraits(shell.tab == tab ? [.isSelected, .isButton] : .isButton)
    }
}

private extension View {
    @ViewBuilder func glass() -> some View {
        if #available(iOS 26, *) {
            glassEffect(.regular.interactive(), in: Capsule())
        } else {
            background(.ultraThinMaterial, in: Capsule()).overlay(Capsule().strokeBorder(Theme.border, lineWidth: 1))
        }
    }
}

// Keyed by path, since the member list re-signs picture links every few minutes.
@MainActor private var avatars: [String: UIImage] = [:]

struct Avatar: View {
    var size: CGFloat
    var image: UIImage?
    var picture: URL?
    @State private var loaded: UIImage?

    var body: some View {
        if let picture {
            Group {
                if let shown = loaded ?? avatars[picture.path] { Image(uiImage: shown).resizable().scaledToFill() } else { Avatar(size: size, image: image) }
            }
            .frame(width: size, height: size).clipShape(Circle())
            .task(id: picture) {
                guard avatars[picture.path] == nil, let (data, response) = try? await URLSession.shared.data(from: picture),
                      (response as? HTTPURLResponse)?.statusCode == 200, let got = UIImage(data: data) else { return }
                avatars[picture.path] = got
                loaded = got
            }
        } else if let image {
            Image(uiImage: image).resizable().frame(width: size, height: size).clipShape(Circle())
        } else {
            Circle().fill(Theme.surfaceHover).frame(width: size, height: size)
        }
    }
}

struct GrytButton: View {
    enum Tone { case primary, neutral, ghost }
    enum Size { case small, medium, large }
    let title: String
    var tone = Tone.primary
    var size = Size.medium
    var wide = false
    var icon: Icon?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                if let icon { IconView(icon, size: size == .small ? 15 : 17, color: foreground) }
                Text(title).font(Theme.font(size == .large ? 16 : 14, 600)).foregroundStyle(foreground).lineLimit(1)
            }
            .padding(.horizontal, size == .large ? 24 : size == .small ? 16 : 20)
            .frame(maxWidth: wide ? .infinity : nil, minHeight: size == .large ? 48 : size == .small ? 36 : 40)
            .background(fill, in: Capsule())
        }
        .buttonStyle(PressScale())
    }

    private var fill: Color {
        switch tone {
        case .primary: Theme.accent
        case .neutral: Theme.surfaceRaised
        case .ghost: .clear
        }
    }

    private var foreground: Color {
        switch tone {
        case .primary: Theme.onAccent
        case .neutral: Theme.text
        case .ghost: Theme.muted
        }
    }
}

struct PressScale: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.scaleEffect(configuration.isPressed ? 0.96 : 1).animation(.easeOut(duration: 0.1), value: configuration.isPressed)
    }
}

struct ToastView: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        if let toast = shell.toast {
            VStack(alignment: .leading, spacing: 2) {
                Text(toast.title).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                if let detail = toast.detail { Text(detail).font(Theme.font(13)).foregroundStyle(Theme.muted) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
            .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
            .overlay(alignment: .leading) { Rectangle().fill(Theme.accent).frame(width: 3) }
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
            .padding(.horizontal, 16)
            .padding(.top, 8)
            .onTapGesture { shell.toast = nil }
            .task(id: toast.id) {
                try? await Task.sleep(for: .seconds(4))
                if shell.toast?.id == toast.id { shell.toast = nil }
            }
            .accessibilityAddTraits(.isStaticText)
        }
    }
}
