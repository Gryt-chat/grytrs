import Gryt
import SwiftUI

struct MessageText: View {
    @Environment(Shell.self) private var shell
    let message: Message
    let size: CGFloat
    let lineSpacing: CGFloat

    var body: some View {
        if let note = message.sealedNote {
            Text(verbatim: note).font(Theme.font(size, italic: true)).lineSpacing(lineSpacing).foregroundStyle(Theme.muted)
        } else if let blocks = message.blocks {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                    row(block).padding(.top, (block.top ?? 0) * size)
                }
            }
            .environment(\.openURL, OpenURLAction { url in
                guard url.scheme == channelScheme, let host = shell.activeHost else { return .systemAction }
                shell.openChannels[host] = url.absoluteString.dropFirst(channelScheme.count + 1).removingPercentEncoding
                return .handled
            })
        } else {
            Text(verbatim: message.text).font(Theme.font(size)).lineSpacing(lineSpacing).foregroundStyle(Theme.text)
        }
    }

    @ViewBuilder private func row(_ block: MdBlock) -> some View {
        switch block.kind {
        case "rule":
            Theme.border.frame(height: 1).frame(maxWidth: .infinity)
        case "code":
            Text(verbatim: block.runs.first?.text ?? "")
                .font(.system(size: size - 2, design: .monospaced)).lineSpacing(4).foregroundStyle(Theme.text).fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 12).padding(.vertical, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
        case "quote":
            HStack(spacing: 8) {
                RoundedRectangle(cornerRadius: 2).fill(Theme.muted).frame(width: 3)
                line(block.runs, size: size, color: Theme.muted)
            }
            .fixedSize(horizontal: false, vertical: true)
        case "bullet":
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(verbatim: "•").font(Theme.font(size)).foregroundStyle(Theme.text)
                line(block.runs, size: size)
            }
        case "h1": line(block.runs, size: size * 1.35, weight: 700)
        case "h2": line(block.runs, size: size * 1.2, weight: 700)
        case "h3": line(block.runs, size: size * 1.08, weight: 700)
        default: line(block.runs, size: size)
        }
    }

    private func line(_ runs: [Span], size: CGFloat, weight: Int = 400, color: Color = Theme.text) -> some View {
        Text(styled(runs, size: size, weight: weight)).lineSpacing(lineSpacing).foregroundStyle(color).fixedSize(horizontal: false, vertical: true)
    }
}

private let channelScheme = "gryt-channel"

// A mention of you gets a tint behind it, like the phone app; an unknown channel reads as private.
@MainActor func styled(_ runs: [Span], size: CGFloat, weight: Int = 400) -> AttributedString {
    runs.reduce(into: AttributedString()) { out, span in
        var run = AttributedString(span.text)
        run.font = Theme.font(size, span.bold == true ? 700 : weight, italic: span.italic == true)
        if span.strike == true { run.strikethroughStyle = .single }
        if span.code == true { (run.font, run.backgroundColor) = (.system(size: size - 2, design: .monospaced), Theme.surfaceHover) }
        switch span.style {
        case "hit": (run.foregroundColor, run.font, run.backgroundColor) = (Theme.accent, Theme.font(size, 800), Theme.surfaceHover)
        case "token": (run.foregroundColor, run.font) = (Theme.accent, Theme.font(size, 600))
        case "channel":
            (run.foregroundColor, run.font) = (Theme.accent, Theme.font(size, 600))
            run.link = span.channel?.addingPercentEncoding(withAllowedCharacters: .alphanumerics).flatMap { URL(string: "\(channelScheme):\($0)") }
        case "private": (run.foregroundColor, run.font) = (Theme.muted, Theme.font(size, 600))
        case "link":
            run.link = span.href.flatMap(URL.init(string:))
            (run.foregroundColor, run.underlineStyle) = (Theme.accent, .single)
        default: break
        }
        if let color = span.color.flatMap(UIColor.init(hex:)) { run.foregroundColor = Color(uiColor: color) }
        out += run
    }
}
