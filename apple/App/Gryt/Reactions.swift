import Gryt
import SwiftUI

// TS Reactions: tap toggles yours, hold lists who reacted. Without add_reactions the counts still show.
struct ReactionChips: View {
    let reactions: [ReactionView]
    var toggle: ((String) -> Void)?
    var add: (() -> Void)?
    let picture: (String) -> URL?
    @State private var shown: String?

    var body: some View {
        Flow(spacing: 6) {
            ForEach(reactions) { r in
                chip(r.src, r.count, on: r.mine, label: 15)
                    .onTapGesture { toggle?(r.src) }
                    .onLongPressGesture { shown = r.src }
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(r.label)
                    .accessibilityHint("Hold to see who reacted")
                    .accessibilityAddTraits(r.mine ? [.isButton, .isSelected] : .isButton)
            }
            if let add {
                IconView(.smiley, size: 16, color: Theme.muted).frame(width: 30, height: 30).overlay(Circle().strokeBorder(Theme.border)).contentShape(Circle())
                    .onTapGesture(perform: add).accessibilityLabel("Add a reaction").accessibilityAddTraits(.isButton)
            }
        }
        .padding(.top, 6)
        .sheet(isPresented: Binding { shown != nil && !reactions.isEmpty } set: { if !$0 { shown = nil } }) {
            ReactionPeople(reactions: reactions, tab: $shown, picture: picture)
        }
    }
}

private struct ReactionPeople: View {
    let reactions: [ReactionView]
    @Binding var tab: String?
    let picture: (String) -> URL?

    var body: some View {
        let r = reactions.first { $0.src == tab } ?? reactions[0]
        VStack(alignment: .leading, spacing: 0) {
            Flow(spacing: 6) {
                ForEach(reactions) { x in
                    chip(x.src, x.count, on: x.src == r.src, label: 16)
                        .onTapGesture { tab = x.src }
                        .accessibilityElement(children: .ignore)
                        .accessibilityLabel("\(x.src), \(x.count)")
                        .accessibilityAddTraits(x.src == r.src ? [.isButton, .isSelected] : .isButton)
                }
            }
            .padding(.horizontal, 12).padding(.vertical, 16)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(r.people, id: \.id) { p in
                        HStack(spacing: 12) {
                            Avatar(size: 32, picture: picture(p.id))
                            Text(p.name).font(Theme.font(15)).foregroundStyle(Theme.text).lineLimit(1)
                        }
                        .padding(.vertical, 8)
                    }
                    let unnamed = r.count - r.people.count
                    if unnamed > 0 {
                        Text(r.people.isEmpty ? "\(unnamed) \(unnamed == 1 ? "person" : "people")" : "and \(unnamed) more")
                            .font(Theme.font(14)).foregroundStyle(Theme.muted).padding(.vertical, 10)
                    }
                }
                .padding(.horizontal, 16).padding(.bottom, 32)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .background(Theme.surface.ignoresSafeArea())
        .presentationDetents([.medium])
    }
}

@MainActor private func chip(_ src: String, _ count: Int, on: Bool, label: CGFloat) -> some View {
    HStack(spacing: 6) {
        Text(verbatim: src).font(.system(size: label))
        Text("\(count)").font(Theme.font(13, 600)).foregroundStyle(on ? Theme.accent : Theme.muted)
    }
    .padding(.horizontal, 10).frame(height: 30)
    .background(on ? Theme.accent.opacity(0.16) : Theme.surfaceRaised, in: Capsule())
    .overlay(Capsule().strokeBorder(on ? Theme.accent : Theme.border))
    .contentShape(Capsule())
}

// The quick row over the hold menu: the six you use most on this server.
struct QuickReactions: View {
    let list: [String]
    let pick: (String) -> Void
    var more: (() -> Void)?

    var body: some View {
        HStack(spacing: 2) {
            ForEach(list, id: \.self) { src in
                Button { pick(src) } label: { Text(verbatim: src).font(.system(size: 22)).frame(width: 40, height: 40).contentShape(Circle()) }
                    .buttonStyle(RowPress())
                    .clipShape(Circle())
                    .accessibilityLabel("React with \(src)")
            }
            if let more {
                Button(action: more) { IconView(.plusBold, size: 18, color: Theme.text).frame(width: 40, height: 40).background(Theme.surface, in: Circle()).contentShape(Circle()) }
                    .buttonStyle(RowPress()).clipShape(Circle()).accessibilityLabel("More emoji")
            }
        }
        .padding(4)
        .background(Theme.surfaceRaised, in: Capsule())
        .overlay(Capsule().strokeBorder(Theme.border))
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct Flow: Layout {
    var spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rows = rows(proposal.width ?? .infinity, subviews)
        return CGSize(width: rows.map(\.width).max() ?? 0, height: rows.map(\.height).reduce(0, +) + spacing * CGFloat(max(rows.count - 1, 0)))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        for row in rows(bounds.width, subviews) {
            var x = bounds.minX
            for i in row.items {
                let size = subviews[i].sizeThatFits(.unspecified)
                subviews[i].place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            y += row.height + spacing
        }
    }

    private func rows(_ width: CGFloat, _ subviews: Subviews) -> [(items: [Int], width: CGFloat, height: CGFloat)] {
        var rows: [(items: [Int], width: CGFloat, height: CGFloat)] = []
        for (i, view) in subviews.enumerated() {
            let size = view.sizeThatFits(.unspecified)
            if let last = rows.indices.last, rows[last].width + spacing + size.width <= width {
                rows[last].items.append(i)
                rows[last].width += spacing + size.width
                rows[last].height = max(rows[last].height, size.height)
            } else {
                rows.append(([i], size.width, size.height))
            }
        }
        return rows
    }
}
