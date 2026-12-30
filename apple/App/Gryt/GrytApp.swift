import Gryt
import SwiftUI

@main
struct GrytApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate

    init() {
        Theme.registerFonts()
    }

    var body: some Scene {
        WindowGroup {
            if let shell = delegate.accounts.shell {
                ShellView().id("\(delegate.accounts.list?.active ?? "") \(shell.language) \(shell.languageCame)").environment(shell).environment(delegate.accounts)
                    .overlay { if shell.awaitingLanguage { Splash().environment(shell).transition(.opacity) } }
                    .animation(.easeOut(duration: 0.25), value: shell.awaitingLanguage)
                    // Out here, so it stays open when a language arrives and the rest is drawn again.
                    .sheet(isPresented: Bindable(shell).addingLanguage) { LanguageAdd().environment(shell) }
            } else {
                Switching(name: delegate.accounts.switching ?? "")
            }
        }
    }
}

private struct Splash: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        Theme.bg.ignoresSafeArea()
            .overlay { Image(uiImage: UIImage(named: "logo") ?? UIImage()).resizable().frame(width: 72, height: 72).clipShape(Circle()).ignoresSafeArea() }
            .accessibilityHidden(true)
            .task { if (try? await Task.sleep(for: .seconds(5))) != nil { shell.awaitingLanguage = false } }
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
            .onChange(of: shell.worn, initial: true) {
                if shell.worn != nil || shell.openDm != nil { return Palette.shared.worn = shell.worn }
                // The page keeps its colours until it has slid away.
                Task {
                    try? await Task.sleep(for: .milliseconds(250))
                    if shell.worn == nil { withAnimation(.easeOut(duration: 0.15)) { Palette.shared.worn = nil } }
                }
            }
            .environment(\.twoPane, twoPane)
            .environment(\.emojiServer, shell.connection)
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
            .task(id: shell.tourDue) {
                guard let due = shell.tourDue, (try? await Task.sleep(for: .seconds(1.5))) != nil, shell.tourDue == due else { return }
                (shell.tourAsks, shell.touring) = (true, due)
            }
            .alert(trf("Notifications from {server}?", ["server": shell.pushAsking?.name ?? ""]), isPresented: Binding(get: { shell.pushAsking != nil }, set: { _ in }), presenting: shell.pushAsking) { server in
                Button(tr("Not now"), role: .cancel) { shell.answerPush(server.host, false) }
                Button(tr("Turn on")) { shell.answerPush(server.host, true) }
            } message: { _ in
                Text(tr("Get the notifications you'd get with the app open, even when it's closed."))
            }
            .alert(shell.approveAsks.first?.ask.title ?? "", isPresented: Binding(get: { !shell.approveAsks.isEmpty }, set: { _ in }), presenting: shell.approveAsks.first?.ask) { ask in
                Button(ask.approve) { shell.answerApprove(true) }
                Button(ask.notMe) { shell.answerApprove(false) }
            } message: { ask in
                Text(ask.body)
            }
    }

    private func content(tab: Binding<Tab>, twoPane: Bool) -> some View {
        ZStack(alignment: .bottom) {
            Theme.bg.ignoresSafeArea()
            TabView(selection: tab) {
                ServerTab().background { NoBounce() }.tag(Tab.server)
                MessagesTab().tag(Tab.messages)
                InboxScreen().tag(Tab.notices)
                YouScreen().tag(Tab.you)
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
            // Under the chats, so it's there behind one that slides away.
            TabBar().ignoresSafeArea(.all, edges: .bottom)
            if !twoPane { ChannelLayer() }
            DmLayer()
        }
        .overlay(alignment: twoPane ? .bottomLeading : .bottomTrailing) {
            if !shell.callOpen, let c = shell.inCall, let call = c.call {
                CallButton(connection: c, call: call).padding(.horizontal, 21).padding(.bottom, TabBar.height + 21 + 12)
            }
        }
        .overlay { MembersDrawer() }
        .overlay { ServerSwitcher() }
        .overlay { if let held = shell.heldDm { ChatRowMenu(row: held) } }
        .overlay { if let held = shell.heldServer { ServerHoldMenu(held: held) } }
        .animation(.easeOut(duration: 0.15), value: shell.heldDm != nil || shell.heldServer != nil)
        .overlay { if shell.requestsOpen { RequestsScreen().swipeBack { shell.requestsOpen = false }.transition(.move(edge: .trailing)) } }
        .overlay { if shell.messageRequestsOpen { MessageRequestsScreen().swipeBack { shell.messageRequestsOpen = false }.transition(.move(edge: .trailing)) } }
        .overlay { if shell.newMessageOpen { NewMessageScreen().transition(.move(edge: .trailing)) } }
        .overlay {
            if shell.settingsOpen, let server = shell.server, let c = shell.connection {
                ServerSettingsScreen(server: server, connection: c).swipeBack(enabled: shell.settingsPath.isEmpty) { shell.settingsOpen = false }.transition(.move(edge: .trailing))
            }
        }
        .overlay { if let kind = shell.touring { TourOverlay(kind: kind).id(kind) } }
        .overlay { if shell.backupUnreachable { BackupUnreachable().transition(.opacity) } }
        .animation(.easeOut(duration: 0.2), value: shell.backupUnreachable)
        .background { NoticesWindow(shell: shell) }
        .background { ShellSheets() }
        .animation(.easeOut(duration: 0.25), value: shell.newMessageOpen)
        .animation(.easeOut(duration: 0.25), value: shell.requestsOpen)
        .animation(.easeOut(duration: 0.25), value: shell.messageRequestsOpen)
        .animation(.easeOut(duration: 0.25), value: shell.settingsOpen)
        .modifier(ServerDialogs())
    }
}

