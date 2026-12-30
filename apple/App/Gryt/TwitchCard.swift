import Gryt
import SwiftUI

struct TwitchCard: View {
    @Environment(Shell.self) private var shell
    @Environment(\.openURL) private var openURL
    let url: String
    let channel: TwitchChannel
    let player: LinkPlayerPlace?
    @State private var id = UUID()

    var body: some View {
        let playing = shell.playingLink == id
        VStack(alignment: .leading, spacing: 0) {
            if playing, let player {
                LinkPlayer(src: player.src, width: player.pageWidth).aspectRatio(16 / 9, contentMode: .fit)
                live(channel.metaPlaying)
            } else if channel.state == "loading" {
                TwitchLoading()
            } else {
                Button(action: tap) {
                    VStack(alignment: .leading, spacing: 0) {
                        switch channel.state {
                        case "live":
                            screen
                            live(channel.meta)
                        case "missing": missing
                        default: offline
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .buttonStyle(TapOnly())
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(["Twitch", channel.name, channel.watching ?? channel.tag, channel.title ?? channel.text, channel.meta].compactMap { $0 }.joined(separator: ", "))
                .accessibilityAddTraits(channel.state == "live" ? .isButton : .isLink)
            }
        }
        .modifier(CardFrame())
        .onDisappear { if shell.playingLink == id { shell.playingLink = nil } }
    }

    private func tap() {
        guard channel.state == "live", player != nil else { return leave() }
        shell.voicePlayer.stop()
        shell.playingLink = id
    }

    private func leave() { if let link = URL(string: url) { openURL(link) } }

    private var screen: some View {
        Theme.surfaceHover
            .overlay { ServerImage(url: channel.thumb.flatMap(URL.init(string:))) { $0.resizable().scaledToFill() } waiting: { _ in Color.clear } }
            .overlay { IconView(.playFill, size: 22, color: .white).frame(width: 48, height: 48).background(Self.shade, in: Circle()) }
            .overlay(alignment: .topLeading) {
                HStack(spacing: 6) {
                    pill(tr("LIVE"), Color(red: 235 / 255, green: 4 / 255, blue: 0))
                    if let watching = channel.watching { pill(watching, Self.shade) }
                }
                .padding(8)
            }
            .aspectRatio(16 / 9, contentMode: .fit)
            .clipped()
    }

    private static let shade = Color(red: 17 / 255, green: 19 / 255, blue: 24 / 255).opacity(0.72)

    private func pill(_ text: String, _ fill: Color) -> some View {
        Text(verbatim: text).font(Theme.font(11.5, 600)).foregroundStyle(.white).padding(.horizontal, 7).padding(.vertical, 2).background(fill, in: RoundedRectangle(cornerRadius: 4))
    }

    private func live(_ meta: String?) -> some View {
        HStack(spacing: 10) {
            face(40)
            VStack(alignment: .leading, spacing: 2) {
                name
                if let title = channel.title { Text(verbatim: title).font(Theme.font(13)).foregroundStyle(Theme.text).lineLimit(1) }
                if let meta { Text(verbatim: meta).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1) }
            }
        }
        .padding(.horizontal, 12).padding(.top, 10).padding(.bottom, 12)
    }

    private var missing: some View {
        HStack(spacing: 10) {
            face(40)
            VStack(alignment: .leading, spacing: 2) {
                named
                if let text = channel.text { Text(verbatim: text).font(Theme.font(12)).foregroundStyle(Theme.muted) }
            }
        }
        .padding(12)
    }

    @ViewBuilder private var offline: some View {
        let strip = channel.banner != nil || channel.colour != nil
        if strip {
            Color(uiColor: channel.colour.flatMap(UIColor.init(hex:)) ?? UIColor(Theme.surfaceHover))
                .overlay { ServerImage(url: channel.banner.flatMap(URL.init(string:))) { $0.resizable().scaledToFill() } waiting: { _ in Color.clear } }
                .aspectRatio(5 / 2, contentMode: .fit)
                .clipped()
        }
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .bottom, spacing: 10) {
                face(strip ? 52 : 44).padding(3).background(Theme.surface, in: Circle())
                named.padding(.bottom, 4)
            }
            .padding(.top, strip ? -22 : 12)
            if let text = channel.text { Text(verbatim: text).font(Theme.font(13)).foregroundStyle(Theme.text).lineLimit(2).multilineTextAlignment(.leading).padding(.top, 8) }
            if let meta = channel.meta { Text(verbatim: meta).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1).padding(.top, 6) }
        }
        .padding(.horizontal, 12).padding(.bottom, 12)
    }

    private func face(_ size: CGFloat) -> some View { Avatar(size: size, picture: channel.avatar.flatMap(URL.init(string:))) }

    private var name: some View { Text(verbatim: channel.name).font(Theme.font(14, 600)).foregroundStyle(Theme.text).lineLimit(1) }

    private var named: some View {
        HStack(spacing: 6) {
            name
            if let tag = channel.tag {
                Text(verbatim: tag).font(Theme.font(11.5)).foregroundStyle(Theme.text).padding(.horizontal, 7).padding(.vertical, 1)
                    .background(Theme.surfaceHover, in: RoundedRectangle(cornerRadius: 4)).fixedSize()
            }
        }
    }
}

private struct TwitchLoading: View {
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var lit = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Theme.surfaceHover.aspectRatio(5 / 2, contentMode: .fit)
            VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .bottom, spacing: 10) {
                    Circle().fill(Theme.surfaceHover).frame(width: 52, height: 52).padding(3).background(Theme.surface, in: Circle())
                    bar(120, 14).padding(.bottom, 8)
                }
                .padding(.top, -22).padding(.bottom, 4)
                bar(.infinity, 12).padding(.trailing, 32)
                bar(180, 12)
            }
            .padding(.horizontal, 12).padding(.bottom, 12)
        }
        .overlay {
            if !still {
                GeometryReader { g in
                    LinearGradient(colors: [.clear, .white.opacity(0.12), .clear], startPoint: .leading, endPoint: .trailing)
                        .offset(x: lit ? g.size.width : -g.size.width)
                        .animation(.easeInOut(duration: 1.6).repeatForever(autoreverses: false), value: lit)
                }
            }
        }
        .clipped()
        .onAppear { lit = true }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(tr("Loading preview for twitch.tv"))
    }

    private func bar(_ width: CGFloat, _ height: CGFloat) -> some View {
        RoundedRectangle(cornerRadius: 8).fill(Theme.surfaceHover).frame(maxWidth: width).frame(height: height)
    }
}
