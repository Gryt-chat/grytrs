import Gryt
import SwiftUI

struct LinkCards: View {
    @Environment(Shell.self) private var shell
    let urls: [String]
    let message: Message
    let mine: Bool
    let connection: ServerConnection

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(urls, id: \.self) { url in
                switch connection.linkCards[url] {
                case nil: LinkPending(url: url).onAppear { ask(url) }
                case let .some(card?): drawn(url, card)
                case .some(nil): EmptyView()
                }
            }
        }
        .frame(maxWidth: 400, alignment: .leading)
    }

    @ViewBuilder private func drawn(_ url: String, _ card: LinkCard) -> some View {
        // Who's live, who's in and which theme is on can change while the card stands here.
        let now = "\(shell.servers.count) \(shell.themeId ?? "") \(shell.yourThemes.count)"
        if let invite = card.invite {
            InviteCard(url: url, invite: invite, mine: mine) { ask(url, open: true) }.task(id: now) { ask(url) }
        } else if let theme = card.theme {
            ThemeCard(url: url, theme: theme, mine: mine, who: message.nickname ?? connection.members.first { $0.id == message.senderId }?.name).task(id: now) { ask(url) }
        } else if let ask = card.ask, !mine, !shell.loadedLinks.contains(url), !shell.trustedPictureHosts.contains(ask.host) {
            LinkConsent(url: url, card: card, ask: ask)
        } else if let twitch = card.twitch {
            TwitchCard(url: url, channel: twitch, player: card.player).task { self.ask(url) }
        } else {
            LinkCardView(url: url, card: card)
        }
    }

    private func ask(_ url: String, open: Bool = false) {
        connection.preview(url, in: message.conversationId, hosts: shell.servers.map(\.host), theme: shell.themeId, open: open)
    }
}

private func hostname(_ url: String) -> String { URL(string: url)?.host ?? url }

private struct LinkCardView: View {
    @Environment(Shell.self) private var shell
    @Environment(\.colorScheme) private var scheme
    @Environment(\.openURL) private var openURL
    let url: String
    let card: LinkCard
    @State private var shown = false
    @State private var tall: CGFloat?
    @State private var id = UUID()

    var body: some View {
        if let player = card.player { media(player, card.image.flatMap(URL.init(string:)).flatMap { card.ownImage == true || $0.scheme == "https" ? $0 : nil }) } else { page }
    }