// The sheets any screen can open.
private struct ShellSheets: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        @Bindable var shell = shell
        Color.clear
            .sheet(isPresented: Binding { !shell.welcomeSeen && !shell.awaitingLanguage } set: { if !$0 { shell.welcomeSeen = true } }) { Welcome() }
            .sheet(isPresented: present($shell.card)) {
                if let open = shell.card, let c = shell.connections[open.host] { MemberCardSheet(open: open, connection: c) }
            }
            .sheet(isPresented: $shell.addServerOpen) { AddServerSheet() }
            .sheet(isPresented: present($shell.share)) { if let share = shell.share { ShareSheet(share: share) } }
            .sheet(isPresented: present($shell.groupSettings)) {
                if let t = shell.groupSettings, let c = shell.connections[t.host], let group = c.conversations.first(where: { $0.id == t.id }) { GroupSettingsSheet(connection: c, group: group) }
            }
            .sheet(item: $shell.channelEditing) { editing in if let c = shell.connection { ChannelEditor(connection: c, editing: editing) } }
            .sheet(isPresented: Binding { shell.callOpen && shell.inCall?.call != nil } set: { if !$0 { shell.callOpen = false } }) {
                if let c = shell.inCall, let call = c.call { CallSheet(connection: c, call: call) }
            }
            .sheet(isPresented: present($shell.termsWaiting)) { TermsPrompt() }
    }

    private func present<T>(_ item: Binding<T?>) -> Binding<Bool> { Binding { item.wrappedValue != nil } set: { if !$0 { item.wrappedValue = nil } } }
}

struct TabBar: View {
    @Environment(Shell.self) private var shell
    static let height: CGFloat = 60
    static let space: CGFloat = 60 + 21 + 12 - 34

    var body: some View {
        GeometryReader { geo in
            let slot = geo.size.width / 4
            let waiting = shell.dmsWaiting
            let index = CGFloat(Tab.allCases.firstIndex(of: shell.tab) ?? 0)
            ZStack(alignment: .leading) {
                Capsule().fill(Theme.glassCapsule)
                    .frame(width: slot - 12, height: Self.height - 12)
                    .offset(x: 6 + index * slot)
                HStack(spacing: 0) {
                    slotButton(.server, tr("Server")) { icon(.server, .houseLine, .houseLineFill) }
                    slotButton(.messages, waiting > 0 ? trf("Messages, {count} unread", ["count": waiting]) : tr("Messages")) {
                        icon(.messages, .chatTeardropText, .chatTeardropTextFill).overlay(alignment: .topTrailing) { TabCount(count: waiting) }
                    }
                    slotButton(.notices, shell.inbox.unseen > 0 ? trf("Notifications, {count} new", ["count": shell.inbox.unseen]) : tr("Notifications")) {
                        icon(.notices, .bell, .bellFill).overlay(alignment: .topTrailing) { TabCount(count: shell.inbox.unseen) }
                    }
                    slotButton(.you, tr("You")) {
                        Avatar(size: 25.33, image: shell.owl, picture: shell.picture).overlay(Circle().strokeBorder(Theme.glassRing, lineWidth: 1.33))
                            .onChange(of: shell.shownName, initial: true) { shell.drawOwl() }
                    }
                }
            }
            .animation(.spring(duration: 0.3), value: shell.tab)
        }
        .frame(height: Self.height)
        .glass(in: Capsule(), tint: shell.themeId == nil ? nil : Theme.surface.opacity(0.6))
        .padding(.horizontal, 21)
        .padding(.bottom, 21)
    }

    private func icon(_ tab: Tab, _ line: Icon, _ fill: Icon) -> some View {
        let on = shell.tab == tab
        return IconView(on ? fill : line, size: 21.33, color: on ? Theme.accent : Theme.text)
    }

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

private struct TabCount: View {
    let count: Int

