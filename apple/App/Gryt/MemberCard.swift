import AVFoundation
import Gryt
import SwiftUI
import UIKit

private let statusLabel = ["in_voice": "In Voice", "online": "Online", "afk": "AFK", "offline": "Offline"]

private func rgba(_ hex: String) -> (Double, Double, Double, Double)? {
    let h = hex.dropFirst()
    guard hex.hasPrefix("#"), h.count == 6 || h.count == 8, let v = UInt64(h, radix: 16) else { return nil }
    let (rgb, a) = h.count == 8 ? (v >> 8, Double(v & 0xff) / 255) : (v, 1)
    return (Double(rgb >> 16 & 0xff) / 255, Double(rgb >> 8 & 0xff) / 255, Double(rgb & 0xff) / 255, a)
}

private func color(_ hex: String?) -> Color? {
    hex.flatMap(rgba).map { Color(.sRGB, red: $0.0, green: $0.1, blue: $0.2, opacity: $0.3) }
}

private func hexOf(_ c: Color, _ scheme: ColorScheme) -> String {
    let ui = UIColor(c).resolvedColor(with: UITraitCollection(userInterfaceStyle: scheme == .light ? .light : .dark))
    var (r, g, b, a): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
    ui.getRed(&r, green: &g, blue: &b, alpha: &a)
    return String(format: "#%02x%02x%02x", Int(round(r * 255)), Int(round(g * 255)), Int(round(b * 255)))
}