    @ViewBuilder private var page: some View {
        // The picture and favicon load from the site itself, which sees who looked.
        let picturesOk = card.ownImage == true || shown || shell.trustedPictureHosts.contains(card.host)
        let accent = card.colour(scheme)
        Button { if let link = URL(string: url) { openURL(link) } } label: {
            HStack(spacing: 0) {
                VStack(alignment: .leading, spacing: 0) {
                    HStack(alignment: .top, spacing: 0) {
                        VStack(alignment: .leading, spacing: 4) {
                            HStack(spacing: 8) {
                                if let logo = card.logo {
                                    SiteLogo(logo: logo, size: 14, color: accent)
                                } else if picturesOk, let favicon = card.favicon.flatMap(URL.init(string:)) {
                                    AsyncImage(url: favicon) { $0.resizable().scaledToFit() } placeholder: { IconView(.globeFill, size: 14, color: accent) }
                                        .frame(width: 14, height: 14).clipShape(RoundedRectangle(cornerRadius: 2))
                                } else {
                                    IconView(.globeFill, size: 14, color: accent)
                                }
                                Text(verbatim: card.site).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1)
                            }
                            if let title = card.title {
                                Text(verbatim: title).font(Theme.font(14.5, 600)).foregroundStyle(Theme.text).lineLimit(2)
                            }
                            if let subtitle = card.subtitle {
                                Text(verbatim: subtitle).font(Theme.font(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
                            }
                            if let description = card.description {
                                Text(verbatim: description).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(3)
                            }
                            if let failure = card.failure {
                                Text(verbatim: failure).font(Theme.font(12.5, italic: true)).foregroundStyle(Theme.muted)
                            }
                            if card.image != nil && !picturesOk {
                                HStack(spacing: 12) {
                                    Button(tr("Show picture")) { shown = true }.font(Theme.font(12.5, 600)).foregroundStyle(Theme.accentText)
                                    Button(trf("Always for {host}", ["host": card.host])) { shell.trustedPictureHosts.append(card.host) }.font(Theme.font(12.5)).foregroundStyle(Theme.muted)
                                }
                                .buttonStyle(TapOnly()).padding(.top, 4)
                            }
                            if card.title == nil && card.description == nil && card.failure == nil {
                                Text(verbatim: hostname(url)).font(Theme.font(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
                            }
                        }
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        if card.thumbnail, picturesOk, let image = card.image.flatMap(URL.init(string:)) {
                            picture(image).frame(width: 72, height: 72).clipShape(RoundedRectangle(cornerRadius: 8)).padding([.top, .trailing, .bottom], 12)
                        }
                    }
                    if !card.thumbnail, picturesOk, let image = card.image.flatMap(URL.init(string:)) {
                        picture(image).frame(maxWidth: .infinity).aspectRatio(card.ratio, contentMode: .fit).frame(maxHeight: 200).clipped()
                    }
                }
            }
            .background(Theme.surface)
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
        }
        .buttonStyle(TapOnly())
        .accessibilityLabel(card.title.map { "\(card.site): \($0)" } ?? url)
        .accessibilityAddTraits(.isLink)
    }

    // Nothing loads from the site until play is tapped. Starting one stops the last.
    @ViewBuilder private func media(_ player: LinkPlayerPlace, _ image: URL?) -> some View {
        let sound = player.height < 200
        Group {
            if shell.playingLink == id { LinkPlayer(src: scheme == .dark ? player.src : player.srcLight ?? player.src, width: player.pageWidth) { tall = $0 } } else {
                Theme.surfaceHover
                .overlay { if let image { picture(image) } }
                .overlay { IconView(.playFill, size: 22, color: .white).frame(width: 48, height: 48).background(.black.opacity(0.65), in: Circle()) }
                .overlay(alignment: .top) {
                    HStack(spacing: 8) {
                        if let logo = card.logo { SiteLogo(logo: logo, size: 16, color: .white) }
                        Text(verbatim: card.title ?? card.ask?.name ?? card.site).font(Theme.font(14, 600)).foregroundStyle(.white).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 14).padding(.top, 12).padding(.bottom, 24)
                        .background(LinearGradient(colors: [.black.opacity(0.65), .clear], startPoint: .top, endPoint: .bottom))
                }
                .contentShape(Rectangle())
                .onTapGesture(perform: play)
                .accessibilityElement(children: .ignore).accessibilityLabel(trf("Play {name}", ["name": card.title ?? card.site])).accessibilityAddTraits(.isButton)
            }
        }
        .frame(maxWidth: .infinity)
        .modifier(MediaShape(ratio: sound || (tall != nil && shell.playingLink == id) ? nil : CGFloat(player.width) / CGFloat(max(player.height, 1)), height: tall ?? CGFloat(player.height)))
        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
        .onAppear {
            guard shell.openedLink == url else { return }
            shell.openedLink = nil
            if image == nil || LinkPlayer.isPost(player.src) { play() }
        }
        .onDisappear { if shell.playingLink == id { shell.playingLink = nil } }
    }

    private func play() {
        shell.voicePlayer.stop()
        shell.playingLink = id
    }

    private struct MediaShape: ViewModifier {
        let ratio: CGFloat?
        let height: CGFloat

        func body(content: Content) -> some View {
            if let ratio { Color.clear.aspectRatio(ratio, contentMode: .fit).frame(maxHeight: 480).overlay { content } } else { content.frame(height: height) }
        }
    }

    private func picture(_ url: URL) -> some View {
        ServerImage(url: url, fades: true) { $0.resizable().scaledToFill() } waiting: { _ in Blur(png: card.blur) }
            .accessibilityLabel(card.imageAlt ?? card.title ?? "")
    }
}

extension Shell {
    // Asked for with their messages, so a card has its size before anybody scrolls to it.
    func fetchCards(_ connection: ServerConnection, _ list: [Message]) {
        for m in list { for url in m.links ?? [] where connection.linkCards[url] == nil && connection.cardsAsked.insert(url).inserted {
            connection.preview(url, in: m.conversationId, hosts: servers.map(\.host), theme: themeId)
        } }
    }
}

@MainActor extension LinkCard {
    func colour(_ scheme: ColorScheme) -> Color { (scheme == .dark ? accent : accentLight).flatMap(UIColor.init(hex:)).map(Color.init(uiColor:)) ?? Theme.accent }
}

struct SiteLogo: View {
    let logo: [[OwlNumber]]
    let size: CGFloat
    let color: Color

    var body: some View {
        Canvas { ctx, size in
            ctx.scaleBy(x: size.width / 24, y: size.height / 24)
            ctx.fill(Path(segments: logo), with: .color(color))
        }
        .frame(width: size, height: size)
    }
}

// Nothing has loaded from the site yet, and nothing does until one of these is tapped.
private struct LinkConsent: View {
    @Environment(Shell.self) private var shell
    @Environment(\.colorScheme) private var scheme
    let url: String
    let card: LinkCard
    let ask: LinkAsk

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                if let logo = card.logo { SiteLogo(logo: logo, size: 20, color: card.colour(scheme)) } else { IconView(.playFill, size: 20, color: Theme.muted) }
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: ask.name).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                    Text(verbatim: ask.line).font(Theme.font(12.5)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                }
            }
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 8) { buttons }
                VStack(alignment: .leading, spacing: 4) { buttons }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .modifier(CardFrame())
    }

    @ViewBuilder private var buttons: some View {
        CardButton(title: ask.load, tone: .neutral) {
            shell.openedLink = url
            shell.loadedLinks.insert(url)
        }
        CardButton(title: ask.always, tone: .ghost) {
            shell.openedLink = url
            shell.trustedPictureHosts.append(ask.host)
        }
    }
}

