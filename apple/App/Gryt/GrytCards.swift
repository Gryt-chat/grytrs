import Gryt
import SwiftUI

struct InviteCard: View {
    @Environment(Shell.self) private var shell
    let url: String
    let invite: InviteLink
    let mine: Bool
    let open: () -> Void

    var body: some View {
        let view = mine ? invite.mine : invite.theirs
        let faded = invite.gone != nil
        VStack(alignment: .leading, spacing: 0) {
            Color(uiColor: invite.colour.flatMap(UIColor.init(hex:)) ?? UIColor(Theme.surfaceHover))
                .overlay { ServerImage(url: invite.banner.flatMap(URL.init(string:))) { $0.resizable().scaledToFill() } waiting: { _ in Color.clear } }
                .frame(height: invite.banner == nil ? 64 : 120)
                .clipped().opacity(faded ? 0.35 : 1)
            VStack(alignment: .leading, spacing: 10) {
                ServerImage(url: invite.icon.flatMap(URL.init(string:))) { $0.resizable().scaledToFill() } waiting: { _ in
                    Theme.surfaceHover.overlay { IconView(.planetFill, size: 32, color: Theme.muted) }
                }
                .frame(width: 64, height: 64).clipShape(Circle()).opacity(faded ? 0.5 : 1)
                .padding(4).background(Theme.surface, in: Circle())
                .padding(.leading, -4).padding(.top, -28)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: invite.name).font(Theme.font(18, 700)).foregroundStyle(Theme.text).lineLimit(1)
                    if let gone = invite.gone {
                        Text(verbatim: gone).font(Theme.font(14)).foregroundStyle(Theme.dangerText)
                    } else if invite.loading {
                        ProgressView().controlSize(.small).tint(Theme.muted)
                    } else {
                        Text(verbatim: view.line).font(Theme.font(14)).foregroundStyle(Theme.muted)
                    }
                }
                if let text = invite.description { Text(verbatim: text).font(Theme.font(14)).foregroundStyle(Theme.text) }
                if invite.members != nil || invite.expires != nil {
                    HStack(spacing: 16) {
                        if let members = invite.members { fact(.usersThreeFill, members) }
                        if let expires = invite.expires { fact(.clockFill, expires) }
                    }
                }
                if !faded {
                    HStack(spacing: 8) {
                        if let main = view.main {
                            CardButton(title: main, wide: true) { if view.open { open() } else { shell.accept(invite) } }
                        }
                        CopyLink(url: url, wide: view.main == nil)
                    }
                    .padding(.top, 4)
                }
            }
            .padding(.horizontal, 16).padding(.bottom, 16)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .modifier(CardFrame())
    }

    private func fact(_ icon: Icon, _ text: String) -> some View {
        HStack(spacing: 4) {
            IconView(icon, size: 14, color: Theme.muted)
            Text(verbatim: text).font(Theme.font(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
        }
    }
}

struct ThemeCard: View {
    @Environment(Shell.self) private var shell
    @Environment(\.colorScheme) private var scheme
    let url: String
    let theme: ThemeLink
    let mine: Bool
    let who: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let drawing = scheme == .dark ? theme.dark : theme.light {
                Canvas { ctx, size in
                    ctx.scaleBy(x: size.width / 1040, y: size.width / 1040)
                    for shape in drawing.shapes {
                        guard shape.count == 7, case let .op(hex) = shape[5], let colour = UIColor(hex: hex) else { continue }
                        let n = shape.map { if case let .n(v) = $0 { CGFloat(v) } else { CGFloat(0) } }
                        ctx.fill(Path(roundedRect: CGRect(x: n[0], y: n[1], width: n[2], height: n[3]), cornerRadius: n[4]), with: .color(Color(uiColor: colour).opacity(n[6])))
                    }
                }
                .background(Color(uiColor: UIColor(hex: drawing.bg) ?? .black))
                .aspectRatio(1040 / 620, contentMode: .fit)
                .accessibilityHidden(true)
            } else {
                Theme.surfaceHover.frame(height: 64).opacity(0.5)
            }
            VStack(alignment: .leading, spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: theme.name).font(Theme.font(18, 700)).foregroundStyle(Theme.text).lineLimit(1)
                    Text(verbatim: mine ? theme.mine : who.map { theme.theirs.replacingOccurrences(of: "{who}", with: $0) } ?? theme.anyone)
                        .font(Theme.font(14)).foregroundStyle(Theme.muted)
                }
                if let main = theme.main {
                    HStack(spacing: 8) {
                        CardButton(title: main, wide: true, action: use)
                        CopyLink(url: url)
                    }
                }
            }
            .padding(.horizontal, 16).padding(.top, 14).padding(.bottom, 16)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .modifier(CardFrame())
    }

    private func use() {
        if theme.using == true { return shell.show(tr("You’re using this theme")) }
        if let saved = theme.saved { shell.themeId = saved } else { shell.saveTheme(url, name: theme.name) }
    }
}

private struct CopyLink: View {
    let url: String
    var wide = false
    @State private var copied = false

    var body: some View {
        CardButton(title: copied ? tr("Copied") : tr("Copy link"), tone: .neutral, icon: .copyFill, wide: wide) {
            UIPasteboard.general.string = url
            copied = true
            Task {
                try? await Task.sleep(for: .seconds(1.5))
                copied = false
            }
        }
    }
}
