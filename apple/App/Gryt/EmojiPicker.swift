import Gryt
import SwiftUI

private let cols = 6
private let yours = msg("Your reactions")
private let icons: [String: Icon] = [
    msg("This server"): .sparkleBold, msg("Recently used"): .clockBold, "Smileys": .smileyWinkBold, "People": .handWavingBold, "Animals & Nature": .pawPrintBold,
    "Food & Drink": .forkKnifeBold, "Activities": .soccerBallBold, "Travel & Places": .airplaneTiltBold, "Objects": .lightbulbBold,
    "Symbols": .heartBold, "Flags": .flagBold,
]

// TS EmojiPicker: recent and every group in one list, with a tab row that jumps between them.
struct EmojiPicker: View {
    let connection: ServerConnection
    var title = msg("React with")
    var quick: [String] = []
    let pick: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var search = ""
    @State private var top: String?
    @FocusState private var typing: Bool

    private var query: String { search.trimmingCharacters(in: .whitespaces) }
    private var sections: [(label: String, items: [EmojiItem])] {
        if !query.isEmpty {
            guard let r = connection.emojiResults, r.query == query else { return [] }
            return r.items.isEmpty ? [] : [(trf("Results for “{query}”", ["query": query]), r.items)]
        }
        guard let p = connection.emojiPicker else { return [] }
        return ([(yours, quick.map { EmojiItem(e: $0, n: $0, u: connection.emojiPicture($0)?.absoluteString) }), (msg("This server"), p.custom), (msg("Recently used"), p.recent.filter { !quick.contains($0.e) })] + p.groups.map { ($0.label, $0.items) }).filter { !$0.items.isEmpty }
    }

    var body: some View {
        GeometryReader { g in
            let cell = floor((g.size.width - 32) / CGFloat(cols))
            VStack(alignment: .leading, spacing: 0) {
                searchField.padding(.horizontal, 10).padding(.top, 24).padding(.bottom, 8)
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(sections, id: \.label) { s in
                            Text(tr(s.label)).font(Theme.font(16, 700)).foregroundStyle(Theme.text).padding(.leading, 4)
                                .frame(height: 44, alignment: .bottom).padding(.bottom, 4).accessibilityAddTraits(.isHeader).id("\(s.label)#h")
                            ForEach(Array(stride(from: 0, to: s.items.count, by: cols)), id: \.self) { i in
                                HStack(spacing: 0) {
                                    ForEach(s.items[i ..< min(i + cols, s.items.count)], id: \.e) { e in
                                        Button { choose(e.e) } label: { EmojiGlyph(src: e.e, size: 38, picture: e.u.flatMap(URL.init(string:))).frame(width: cell, height: cell) }
                                            .buttonStyle(RowPress()).clipShape(RoundedRectangle(cornerRadius: 10))
                                            .accessibilityLabel(title == msg("Emoji") ? trf("Emoji {emoji}", ["emoji": ":\(e.n):"]) : trf("React with {emoji}", ["emoji": ":\(e.n):"]))
                                    }
                                }
                                .id("\(s.label)#\(i)")
                            }
                        }
                        if !query.isEmpty, connection.emojiResults?.query == query, sections.isEmpty {
                            Text(tr("No emoji called that.")).font(Theme.font(15)).foregroundStyle(Theme.muted).frame(maxWidth: .infinity).padding(.top, 24)
                        }
                    }
                    .scrollTargetLayout()
                    .padding(.horizontal, 16).padding(.bottom, 12)
                }
                .scrollPosition(id: $top, anchor: .top)
                .scrollDismissesKeyboard(.immediately)
                if query.isEmpty { tabs }
            }
        }
        .sheetLook([.fraction(0.72), .large])
        .onChange(of: query) { _, q in if !q.isEmpty { connection.ask(.emojiSearch(query: q)) } }
    }

    private var searchField: some View {
        HStack(spacing: 8) {
            IconView(.magnifyingGlassBold, size: 16, color: Theme.muted)
            TextField("", text: $search, prompt: Text(tr("Search")).foregroundStyle(Theme.muted))
                .font(Theme.font(16)).foregroundStyle(Theme.text).focused($typing)
                .textInputAutocapitalization(.never).autocorrectionDisabled().submitLabel(.search)
                .onSubmit { if let first = sections.first?.items.first { choose(first.e) } }
            if !search.isEmpty {
                Button { search = "" } label: { IconView(.xBold, size: 14, color: Theme.muted).frame(width: 30, height: 30) }
                    .buttonStyle(.plain).accessibilityLabel(tr("Clear search"))
            }
        }
        .padding(.horizontal, 14).frame(height: 44)
        .contentShape(Rectangle()).onTapGesture { typing = true }
        .background(Theme.bg, in: Capsule())
    }

    private var tabs: some View {
        let groups = sections.filter { $0.label != yours }
        let at = top.map { String($0.prefix { $0 != "#" }) }
        let current = at == nil || at == yours ? groups.first?.label : at
        return HStack {
            ForEach(groups, id: \.label) { s in
                let on = s.label == current
                Button { withAnimation { top = "\(s.label)#h" } } label: {
                    IconView(icons[s.label] ?? .smileyWinkBold, size: 20, color: on ? Theme.accent : Theme.muted)
                        .frame(width: 32, height: 32).background(on ? Theme.surfaceHover : .clear, in: RoundedRectangle(cornerRadius: 10))
                }
                .buttonStyle(.plain).accessibilityLabel(tr(s.label)).accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
                if s.label != sections.last?.label { Spacer(minLength: 0) }
            }
        }
        .padding(.horizontal, 10).padding(.top, 6).padding(.bottom, 8)
        .overlay(alignment: .top) { Theme.border.frame(height: 1) }
    }

    private func choose(_ src: String) {
        pick(src)
        dismiss()
    }
}