// Linear sRGB mix, as core's blend does: under at 1 - t, top at t.
private func blend(_ under: String, _ top: String, _ t: Double) -> String {
    guard let a = rgba(String(under.prefix(7))), let b = rgba(String(top.prefix(7))) else { return under }
    let lin = { (v: Double) in v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4) }
    let gam = { (v: Double) in v <= 0.0031308 ? v * 12.92 : 1.055 * pow(v, 1 / 2.4) - 0.055 }
    let mix = { (x: Double, y: Double) in Int(round(gam(lin(x) * (1 - t) + lin(y) * t) * 255)) }
    return String(format: "#%02x%02x%02x", mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

private func gradient(_ f: CardFill) -> LinearGradient {
    let rad = f.angle * .pi / 180
    let (dx, dy) = (sin(rad) / 2, -cos(rad) / 2)
    return LinearGradient(colors: [color(f.from) ?? .clear, color(f.to) ?? .clear], startPoint: UnitPoint(x: 0.5 - dx, y: 0.5 - dy), endPoint: UnitPoint(x: 0.5 + dx, y: 0.5 + dy))
}

private func png(_ b64: String?) -> UIImage? {
    b64.flatMap { Data(base64Encoded: $0) }.flatMap { UIImage(data: $0, scale: UIScreen.main.scale) }
}

// Somebody's member card, drawn from the look Rust core works out. Port of mobile src/card/MemberCard.tsx.
struct MemberCard: View {
    @Environment(\.colorScheme) private var scheme
    let member: Member
    let connection: ServerConnection
    let width: CGFloat
    var buttons: [(label: String, action: () -> Void)] = []
    @State private var cardHeight: CGFloat = 0

    private var art: MemberCardArt? { connection.cards[member.id] }

    var body: some View {
        let look = art?.look
        let bannerHeight = CGFloat(art?.bannerHeight ?? 96)
        let full = look?.full == true
        let text = color(look?.text) ?? Theme.text
        let muted = color(look?.muted) ?? Theme.muted
        let ring: Color = switch member.presence {
        case "in_voice": Theme.accent
        case "online": Theme.success
        case "afk": Theme.warning
        default: .clear
        }
        let statusInk = full ? text : member.presence == "offline" ? muted : ring
        let textHex = look?.text ?? hexOf(Theme.text, scheme)
        let heading = color(look.map { blend(String(textHex.prefix(7)), $0.accent, 0.75) }) ?? text
        let hasBanner = member.banner != nil
        let banner = (art?.banner ?? member.banner).flatMap(URL.init(string:))
        let video = member.bannerVideo == nil ? nil : (art?.bannerVideo ?? member.bannerVideo).flatMap(URL.init(string:))
        let game = member.presence == "offline" ? nil : art?.game
        let under = game != nil ? color(look?.band?.colour) ?? Theme.surface : Theme.surface
        let overInk = game != nil ? color(look?.band?.ink) : nil

        VStack(alignment: .leading, spacing: 0) {
            ZStack(alignment: .bottomLeading) {
                if let image = png(art?.bannerPng) { Image(uiImage: image).resizable() } else if art == nil { color(look?.banner.from) ?? Theme.surfaceRaised }
                if let banner {
                    AsyncImage(url: banner) { $0.resizable().scaledToFill() } placeholder: { Color.clear }
                        .frame(width: width, height: bannerHeight).clipped()
                }
                if let video {
                    BannerVideo(url: video).id(video).frame(width: width, height: bannerHeight).clipped().allowsHitTesting(false)
                }
                if hasBanner, full, let card = look?.card, look?.fade != "none" {
                    let under = color(blend(card.from, card.to, cardHeight > 0 ? min(1, bannerHeight / cardHeight) : 0.4)) ?? .clear
                    LinearGradient(stops: [.init(color: under.opacity(0), location: look?.fade == "full" ? 0 : 0.45), .init(color: under, location: 1)], startPoint: .top, endPoint: .bottom)
                }
                if let image = png(art?.patternPng) { Image(uiImage: image).resizable() }
                if !full {
                    LinearGradient(stops: [.init(color: under.opacity(0), location: 0), .init(color: under.opacity(0.82), location: 0.55), .init(color: under, location: 1)], startPoint: .top, endPoint: .bottom)
                        .frame(height: 112).frame(maxHeight: .infinity, alignment: .bottom)
                }
                HStack(alignment: .bottom, spacing: 12) {
                    Avatar(size: 54, picture: (art?.picture ?? member.picture).flatMap(URL.init(string:)))
                        .overlay(Circle().strokeBorder(Theme.surface, lineWidth: 2))
                        .padding(3)
                        .background(ring, in: Circle())
                    VStack(alignment: .leading, spacing: 0) {
                        (Text(verbatim: member.name) + Text(verbatim: member.tag.map { " \($0)" } ?? "").font(Theme.font(13, 600)).foregroundColor(muted))
                            .font(Theme.font(21, 800)).foregroundStyle(overInk ?? text).lineLimit(2)
                        (Text(statusLabel[member.presence] ?? "Online").foregroundColor(overInk ?? statusInk)
                            + Text(verbatim: member.presence == "in_voice" ? member.voiceChannel.map { " · \($0)" } ?? "" : "").foregroundColor(muted))
                            .font(Theme.font(12.5))
                    }
                }
                .padding(.horizontal, 14).padding(.bottom, 12)
            }
            .frame(width: width, height: bannerHeight, alignment: .bottomLeading)
            .clipped()

            if let game {
                GameBand(game: game, pip: color(look?.pip) ?? text, button: look?.button, heading: heading, text: text, muted: muted,
                         line: !full && look?.band != nil ? color(blend(hexOf(Theme.border, scheme), look?.accent ?? "#000000", 0.32)) : nil)
            } else if let line = art?.statusLine {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Status").font(Theme.font(12, 700)).foregroundStyle(heading)
                    Text(verbatim: line).font(Theme.font(17, 700)).foregroundStyle(text)
                }
                .padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 4)
            }

            VStack(alignment: .leading, spacing: 12) {
                if let pronouns = art?.pronouns { Text(verbatim: pronouns).font(Theme.font(13)).foregroundStyle(muted) }
                if let bio = art?.bio { Text(verbatim: bio).font(Theme.font(13.5)).foregroundStyle(text) }
                if !buttons.isEmpty {
                    HStack(spacing: 8) {
                        ForEach(Array(buttons.enumerated()), id: \.offset) { i, b in
                            Button(action: b.action) {
                                Text(b.label).font(Theme.font(14, 700)).foregroundStyle(text)
                                    .padding(.horizontal, 16).frame(maxWidth: i == 0 ? .infinity : nil).frame(height: 40)
                                    .background(full ? text.opacity(0.12) : Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(full ? text.opacity(0.24) : Theme.border))
                            }
                            .buttonStyle(PressScale())
                        }
                    }
                }
            }
            .padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 16)
        }
        .frame(width: width, alignment: .leading)
        .background {
            if let card = look?.card { gradient(card) } else { Theme.surface }
            if let image = png(art?.cardPatternPng) { Image(uiImage: image).resizable() }
        }
        .clipShape(RoundedRectangle(cornerRadius: 28))
        .overlay { if !full { RoundedRectangle(cornerRadius: 28).strokeBorder(Theme.border) } }
        .onGeometryChange(for: CGFloat.self) { $0.size.height.rounded() } action: { cardHeight = $0 }
        .task(id: "\(member.id)|\(scheme)|\(width)|\(cardHeight)") {
            connection.ask(.memberCard(memberId: member.id, width: width, cardHeight: cardHeight > 0 ? cardHeight : nil, scale: UIScreen.main.scale, light: scheme == .light, surface: hexOf(Theme.surface, scheme)))
        }
    }
}

private func elapsed(_ startedAt: Int64?, _ now: Date) -> String? {
    guard let startedAt else { return nil }
    let total = (Int64(now.timeIntervalSince1970 * 1000) - startedAt) / 1000
    guard total >= 0 else { return nil }
    let (h, m, s) = (total / 3600, total % 3600 / 60, total % 60)
    return h > 0 ? String(format: "%d:%02d:%02d", h, m, s) : String(format: "%d:%02d", m, s)
}

