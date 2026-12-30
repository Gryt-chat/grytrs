import Gryt
import SwiftUI

// TS Poll: options until you vote, bars after. Holding an option lists who picked it, unless the poll is anonymous.
struct PollCard: View {
    let poll: PollView
    let vote: ([Int]) -> Void
    @State private var shown: Int?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            EmojiText(poll.question, size: 16).font(Theme.font(16, 700)).foregroundStyle(Theme.text)
            if let hint = poll.hint { Text(hint).font(Theme.font(13)).foregroundStyle(Theme.muted).padding(.top, -6) }
            ForEach(Array(poll.options.enumerated()), id: \.offset) { i, o in
                VStack(alignment: .leading, spacing: 4) {
                    option(o)
                        .onTapGesture { if poll.vote { vote(o.choices) } }
                        .holds(enabled: o.voters != nil) { shown = shown == i ? nil : i }
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel(o.label)
                        .accessibilityAddTraits(poll.vote ? (o.picked ? [.isButton, .isSelected] : .isButton) : [])
                    if shown == i, let voters = o.voters { Text(voters).font(Theme.font(13)).foregroundStyle(Theme.muted).padding(.horizontal, 4) }
                }
            }
            HStack(spacing: 0) {
                Text(poll.footer + (poll.takeBack ? " · " : "")).font(Theme.font(13)).foregroundStyle(Theme.muted)
                if poll.takeBack {
                    Button { vote([]) } label: { Text(tr("Take back vote")).font(Theme.font(13)).foregroundStyle(Theme.accentText) }.buttonStyle(.plain)
                }
            }
            if let roles = poll.roles { Text(roles).font(Theme.font(13)).foregroundStyle(Theme.muted).padding(.top, -6) }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Theme.border))
        .padding(.top, 6)
    }

    private func option(_ o: PollOptionView) -> some View {
        HStack(spacing: 10) {
            if poll.results {
                if o.picked { IconView(.checkCircleFill, size: 18, color: Theme.accent) }
            } else {
                RoundedRectangle(cornerRadius: poll.multi ? 5 : 9).strokeBorder(Theme.muted, lineWidth: 2).frame(width: 18, height: 18)
            }
            EmojiText(o.text, size: 15).font(Theme.font(15, o.winner ? 700 : 400)).foregroundStyle(Theme.text).frame(maxWidth: .infinity, alignment: .leading)
            if poll.results {
                Text("\(o.pct)%").font(Theme.font(15, 700)).foregroundStyle(Theme.text)
                Text(o.votes).font(Theme.font(13)).foregroundStyle(Theme.muted).frame(width: 56, alignment: .trailing)
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 8)
        .frame(minHeight: 44)
        .background(alignment: .leading) {
            if poll.results {
                GeometryReader { g in
                    (o.picked || o.winner ? Theme.accent.opacity(0.2) : Theme.surfaceHover).frame(width: g.size.width * CGFloat(o.pct) / 100)
                }
            }
        }
        .background(Theme.surface)
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(o.picked ? Theme.accent : Theme.border))
        .contentShape(Rectangle())
    }
}