    var body: some View {
        if count > 0 {
            Text(count > 99 ? "99+" : "\(count)").font(Theme.font(11, 700)).monospacedDigit().foregroundStyle(Theme.onUnread)
                .padding(.horizontal, 5).frame(minWidth: 18, minHeight: 18).background(Theme.unread, in: Capsule())
                .fixedSize().offset(x: 10, y: -7)
        }
    }
}

// The top of every tab, so nothing moves when you switch between them.
enum TabHeader { static let height: CGFloat = 60 }

struct HeaderButton: View {
    let icon: Icon
    let label: String
    // Over a picture or a colour the glass is filled, or the icon would sink into it.
    var filled = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            IconView(icon, size: 20).frame(width: 44, height: 44).glass(in: Circle(), tint: filled ? Theme.surface.opacity(0.7) : nil).contentShape(Circle())
        }
        .buttonStyle(PressScale()).accessibilityLabel(label)
    }
}

// For controls that float over content, never for the content itself.
extension View {
    @ViewBuilder func glass(in shape: some InsettableShape, interactive: Bool = true, tint: Color? = nil) -> some View {
        if #available(iOS 26, *) {
            glassEffect(.regular.tint(tint).interactive(interactive), in: shape)
        } else {
            background(tint ?? .clear, in: shape).background(.regularMaterial, in: shape).overlay(shape.strokeBorder(Theme.border, lineWidth: 1))
        }
    }
}

// Keyed by path, since the member list re-signs picture links every few minutes.

struct Avatar: View {
    var size: CGFloat
    var image: UIImage?
    var picture: URL?
    var initial: String?
    // Still in lists, moving where it's the main thing, like on desktop.
    var moves: Bool?

    var body: some View {
        let moves = moves ?? (size > 56)
        ServerImage(url: picture, moves: moves, side: moves ? ServerFiles.whole : ServerFiles.face) { $0.resizable().scaledToFill() } waiting: { _ in
            if let image { Image(uiImage: image).resizable() } else { Theme.surfaceHover.overlay { if let initial { Text(verbatim: initial).font(Theme.font(size * 0.42, 600)).foregroundStyle(Theme.text) } } }
        }
        .frame(width: size, height: size).clipShape(Circle())
    }
}

struct GrytButton: View {
    enum Tone { case primary, neutral, ghost, danger }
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
        case .ghost, .danger: .clear
        }
    }

    private var foreground: Color {
        switch tone {
        case .primary: Theme.onAccent
        case .neutral: Theme.text
        case .ghost: Theme.muted
        case .danger: Theme.dangerText
        }
    }
}

struct PressScale: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.scaleEffect(configuration.isPressed ? 0.96 : 1).animation(.easeOut(duration: 0.1), value: configuration.isPressed)
    }
}

// An incoming call and the latest toast, in a window of their own: a sheet covers everything in the app's.
private struct Notices: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        ZStack(alignment: .top) {
            if let c = shell.connections.values.first(where: { $0.ringing != nil }), let ring = c.ringing {
                IncomingCallCard(connection: c, ring: ring).transition(.move(edge: .top).combined(with: .opacity))
            }
            ToastView()
        }
    }
}

private struct NoticesWindow: UIViewRepresentable {
    let shell: Shell

    final class Anchor: UIView {
        var over: UIWindow?
        // No taller than what it shows, so touches and the status bar stay with the app under it.
        func fit(_ shown: Bool) {
            guard let window, let scene = window.windowScene else { return }
            let over = over ?? UIWindow(windowScene: scene)
            self.over = over
            over.overrideUserInterfaceStyle = window.traitCollection.userInterfaceStyle
            over.backgroundColor = .clear
            over.windowLevel = .normal + 1
            if over.rootViewController == nil { over.rootViewController = host }
            over.isHidden = false
            let width = window.bounds.width
            over.frame = CGRect(x: 0, y: window.safeAreaInsets.top, width: width, height: shown ? host.sizeThatFits(in: CGSize(width: width, height: .greatestFiniteMagnitude)).height : 0)
        }
        lazy var host: UIHostingController<AnyView> = {
            let host = UIHostingController(rootView: AnyView(EmptyView()))
            host.view.backgroundColor = .clear
            host.safeAreaRegions = []
            return host
        }()
    }

    func makeUIView(context: Context) -> Anchor {
        let view = Anchor()
        view.host.rootView = AnyView(Notices().environment(shell))
        return view
    }

    func updateUIView(_ view: Anchor, context: Context) {
        let shown = shell.toast != nil || shell.connections.values.contains { $0.ringing != nil }
        DispatchQueue.main.async { view.fit(shown) }
    }
}

private struct ToastView: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        if let toast = shell.toast {
            VStack(alignment: .leading, spacing: 2) {
                Text(toast.title).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                if let detail = toast.detail { Text(detail).font(Theme.font(13)).foregroundStyle(Theme.muted) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 16).padding(.vertical, 12)
            .glass(in: RoundedRectangle(cornerRadius: Theme.radiusLg), interactive: false)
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
