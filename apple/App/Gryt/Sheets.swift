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
                        .accessibilityLabel(tr("Close"))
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
                    Text(tr("Your servers")).font(Theme.font(22, 800)).foregroundStyle(Theme.text)
                        .padding(.horizontal, 8).padding(.bottom, 12)
                    ForEach(shell.servers) { server in
                        ServerRow(server: server) { shell.heldServer = HeldServer(server: server, frame: $0) }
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
                        Text(tr("Add a server")).font(Theme.font(16, 500)).foregroundStyle(Theme.text)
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
}

struct HeldServer {
    let server: JoinedServer
    let frame: CGRect
}

private struct ServerRow: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    var hold: ((CGRect) -> Void)?
    @State private var frame = CGRect.zero

    var body: some View {
        let active = server.host == shell.activeHost
        Button { shell.pick(server) } label: {
            HStack(spacing: 12) {
                ServerIcon(server: server, size: 48)
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.text, lineWidth: active ? 2 : 0))
                VStack(alignment: .leading, spacing: 0) {
                    Text(server.name).font(Theme.font(17, 700)).foregroundStyle(Theme.text).lineLimit(1)
                    Text(server.host).font(Theme.font(14)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
                if let counts = shell.connections[server.host]?.unread {
                    UnreadPill(count: counts.unread.values.reduce(0, +) + counts.threadUnread.values.reduce(0, +), mentions: counts.mentions.values.reduce(0, +))
                }
            }
            .padding(8)
            .background(active ? Theme.surfaceHover : .clear, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
            .contentShape(Rectangle())
        }
        .buttonStyle(TapOnly())
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame = $0 }
        .holds(enabled: hold != nil) { hold?(frame) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(active ? [.isSelected, .isButton] : .isButton)
        .accessibilityAction { shell.pick(server) }
        .accessibilityAction(named: tr("More")) { hold?(frame) }
    }
}

struct ServerHoldMenu: View {
    @Environment(Shell.self) private var shell
    let held: HeldServer

    var body: some View {
        let notify = DmAction(icon: .bellFill, label: tr("Notifications")) { shell.levelFor = held.server }
        let hide = shell.connections[held.server.host].map { c in
            DmAction(icon: .bellSlashFill, label: c.hideMuted ? tr("Show muted channels") : tr("Hide muted channels")) { c.ask(.hideMuted(!c.hideMuted)) }
        }
        let at = shell.servers.firstIndex { $0.host == held.server.host } ?? 0
        let moves = [at > 0 ? DmAction(icon: .arrowUpBold, label: tr("Move up")) { shell.moveServer(at, to: at - 1) } : nil,
                     at + 1 < shell.servers.count ? DmAction(icon: .arrowDownBold, label: tr("Move down")) { shell.moveServer(at, to: at + 1) } : nil].compactMap { $0 }
        let actions = shell.serverActions(held.server)
        HoldLift(frame: held.frame, actions: Array(actions.dropLast()) + [notify] + (hide.map { [$0] } ?? []) + moves + actions.suffix(1)) { shell.heldServer = nil } held: {
            ServerRow(server: held.server).background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
        }
    }
}

extension Shell {
    func moveServer(_ at: Int, to: Int) {
        guard servers.indices.contains(at), servers.indices.contains(to) else { return }
        withAnimation(.easeOut(duration: 0.2)) { servers.swapAt(at, to) }
    }

    // What you can do with a server, under its name and when you hold it in the list. Leaving is last.
    func serverActions(_ server: JoinedServer) -> [DmAction] {
        let here = server.host == activeHost, c = connections[server.host]
        let pages = here ? (c?.rights?.tabs ?? []).compactMap { AdminPage.entry($0)?.page } : []
        let open = c?.overview.flatMap { $0.join == "open" ? $0.link : nil }
        let invite = pages.contains(.invites) ? DmAction(icon: .userPlusFill, label: tr("Invite people")) { self.openSettings(at: .invites) }
            : open.map { link in DmAction(icon: .linkFill, label: tr("Copy invite link")) { self.copyInvite(link) } }
        return [
            invite,
            DmAction(icon: .copyFill, label: tr("Copy address")) { self.copyAddress(server.host) },
            (c?.unread.waiting ?? 0) > 0 ? DmAction(icon: .checkCircleFill, label: tr("Mark as read")) { c?.markRead() } : nil,
            here && c?.managesChannels == true ? DmAction(icon: .hashBold, label: tr("Create channel")) { (self.switcherOpen, self.channelEditing) = (false, ChannelEditing()) } : nil,
            pages.isEmpty ? nil : DmAction(icon: .gearSixFill, label: tr("Server settings")) { self.openSettings() },
            DmAction(icon: .doorOpenFill, label: trf("Leave {name}", ["name": server.name]), danger: true) { self.leaving = server },
        ].compactMap { $0 }
    }
}

// The dropdown under a server's name.
struct ServerActions: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer

    var body: some View {
        let actions = shell.serverActions(server)
        ForEach(actions.dropLast()) { a in Button(a.label, action: a.run) }
        Menu(tr("Notifications")) {
            Picker(tr("Notifications"), selection: Binding { shell.notify?.servers[server.host] } set: { shell.setNotify(.notifySet(host: server.host, level: $0)) }) {
                Text(tr("Default")).tag(String?.none)
                ForEach(notifyLevels, id: \.0) { Text(tr($1)).tag(String?.some($0)) }
            }
        }
        if let c = shell.connections[server.host] {
            Toggle(tr("Hide muted channels"), isOn: Binding { c.hideMuted } set: { c.ask(.hideMuted($0)) })
        }
        if let leave = actions.last { Button(leave.label, role: .destructive, action: leave.run) }
    }
}

