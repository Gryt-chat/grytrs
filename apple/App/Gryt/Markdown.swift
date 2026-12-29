import Gryt
import SwiftUI

extension Message {
    // Emoji on their own are drawn big and stand on the chat like a picture.
    var emojiOnly: Bool { blocks?.first?.kind == "emoji" }
    var cardOnly: Bool { blocks?.isEmpty == true }
}

struct MessageText: View {
    @Environment(Shell.self) private var shell
    @Environment(\.bubbleInk) private var ink
    let message: Message
    let host: String?
    let size: CGFloat
    let lineSpacing: CGFloat
    var headings: CGFloat = 1

    // In a themed bubble everything is the bubble's own ink, the one colour known to read on it.
    private var text: Color { ink ?? Theme.text }
    private var muted: Color { ink ?? Theme.muted }

    var body: some View {
        if let note = message.sealedNote {
            Text(verbatim: note).font(Theme.font(size, italic: true)).lineSpacing(lineSpacing).foregroundStyle(muted)
        } else if let blocks = message.blocks {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                    row(block).padding(.top, (block.top ?? 0) * size)
                }
            }
            .environment(\.openURL, OpenURLAction { url in
                guard url.scheme == channelScheme else { return .systemAction }
                let parts = url.absoluteString.dropFirst(channelScheme.count + 1).split(separator: "/").compactMap { $0.removingPercentEncoding }
                if parts.count == 2 { shell.goToChannel(host: parts[0], id: parts[1]) }
                return .handled
            })
        } else {
            Text.emoji(message.text, size: size, server: host.flatMap { shell.connections[$0] }, moves: true).font(Theme.font(size)).lineSpacing(lineSpacing).foregroundStyle(text)
        }
    }

    @ViewBuilder private func row(_ block: MdBlock) -> some View {
        switch block.kind {
        case "rule":
            Theme.border.frame(height: 1).frame(maxWidth: .infinity)
        case "code":
            Text(verbatim: block.runs.first?.text ?? "")
                .font(.system(size: size - 2, design: .monospaced)).lineSpacing(4).foregroundStyle(text).fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 12).padding(.vertical, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(ink?.opacity(0.12) ?? Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(ink?.opacity(0.25) ?? Theme.border))
        case "quote":
            HStack(spacing: 8) {
                RoundedRectangle(cornerRadius: 2).fill(muted).frame(width: 3)
                line(block.runs, size: size, color: muted)
            }
            .fixedSize(horizontal: false, vertical: true)
        case "bullet":
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(verbatim: "•").font(Theme.font(size)).foregroundStyle(text)
                line(block.runs, size: size)
            }
        // 52 wide, both as our pictures and as the phone's own letters.
        case "emoji": line(block.runs, size: 46.5, letters: 57)
        case "h1": line(block.runs, size: size * 1.35 * headings, weight: 700)
        case "h2": line(block.runs, size: size * 1.2 * headings, weight: 700)
        case "h3": line(block.runs, size: size * 1.08 * headings, weight: 700)
        case "table": table(block.rows ?? [])
        default: line(block.runs, size: size)
        }
    }

    private func table(_ rows: [[[Span]]]) -> some View {
        let edge = ink?.opacity(0.35) ?? Theme.border
        let grid = Grid(horizontalSpacing: 0, verticalSpacing: 0) {
            ForEach(Array(rows.enumerated()), id: \.offset) { r, cells in
                GridRow {
                    ForEach(Array(cells.enumerated()), id: \.offset) { c, runs in
                        line(runs, size: size * 0.9, weight: r == 0 ? 600 : 400)
                            .frame(maxWidth: 260, alignment: .leading)
                            .padding(.horizontal, 10).padding(.vertical, 6)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                            .background(r == 0 && ink == nil ? Theme.surface : .clear)
                            .overlay(alignment: .leading) { if c > 0 { edge.frame(width: 1) } }
                            .overlay(alignment: .top) { if r > 0 { edge.frame(height: 1) } }
                    }
                }
            }
        }
        .fixedSize(horizontal: true, vertical: false)
        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(edge))
        // A scroll view takes all the width there is, and would stretch the bubble of a small table.
        return ViewThatFits(in: .horizontal) {
            grid
            ScrollView(.horizontal, showsIndicators: false) { grid }
        }
    }

    private func line(_ runs: [Span], size: CGFloat, letters: CGFloat? = nil, weight: Int = 400, color: Color? = nil) -> some View {
        Text.emoji(styled(runs, size: letters ?? size, weight: weight, host: host, ink: ink) { h, id in shell.connections[h]?.channels.first { $0.id == id }?.name }, size: size, server: host.flatMap { shell.connections[$0] }, moves: true).lineSpacing(lineSpacing).foregroundStyle(color ?? text).fixedSize(horizontal: false, vertical: true)
            .roundPills(runs.contains { $0.code == true || $0.style == "hit" })
    }
}

private let channelScheme = "gryt-channel"

// A mention of you gets a tint behind it, like the phone app; an unknown channel reads as private.
@MainActor func styled(_ runs: [Span], size: CGFloat, weight: Int = 400, host: String? = nil, ink: Color? = nil, channelName: (String, String) -> String? = { _, _ in nil }) -> AttributedString {
    let (accent, muted, behind) = (ink ?? Theme.accentText, ink ?? Theme.muted, ink?.opacity(0.12) ?? Theme.surfaceHover)
    return runs.reduce(into: AttributedString()) { out, span in
        let named = span.host.flatMap { h in span.channel.flatMap { channelName(h, $0) } }
        var run = AttributedString(named.map { "#\($0)" } ?? span.text)
        run.font = Theme.font(size, span.bold == true ? 700 : weight, italic: span.italic == true)
        if span.strike == true { run.strikethroughStyle = .single }
        if span.code == true { (run.font, run.backgroundColor, run.inlinePresentationIntent) = (.system(size: size - 2, design: .monospaced), behind, .code) }
        switch named == nil ? span.style : "channel" {
        case "hit": (run.foregroundColor, run.font, run.backgroundColor) = (accent, Theme.font(size, 800), behind)
        case "token": (run.foregroundColor, run.font) = (accent, Theme.font(size, 600))
        case "channel":
            (run.foregroundColor, run.font) = (accent, Theme.font(size, 600))
            let parts = [span.host ?? host, span.channel].compactMap { $0?.addingPercentEncoding(withAllowedCharacters: .alphanumerics) }
            run.link = parts.count == 2 ? URL(string: "\(channelScheme):\(parts.joined(separator: "/"))") : nil
        case "private": (run.foregroundColor, run.font) = (muted, Theme.font(size, 600))
        case "link":
            run.link = span.href.flatMap(URL.init(string:))
            (run.foregroundColor, run.underlineStyle) = (accent, .single)
        default: break
        }
        if ink == nil, let dark = span.color.flatMap(UIColor.init(hex:)), let light = span.colorLight.flatMap(UIColor.init(hex:)) { run.foregroundColor = Theme.dynamic(dark, light) }
        out += run
    }
}
