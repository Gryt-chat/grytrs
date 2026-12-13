import Gryt
import SwiftUI

private let cols = 8
private let icons: [String: Icon] = [
    "This server": .sparkleBold, "Recently used": .clockBold, "Smileys": .smileyWinkBold, "People": .handWavingBold, "Animals & Nature": .pawPrintBold,
    "Food & Drink": .forkKnifeBold, "Activities": .soccerBallBold, "Travel & Places": .airplaneTiltBold, "Objects": .lightbulbBold,
    "Symbols": .heartBold, "Flags": .flagBold,
]

// TS EmojiPicker: recent and every group in one list, with a tab row that jumps between them.
struct EmojiPicker: View {
    let connection: ServerConnection
    let pick: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var search = ""
    @State private var top: String?
    @FocusState private var typing: Bool

    private var query: String { search.trimmingCharacters(in: .whitespaces) }
    private var sections: [(label: String, items: [EmojiItem])] {
        if !query.isEmpty {
            guard let r = connection.emojiResults, r.query == query else { return [] }
            return r.items.isEmpty ? [] : [("Results for “\(query)”", Self.ranked(r.items, query: query))]
        }
        guard let p = connection.emojiPicker else { return [] }
        return ([("This server", p.custom), ("Recently used", p.recent)] + p.groups.map { ($0.label, $0.items) }).filter { !$0.items.isEmpty }
    }

    var body: some View {
        GeometryReader { g in
            let cell = floor((g.size.width - 32) / CGFloat(cols))
            VStack(alignment: .leading, spacing: 0) {
                Text("React with").font(Theme.font(20, 700)).foregroundStyle(Theme.text).padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 12)
                searchField.padding(.horizontal, 16).padding(.bottom, 10)
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(sections, id: \.label) { s in
                            Text(s.label.uppercased()).font(Theme.font(12, 700)).tracking(0.6).foregroundStyle(Theme.muted)
                                .frame(height: 32, alignment: .bottom).padding(.bottom, 4).id("\(s.label)#h")
                            ForEach(Array(stride(from: 0, to: s.items.count, by: cols)), id: \.self) { i in
                                HStack(spacing: 0) {
                                    ForEach(s.items[i ..< min(i + cols, s.items.count)], id: \.e) { e in
                                        Button { choose(e.e) } label: { EmojiGlyph(src: e.e, size: 28, picture: e.u.flatMap(URL.init(string:))).frame(width: cell, height: cell) }
                                            .buttonStyle(RowPress()).clipShape(RoundedRectangle(cornerRadius: 10))
                                            .accessibilityLabel("React with :\(e.n):")
                                    }
                                }
                                .id("\(s.label)#\(i)")
                            }
                        }
                        if !query.isEmpty, connection.emojiResults?.query == query, sections.isEmpty {
                            Text("No emoji called that.").font(Theme.font(15)).foregroundStyle(Theme.muted).frame(maxWidth: .infinity).padding(.top, 24)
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
        .background(Theme.surface.ignoresSafeArea())
        .presentationDetents([.fraction(0.72), .large])
        .onChange(of: query) { _, q in if !q.isEmpty { connection.ask(.emojiSearch(query: q)) } }
    }

    private var searchField: some View {
        HStack(spacing: 8) {
            IconView(.magnifyingGlassBold, size: 16, color: Theme.muted)
            TextField("", text: $search, prompt: Text("Search emoji").foregroundStyle(Theme.muted))
                .font(Theme.font(16)).foregroundStyle(Theme.text).focused($typing)
                .textInputAutocapitalization(.never).autocorrectionDisabled().submitLabel(.search)
                .onSubmit { if let first = sections.first?.items.first { choose(first.e) } }
            if !search.isEmpty {
                Button { search = "" } label: { IconView(.xBold, size: 14, color: Theme.muted).frame(width: 30, height: 30) }
                    .buttonStyle(.plain).accessibilityLabel("Clear search")
            }
        }
        .padding(.horizontal, 14).frame(height: 42)
        .contentShape(Rectangle()).onTapGesture { typing = true }
        .background(Theme.bg, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(search.isEmpty ? Theme.border : Theme.accent))
    }

    private var tabs: some View {
        let current = top.map { String($0.prefix { $0 != "#" }) } ?? sections.first?.label
        return HStack {
            ForEach(sections, id: \.label) { s in
                let on = s.label == current
                Button { withAnimation { top = "\(s.label)#h" } } label: {
                    IconView(icons[s.label] ?? .smileyWinkBold, size: 20, color: on ? Theme.accent : Theme.muted)
                        .frame(width: 32, height: 32).background(on ? Theme.surfaceHover : .clear, in: RoundedRectangle(cornerRadius: 10))
                }
                .buttonStyle(.plain).accessibilityLabel(s.label).accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
                if s.label != sections.last?.label { Spacer(minLength: 0) }
            }
        }
        .padding(.horizontal, 10).padding(.top, 6).padding(.bottom, 8)
        .overlay(alignment: .top) { Theme.border.frame(height: 1) }
    }

    static func ranked(_ items: [EmojiItem], query: String) -> [EmojiItem] {
        let needle = query.lowercased()
        func tier(_ name: String) -> Int {
            let key = name.lowercased()
            if key.hasPrefix(needle) { return 0 }
            if key.split(whereSeparator: { $0 == "_" || $0 == "-" }).contains(where: { $0.hasPrefix(needle) }) { return 1 }
            return key.contains(needle) ? 2 : 3
        }
        var scored: [(rank: Int, item: EmojiItem)] = items.map { (tier($0.n), $0) }
        scored.sort { a, b in
            if a.rank != b.rank { return a.rank < b.rank }
            return a.item.n.localizedCompare(b.item.n) == .orderedAscending
        }
        return scored.map { $0.item }
    }

    private func choose(_ src: String) {
        pick(src)
        dismiss()
    }
}
