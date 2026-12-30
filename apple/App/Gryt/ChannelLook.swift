import Gryt
import SwiftUI

extension Channel {
    func tint(_ scheme: ColorScheme) -> Color? { (scheme == .dark ? tint : tintLight).flatMap(UIColor.init(hex:)).map(Color.init(uiColor:)) }
}

extension Color {
    init?(hexed: String?) {
        guard let ui = hexed.flatMap(UIColor.init(hex:)) else { return nil }
        self.init(uiColor: ui)
    }
}

// The channel's own icon in its own colour, or its kind's.
struct ChannelGlyph: View {
    @Environment(\.colorScheme) private var scheme
    let channel: Channel
    var size: CGFloat = 17
    var color: Color = Theme.muted
    var lock = false

    var body: some View {
        IconShape(data: lock && channel.locked == true ? Icon.lockSimpleFill.rawValue : channel.glyph ?? Icon.hashBold.rawValue)
            .fill(channel.tint(scheme) ?? color).frame(width: size, height: size).accessibilityHidden(true)
    }
}

struct ChannelBadges: View {
    let badges: [ChannelBadge]

    var body: some View {
        ForEach(badges, id: \.label) { badge in
            Group {
                if let glyph = badge.glyph { IconShape(data: glyph).fill(Theme.muted).frame(width: 15, height: 15) } else {
                    Text(badge.label).font(Theme.font(9, 700)).foregroundStyle(Theme.muted).padding(.horizontal, 3).padding(.vertical, 1)
                        .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Theme.border))
                }
            }
            .accessibilityElement().accessibilityLabel(badge.label)
        }
    }
}

// What stands in the message box's place for somebody who can't post here.
struct AgreeFirstLine: View {
    @Environment(Shell.self) private var shell
    @Environment(\.twoPane) private var twoPane
    let connection: ServerConnection
    let gate: AgreeFirst

    var body: some View {
        HStack(spacing: 12) {
            IconView(.listChecksFill, size: 20, color: Theme.accent)
            Text(tr("Agree to the rules to write here.")).font(Theme.font(15, 600)).foregroundStyle(Theme.text).frame(maxWidth: .infinity, alignment: .leading)
            GrytButton(title: tr("Read the rules"), size: .small) {
                connection.readmePage = gate.pageId
                shell.open(connection.server.host, gate.channelId, at: nil, channel: true)
            }
        }
        .padding(12).padding(.bottom, twoPane ? TabBar.space : 0).background(Theme.bg.ignoresSafeArea(edges: .bottom))
    }
}

struct ReadOnlyLine: View {
    @Environment(\.twoPane) private var twoPane

    var body: some View {
        Text(tr("You can read here, but not post.")).font(Theme.font(15)).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
            .frame(maxWidth: .infinity).padding(12).padding(.bottom, twoPane ? TabBar.space : 0).background(Theme.bg.ignoresSafeArea(edges: .bottom))
    }
}

extension ServerConnection {
    func canWrite(_ channel: Channel, key: String) -> Bool { may(channel.id, "send_messages") || editing[key] != nil }
    func poster(_ channel: Channel) -> ChannelPoster? { channel.poster == nil ? nil : posters[channel.id] }
}

// The poster's fill and pattern, or its own picture.
struct PosterArt: View {
    let poster: ChannelPoster

    var body: some View {
        if let picture = poster.picture.flatMap(URL.init(string:)) {
            ServerImage(url: picture, moves: true) { $0.resizable().scaledToFill() } waiting: { _ in Color.black }
        } else if let image = poster.png.flatMap({ Data(base64Encoded: $0) }).flatMap(UIImage.init(data:)) {
            Image(uiImage: image).resizable().scaledToFill()
        }
    }
}

// The start of a channel that has a poster: its name and description over the picture.
struct PosterView: View {
    static let height: CGFloat = 190
    let channel: Channel
    let poster: ChannelPoster
    let connection: ServerConnection

    var body: some View {
        let centred = poster.layout == "centred", quiet = poster.layout == "quiet"
        let ink = quiet ? Theme.text : Color(hexed: poster.ink) ?? .white
        let about = channel.description?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        VStack(alignment: centred ? .center : .leading, spacing: 8) {
            if quiet {
                HStack(spacing: 10) {
                    ChannelGlyph(channel: channel, size: 24, color: Color(hexed: poster.mark) ?? Theme.accentText)
                    EmojiText(channel.name, size: 26).font(Theme.font(26, 800)).tracking(-0.6)
                }
            } else {
                Text(verbatim: poster.label.uppercased()).font(Theme.font(12, 700)).tracking(1)
                EmojiText(channel.name, size: 34).font(Theme.font(34, 800)).tracking(-1)
                if centred { Capsule().fill(ink.opacity(0.6)).frame(width: 40, height: 3) }
            }
            if !about.isEmpty { Text(verbatim: about).font(Theme.font(15)).lineSpacing(5).foregroundStyle(quiet ? Theme.muted : ink) }
        }
        .foregroundStyle(ink)
        .multilineTextAlignment(centred ? .center : .leading)
        .padding(20)
        .frame(maxWidth: .infinity, alignment: centred ? .center : .leading)
        .background { if poster.shade > 0, !centred { shade } }
        .opacity(poster.words || quiet ? 1 : 0)
        .frame(minHeight: quiet ? 0 : Self.height, alignment: centred ? .center : .bottom)
        .background {
            if quiet { Theme.surface } else {
                Color.clear.overlay { PosterArt(poster: poster) }.overlay { if poster.words, centred { Color.black.opacity(poster.shade) } }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg))
        .padding(.horizontal, 16).padding(.bottom, 16)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }

    // Full strength behind every word, and gone just above them.
    private var shade: some View {
        let black = Color.black.opacity(poster.shade)
        return VStack(spacing: 0) {
            LinearGradient(colors: [.clear, black], startPoint: .top, endPoint: .bottom).frame(height: 44)
            black
        }
        .padding(.top, -36)
    }
}

// The poster behind the header, with a plain plate under the name so it reads on any picture.
struct PosterStrip: ViewModifier {
    let poster: ChannelPoster?

    func body(content: Content) -> some View {
        content.padding(poster == nil ? 0 : 5).background {
            if let poster {
                Color.clear.overlay { PosterArt(poster: poster) }.clipShape(RoundedRectangle(cornerRadius: 16)).transition(.opacity)
            }
        }
    }
}

struct PosterPlate: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        if on { content.padding(.horizontal, 8).padding(.vertical, 3).background(Theme.surfaceRaised.opacity(0.88), in: RoundedRectangle(cornerRadius: 11)) } else { content }
    }
}

struct AskPoster: ViewModifier {
    @Environment(\.colorScheme) private var scheme
    @Environment(\.displayScale) private var scale
    let channel: Channel
    let server: JoinedServer
    let connection: ServerConnection
    @State private var width: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
            .task(id: "\(channel.id) \(channel.poster ?? "") \(scheme) \(Int(width))") {
                guard channel.poster != nil, width > 0 else { return }
                connection.ask(.channelPoster(channelId: channel.id, server: server.name, width: min(width, 1200), height: PosterView.height * 1.3, scale: scale, light: scheme == .light))
            }
    }
}

struct BotTag: View {
    var body: some View {
        Text(tr("BOT")).font(Theme.font(9.5, 700)).foregroundStyle(Theme.text)
            .padding(.horizontal, 4).padding(.vertical, 1.5)
            .background(Theme.text.opacity(0.16), in: RoundedRectangle(cornerRadius: 4))
            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Theme.text.opacity(0.32)))
            .accessibilityLabel(tr("Bot"))
    }
}

// The cards a webhook or bot sends with its message.
struct WebhookCards: View {
    @Environment(\.openURL) private var openURL
    let message: Message
    let connection: ServerConnection

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(Array((message.cards ?? []).enumerated()), id: \.offset) { _, card in cardView(card) }
        }
        .frame(maxWidth: 512, alignment: .leading)
        .padding(.top, 4)
    }

    private func cardView(_ card: WebhookCard) -> some View {
        let dot = Circle().fill(Color(hexed: card.color) ?? Theme.border).frame(width: 8, height: 8)
        let link = card.url.flatMap(URL.init(string:))
        return VStack(alignment: .leading, spacing: 8) {
            if card.author != nil || card.title != nil || card.thumbnail != nil {
                HStack(spacing: 12) {
                    if let thumb = card.thumbnail.flatMap(URL.init(string:)) { picture(thumb).frame(width: 40, height: 40).clipShape(RoundedRectangle(cornerRadius: 6)) }
                    VStack(alignment: .leading, spacing: 2) {
                        if let author = card.author {
                            HStack(spacing: 8) {
                                dot
                                Text(verbatim: author).font(Theme.font(12)).underline(card.authorUrl != nil).foregroundStyle(Theme.muted).lineLimit(1)
                                    .onTapGesture { if let to = card.authorUrl.flatMap(URL.init(string:)) { openURL(to) } }
                            }
                        }
                        if let title = card.title {
                            HStack(spacing: 8) {
                                if card.author == nil { dot }
                                Text(verbatim: title).font(Theme.font(15, 600)).underline(link != nil).foregroundStyle(link == nil ? Theme.text : Theme.accentText)
                            }
                        }
                    }
                }
            }
            if let blocks = card.blocks { MessageText(message: words(blocks), host: connection.server.host, size: 14, lineSpacing: 5) }
            if !card.fields.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(Array(card.fields.enumerated()), id: \.offset) { _, field in
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text(verbatim: field.name).foregroundStyle(Theme.muted)
                            Text(verbatim: field.value).foregroundStyle(Theme.text)
                        }
                        .font(Theme.font(12.5)).padding(.horizontal, 8).padding(.vertical, 4)
                        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 6))
                    }
                }
            }
            if let image = card.image.flatMap(URL.init(string:)) {
                Color.clear.aspectRatio(16 / 9, contentMode: .fit).overlay { picture(image) }.clipShape(RoundedRectangle(cornerRadius: 6))
            }
            let foot = [card.footer, card.timestamp.map { MessageTimes.time(MessageTimes.date($0)) }].compactMap { $0 }.joined(separator: " · ")
            if !foot.isEmpty { Text(verbatim: foot).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1) }
        }
        .padding(12).frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
        .contentShape(Rectangle())
        .onTapGesture { if let link { openURL(link) } }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(link == nil ? [] : .isLink)
    }

    private func words(_ blocks: [MdBlock]) -> Message {
        Message(conversationId: message.conversationId, messageId: message.messageId, senderId: nil, nickname: nil, text: "", blocks: blocks)
    }

    private func picture(_ url: URL) -> some View {
        ServerImage(url: url) { $0.resizable().scaledToFill() } waiting: { _ in Theme.surfaceHover }
    }
}