struct CardFrame: ViewModifier {
    func body(content: Content) -> some View {
        content.background(Theme.surface)
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
    }
}

// Holding it opens the message menu, so it can't be a button that also fires on release.
struct CardButton: View {
    let title: String
    var tone = GrytButton.Tone.primary
    var icon: Icon?
    var wide = false
    let action: () -> Void

    var body: some View {
        let ink = tone == .primary ? Theme.onAccent : tone == .neutral ? Theme.text : Theme.muted
        Button(action: action) {
            HStack(spacing: 6) {
                if let icon { IconView(icon, size: 16, color: ink) }
                Text(verbatim: title).font(Theme.font(14, 600)).foregroundStyle(ink).lineLimit(1).minimumScaleFactor(0.8)
            }
            .padding(.horizontal, tone == .ghost ? 8 : 16)
            .frame(maxWidth: wide ? .infinity : nil, minHeight: 40)
            .background(tone == .primary ? Theme.accent : tone == .neutral ? Theme.surfaceHover : .clear, in: Capsule())
        }
        .buttonStyle(TapOnly())
    }
}

private struct LinkPending: View {
    let url: String

    var body: some View {
        HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 8) {
                Text(verbatim: hostname(url)).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1)
                GeometryReader { g in
                    VStack(alignment: .leading, spacing: 8) {
                        RoundedRectangle(cornerRadius: 4).fill(Theme.surfaceHover).frame(width: g.size.width * 0.7, height: 12)
                        RoundedRectangle(cornerRadius: 4).fill(Theme.surfaceHover).frame(width: g.size.width * 0.45, height: 10)
                    }
                }
                .frame(height: 30)
            }
            .padding(12)
        }
        // As tall as a card with a small picture, which most turn into.
        .frame(minHeight: 96)
        .background(Theme.surface)
        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
        .accessibilityLabel(trf("Loading preview for {site}", ["site": hostname(url)]))
    }
}

struct LinkPicturesRow: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(tr("Link pictures")).font(Theme.font(16, 500)).foregroundStyle(Theme.text)
            Text(shell.trustedPictureHosts.isEmpty
                ? tr("A link's picture loads from its site, which sees who looked, so it waits until you tap Show picture.")
                : tr("These load straight away. The rest wait until you tap Show picture."))
                .font(Theme.font(13)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
            ForEach(shell.trustedPictureHosts, id: \.self) { host in
                HStack(spacing: 8) {
                    Text(verbatim: host).font(Theme.font(14)).foregroundStyle(Theme.text).lineLimit(1)
                    Spacer(minLength: 0)
                    Button(tr("Forget")) { shell.trustedPictureHosts.removeAll { $0 == host } }
                        .font(Theme.font(14, 600)).foregroundStyle(Theme.accentText).buttonStyle(.plain)
                }
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