// A game's Rich Presence, between the banner and the rest of the card, on the card's own colour.
private struct GameBand: View {
    @Environment(\.openURL) private var openURL
    let game: CardGame
    let pip: Color
    let button: CardLook.Button?
    let heading: Color
    let text: Color
    let muted: Color
    let line: Color?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: game.heading).font(Theme.font(12, 700)).foregroundStyle(heading)
                Spacer()
                TimelineView(.periodic(from: .now, by: 1)) { t in
                    if let time = elapsed(game.startedAt, t.date) { Text(time).font(.system(size: 22, weight: .semibold, design: .monospaced)).foregroundStyle(text) }
                }
            }
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: game.name).font(Theme.font(20, 800)).foregroundStyle(text)
                    if let details = game.details { Text(verbatim: details).font(Theme.font(12.5)).foregroundStyle(text) }
                    if let state = game.state { Text(verbatim: state).font(Theme.font(12.5)).foregroundStyle(muted) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if let icon = game.icon.flatMap(URL.init(string:)) {
                    AsyncImage(url: icon) { $0.resizable().scaledToFill() } placeholder: { Color.clear }
                        .frame(width: 56, height: 56).clipShape(RoundedRectangle(cornerRadius: min(13, Theme.radiusMd)))
                }
            }
            if let party = game.party {
                HStack(spacing: 8) {
                    if let max = party.max, max <= 16 {
                        HStack(spacing: 3) {
                            ForEach(0..<max, id: \.self) { i in Capsule().fill(i < party.size ? pip : Theme.border).frame(width: 14, height: 6) }
                        }
                    }
                    Text(verbatim: party.text).font(Theme.font(12)).foregroundStyle(muted)
                }
            }
            ForEach(game.links, id: \.href) { link in
                Button { if let url = URL(string: link.href) { openURL(url) } } label: {
                    HStack(spacing: 10) {
                        Text(verbatim: link.label).font(Theme.font(13, 700))
                        Spacer(minLength: 0)
                        Text(verbatim: link.host).font(Theme.font(13)).lineLimit(1).opacity(0.8)
                    }
                    .foregroundStyle(color(button?.fg) ?? Theme.text)
                    .padding(.horizontal, 10).padding(.vertical, 8)
                    .background(color(button?.bg) ?? Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 8))
                }
                .buttonStyle(PressScale())
                .accessibilityAddTraits(.isLink)
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 14)
        .overlay(alignment: .bottom) { if let line { line.frame(height: 1) } }
    }
}

// A video banner, muted and looping over the still, as desktop's is.
private struct BannerVideo: UIViewRepresentable {
    let url: URL

    final class PlayerView: UIView {
        override static var layerClass: AnyClass { AVPlayerLayer.self }
        var looper: AVPlayerLooper?
    }

    func makeUIView(context: Context) -> PlayerView {
        let view = PlayerView()
        let player = AVQueuePlayer()
        player.isMuted = true
        player.preventsDisplaySleepDuringVideoPlayback = false
        view.looper = AVPlayerLooper(player: player, templateItem: AVPlayerItem(url: url))
        (view.layer as? AVPlayerLayer).map { $0.player = player; $0.videoGravity = .resizeAspectFill }
        player.play()
        return view
    }

    func updateUIView(_ view: PlayerView, context: Context) {}

    static func dismantleUIView(_ view: PlayerView, coordinator: ()) {
        (view.layer as? AVPlayerLayer)?.player?.pause()
        view.looper = nil
    }
}

struct CardOpen {
    let host: String
    let member: Member
    var more: (() -> Void)?
}

// A member's card over whatever opened it; a tap outside closes it.
struct MemberCardSheet: View {
    @Environment(Shell.self) private var shell
    let open: CardOpen
    let connection: ServerConnection

    var body: some View {
        GeometryReader { geo in
            ZStack {
                Color.black.opacity(0.55).ignoresSafeArea().onTapGesture { shell.card = nil }
                    .accessibilityLabel("Close the card").accessibilityAddTraits(.isButton)
                ScrollView {
                    MemberCard(member: live, connection: connection, width: min(geo.size.width - 32, 380), buttons: buttons)
                        .frame(maxWidth: .infinity, minHeight: geo.size.height - 96)
                        .padding(.vertical, 48)
                }
                .scrollBounceBehavior(.basedOnSize)
            }
        }
    }

    private var live: Member { connection.members.first { $0.id == open.member.id } ?? open.member }

    private var buttons: [(label: String, action: () -> Void)] {
        guard open.member.id != connection.me else { return [] }
        let withThem = shell.openDm.flatMap { t in connection.conversations.first { $0.id == t.id && $0.kind != "group" } }?.other?.id == open.member.id
        if withThem { return open.more.map { more in [("More", { shell.card = nil; more() })] } ?? [] }
        var out: [(label: String, action: () -> Void)] = [("Message", {
            shell.card = nil
            shell.membersOpen = false
            connection.startDm(with: open.member.id)
        })]
        if let more = open.more { out.append(("More", { shell.card = nil; more() })) }
        return out
    }
}