struct ServerDialogs: ViewModifier {
    @Environment(Shell.self) private var shell

    func body(content: Content) -> some View {
        @Bindable var shell = shell
        content
            .confirmationDialog(shell.levelFor?.name ?? "", isPresented: present($shell.levelFor), titleVisibility: .visible, presenting: shell.levelFor) { server in
                let now = shell.notify?.servers[server.host]
                ForEach([(String?.none, tr("Default"))] + notifyLevels.map { ($0, tr($1)) }, id: \.1) { level, label in
                    Button(level == now ? "\(label) ✓" : label) { shell.setNotify(.notifySet(host: server.host, level: level)) }
                }
            } message: { _ in Text(tr("Notifications")) }
            .alert(trf("Leave {name}?", ["name": shell.leaving?.name ?? ""]), isPresented: present($shell.leaving), presenting: shell.leaving) { server in
                Button(tr("Leave"), role: .destructive) {
                    shell.leave(server.host)
                    shell.switcherOpen = false
                }
                Button(tr("Cancel"), role: .cancel) {}
            } message: { Text("\($0.host)\n\n" + tr("It goes off your list. You will need an invite to come back, unless the server lets anyone join.")) }
    }

    private func present(_ item: Binding<JoinedServer?>) -> Binding<Bool> {
        Binding(get: { item.wrappedValue != nil }, set: { if !$0 { item.wrappedValue = nil } })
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
                Text(tr("Add a server")).font(Theme.font(21, 700)).foregroundStyle(Theme.text)
                Spacer()
                Button { shell.addServerOpen = false } label: {
                    IconView(.xBold, size: 18, color: Theme.muted).frame(width: 34, height: 34)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(tr("Close"))
            }
            TextField("", text: $input, prompt: Text(tr("Invite link or address")).foregroundStyle(Theme.muted))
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
                .accessibilityLabel(tr("Invite link or server address"))
            if input.trimmingCharacters(in: .whitespaces).isEmpty {
                Button {
                    let text = UIPasteboard.general.string?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                    if text.isEmpty { shell.show(tr("Nothing to paste. Copy an invite link first.")) } else { input = text }
                } label: {
                    HStack(spacing: 6) {
                        IconView(.clipboardText, size: 15, color: Theme.muted)
                        Text(tr("Paste invite link")).font(Theme.font(13.5)).foregroundStyle(Theme.text)
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 32)
                    .overlay(Capsule().strokeBorder(Theme.border))
                }
                .buttonStyle(PressScale())
            } else {
                GrytButton(title: tr("Add this server"), size: .large, wide: true) { shell.add(input) }
            }
            if shell.lanBlocked {
                Button {
                    if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                } label: {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(tr("Gryt cannot see your network")).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                        Text(tr("Local network access is off, so nothing here can be found. Turn it on in Settings. You can still add a server by address."))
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
                Button { if added { shell.show(trf("{name} is already in your list", ["name": found.name])) } else { input = found.addr } } label: {
                    HStack {
                        Text(found.name).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                        Spacer()
                        Text(added ? trf("{address} · already added", ["address": found.addr]) : found.addr).font(Theme.font(12)).foregroundStyle(Theme.muted)
                    }
                    .padding(.horizontal, 14)
                    .frame(minHeight: 40)
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                    .opacity(added ? 0.5 : 1)
                }
                .buttonStyle(PressScale())
            }
            if shell.looking && shell.lanServers.isEmpty {
                Text(tr("Looking…")).font(Theme.font(13.5)).foregroundStyle(Theme.muted)
            } else if !shell.looking && !shell.lanBlocked {
                if shell.lanNothing && shell.lanServers.isEmpty {
                    Text(tr("Nothing found. A server only shows up here if it is discoverable.")).font(Theme.font(13.5)).foregroundStyle(Theme.muted)
                }
                Button { shell.lookOnNetwork() } label: {
                    Text(shell.lanNothing ? tr("Look again") : tr("Look on this network")).font(Theme.font(13.5)).foregroundStyle(Theme.text)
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
                    Text(tr("Maintains Gryt")).font(Theme.font(12)).foregroundStyle(Theme.muted)
                }
            }
            VStack(alignment: .leading, spacing: 12) {
                Text(tr("Hey there! 👋 Welcome to Gryt!"))
                Text(tr("I’m really glad you’re here, and that you decided to give it a go. It’s all built by me, a senior product engineer from Norway 🇳🇴"))
                Text(tr("It’s just me keeping it running, so some things are still a bit rough around the edges. If something breaks, please tell me. There’s a Give feedback button in settings."))
                Text(tr("Enjoy Gryt! 😊"))
            }
            .font(Theme.font(14))
            .foregroundStyle(Theme.text)
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
            .padding(.top, 16)
            GrytButton(title: tr("Get started"), wide: true) { shell.welcomeSeen = true }
                .padding(.top, 16)
        }
        .padding(20)
        .sheetLook()
    }
}
