import Gryt
import SwiftUI

struct LinkCards: View {
    let urls: [String]
    let conversationId: String
    let connection: ServerConnection

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(urls, id: \.self) { url in
                switch connection.linkCards[url] {
                case nil: LinkPending(url: url).onAppear { connection.preview(url, in: conversationId) }
                case let .some(card?): LinkCardView(url: url, card: card)
                case .some(nil): EmptyView()
                }
            }
        }
        .frame(maxWidth: 400, alignment: .leading)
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

    var body: some View {
        // The picture and favicon load from the site itself, which sees who looked.
        let picturesOk = shown || shell.trustedPictureHosts.contains(card.host)
        let accent = (scheme == .dark ? card.accent : card.accentLight).flatMap(UIColor.init(hex:)).map(Color.init(uiColor:)) ?? Theme.accent
        Button { if let link = URL(string: url) { openURL(link) } } label: {
            HStack(spacing: 0) {
                accent.frame(width: 4)
                VStack(alignment: .leading, spacing: 0) {
                    HStack(alignment: .top, spacing: 0) {
                        VStack(alignment: .leading, spacing: 4) {
                            HStack(spacing: 8) {
                                if let logo = card.logo {
                                    Canvas { ctx, size in
                                        ctx.scaleBy(x: size.width / 24, y: size.height / 24)
                                        ctx.fill(Path(segments: logo), with: .color(accent))
                                    }
                                    .frame(width: 14, height: 14)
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
                                    Button("Show picture") { shown = true }.font(Theme.font(12.5, 600)).foregroundStyle(Theme.accent)
                                    Button("Always for \(card.host)") { shell.trustedPictureHosts.append(card.host) }.font(Theme.font(12.5)).foregroundStyle(Theme.muted)
                                }
                                .buttonStyle(.plain).padding(.top, 4)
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
        .buttonStyle(.plain)
        .accessibilityLabel(card.title.map { "\(card.site): \($0)" } ?? url)
        .accessibilityAddTraits(.isLink)
    }

    private func picture(_ url: URL) -> some View {
        AsyncImage(url: url) { $0.resizable().scaledToFill() } placeholder: { Theme.surfaceHover }
            .accessibilityLabel(card.imageAlt ?? card.title ?? "")
    }
}

private struct LinkPending: View {
    let url: String

    var body: some View {
        HStack(spacing: 0) {
            Theme.accent.frame(width: 4)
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
        .background(Theme.surface)
        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
        .accessibilityLabel("Loading preview for \(hostname(url))")
    }
}

struct LinkPicturesRow: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Link pictures").font(Theme.font(16, 500)).foregroundStyle(Theme.text)
            Text(shell.trustedPictureHosts.isEmpty
                ? "A link's picture loads from its site, which sees who looked, so it waits until you tap Show picture."
                : "These load straight away. The rest wait until you tap Show picture.")
                .font(Theme.font(13)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
            ForEach(shell.trustedPictureHosts, id: \.self) { host in
                HStack(spacing: 8) {
                    Text(verbatim: host).font(Theme.font(14)).foregroundStyle(Theme.text).lineLimit(1)
                    Spacer(minLength: 0)
                    Button("Forget") { shell.trustedPictureHosts.removeAll { $0 == host } }
                        .font(Theme.font(14, 600)).foregroundStyle(Theme.accent).buttonStyle(.plain)
                }
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
