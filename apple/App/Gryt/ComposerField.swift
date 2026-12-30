import Gryt
import SwiftUI
import UIKit

private let marks = [
    (msg("Bold"), "bold"), (msg("Italic"), "italic"), (msg("Strikethrough"), "strike"), (msg("Code"), "code"), (msg("Link"), "link"),
    (msg("Heading 1"), "h1"), (msg("Heading 2"), "h2"), (msg("Heading 3"), "h3"),
    (msg("Bullet list"), "list"), (msg("Numbered list"), "olist"), (msg("Quote"), "quote")
]

struct ComposerTools: View {
    @Binding var text: String
    @Binding var selection: NSRange
    let connection: ServerConnection
    let conversationId: String
    var formats = true
    @State private var requestId = ""
    @State private var confirming: String?

    private var edit: ComposerEdit { ComposerEdit(text: text, selection: selection) }

    // Mentions come from gryt-ffi, which knows channel permissions, roles and @everyone.
    private var picks: [MentionCandidate] {
        guard let answer = connection.mentionCandidates, answer.requestId == requestId else { return [] }
        return answer.items
    }

    var body: some View {
        VStack(spacing: 0) {
            if let query = edit.query {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack {
                        ForEach(picks, id: \.insert) { pick in
                            let mass = pick.kind == "everyone" || pick.kind == "here"
                            let sigil = pick.kind == "channel" ? "#" : "@"
                            Button(confirming == pick.insert ? trf("Tap again to mention {sigil}{name}", ["sigil": sigil, "name": pick.name]) : "\(sigil)\(pick.name)\(pick.tag ?? "")") {
                                if mass && confirming != pick.insert {
                                    confirming = pick.insert
                                    return
                                }
                                var next = edit
                                next.replace(query.range, with: pick.insert)
                                (text, selection) = (next.text, next.selection)
                            }.padding(8)
                        }
                    }
                }
                .task(id: "\(query.trigger)\(query.term)") {
                    try? await Task.sleep(for: .milliseconds(100))
                    guard !Task.isCancelled else { return }
                    let id = UUID().uuidString
                    requestId = id
                    confirming = nil
                    connection.ask(.mentionCandidates(requestId: id, conversationId: conversationId, query: query.term, sigil: String(query.trigger)))
                }
            }
            if let query = edit.emojiQuery {
                let found = connection.emojiResults.flatMap { $0.query == query.term ? $0.items : nil }.map { all in Array((all.filter { $0.e.hasPrefix(":") } + all.filter { !$0.e.hasPrefix(":") }).prefix(15)) } ?? []
                if !found.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 4) {
                            ForEach(found, id: \.e) { item in
                                Button {
                                    var next = edit
                                    next.replace(query.range, with: item.e + " ")
                                    (text, selection) = (next.text, next.selection)
                                } label: {
                                    HStack(spacing: 6) {
                                        EmojiGlyph(src: item.e, size: 24, picture: connection.emojiPicture(item.e))
                                        Text(verbatim: item.n).font(Theme.font(14)).foregroundStyle(Theme.text)
                                    }
                                    .padding(.horizontal, 10).frame(height: 44).contentShape(Rectangle())
                                }
                                .buttonStyle(PressScale()).accessibilityLabel(item.n)
                            }
                        }
                        .padding(.horizontal, 4)
                    }
                }
                Color.clear.frame(height: 0).task(id: query.term) {
                    try? await Task.sleep(for: .milliseconds(100))
                    if !Task.isCancelled { connection.ask(.emojiSearch(query: query.term)) }
                }
            }
            if formats { ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(marks, id: \.0) { label, mark in
                        Button(label) {
                            var next = edit
                            next.format(mark)
                            (text, selection) = (next.text, next.selection)
                        }.padding(8)
                    }
                }
            } }
        }.font(Theme.font(14, 600)).foregroundStyle(Theme.text)
    }
}

struct ComposerField: UIViewRepresentable {
    @Binding var text: String
    @Binding var selection: NSRange
    @Binding var focused: Bool
    let label: String
    var size: CGFloat = 16
    var connection: ServerConnection?
    // A whole page fills the space it's given.
    var page = false

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    fileprivate var font: UIFont { UIFont(name: "AtkinsonHyperlegibleNext-Regular", size: size) ?? .systemFont(ofSize: size) }

    fileprivate func picture(_ source: String) -> CGImage? {
        let set = GrytEmoji.shared
        if source.count > 1, source.hasPrefix(":") { return connection?.emojiPicture(source).flatMap { set.served($0, moves: false) } }
        return set.on ? source.first.flatMap { set.draws($0) ? set.image($0) : nil } : nil
    }

    func makeUIView(context: Context) -> UITextView {
        let view = EmojiTextView()
        view.delegate = context.coordinator
        view.backgroundColor = .clear
        view.font = font
        view.textContainerInset = .zero
        view.textContainer.lineFragmentPadding = 0
        // Three dashes draw a line across a page, and one long one doesn't.
        if page { (view.smartDashesType, view.smartQuotesType, view.alwaysBounceVertical) = (.no, .no, true) }
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        let coordinator = context.coordinator
        coordinator.parent = self
        coordinator.updating = true
        defer { coordinator.updating = false }
        view.accessibilityLabel = label
        view.accessibilityValue = text.isEmpty ? label : text
        // A picture can land after its name was typed.
        let _ = GrytEmoji.shared.served
        if view.markedTextRange == nil {
            coordinator.draw(view, text)
            let shown = view.attributedText!
            let start = shown.shownOffset(selection.location)
            let wanted = NSRange(location: start, length: shown.shownOffset(NSMaxRange(selection)) - start)
            if Range(selection, in: text) != nil && view.selectedRange != wanted {
                view.selectedRange = wanted
                view.scrollRangeToVisible(wanted)
            }
        }
        if focused && !view.isFirstResponder {
            if view.window != nil { view.becomeFirstResponder() }
            else { Task { @MainActor [weak view] in if coordinator.parent.focused { view?.becomeFirstResponder() } } }
        }
        if !focused && view.isFirstResponder { view.resignFirstResponder() }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UITextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width > 0 else { return nil }
        if page { return proposal.height.map { CGSize(width: width, height: $0) } }
        let line = font.lineHeight
        // Only asked to learn how wide it can get.
        guard width.isFinite else { return CGSize(width: width, height: ceil(line)) }
        // Long enough to fill the six lines whatever the letters are, so there's nothing to lay out.
        if CGFloat(uiView.textStorage.length) > width * 4 { return CGSize(width: width, height: ceil(line * 6)) }
        let height = uiView.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        return CGSize(width: width, height: min(ceil(line * 6), max(ceil(line), height)))
    }

    final class Coordinator: NSObject, UITextViewDelegate {
        var parent: ComposerField
        var updating = false
        private var dressed = ""
        private var (ink, link) = (UIColor.label, UIColor.link)
        init(_ parent: ComposerField) { self.parent = parent }

        // The words as they'll look when sent, with their marks faded. Only the attributes change, so the caret and undo stay put.
        private func dress(_ view: UITextView, _ text: String) {
            dressed = text
            let storage = view.textStorage, shown = view.attributedText!, all = NSRange(location: 0, length: shown.length)
            let plain = parent.font, faint = ink.withAlphaComponent(0.4), want = NSMutableAttributedString(attributedString: shown)
            want.addAttributes([.font: plain, .foregroundColor: ink], range: all)
            want.removeAttribute(.strikethroughStyle, range: all)
            let place = shown.places
            for run in Tour.look(text) {
                let from = place(run.at)
                let range = NSRange(location: from, length: place(run.at + run.len) - from)
                let size = plain.pointSize * run.size
                let face = run.bold && run.italic ? "BoldItalic" : run.bold ? tr("Bold") : run.italic ? tr("Italic") : tr("Regular")
                let font = run.code ? .monospacedSystemFont(ofSize: size * 0.94, weight: run.bold ? .bold : .regular) : UIFont(name: "AtkinsonHyperlegibleNext-\(face)", size: size) ?? plain
                want.addAttributes([.font: font, .foregroundColor: run.mark ? faint : run.link ? link : ink], range: range)
                if run.strike { want.addAttribute(.strikethroughStyle, value: NSUnderlineStyle.single.rawValue, range: range) }
            }
            // Touching a word lays its whole paragraph out again, so only the ones that change are.
            storage.beginEditing()
            want.enumerateAttributes(in: all) { look, range, _ in
                var at = range.location
                while at < NSMaxRange(range) {
                    var part = NSRange()
                    let now = storage.attributes(at: at, longestEffectiveRange: &part, in: range)
                    if !(now as NSDictionary).isEqual(to: look) { storage.setAttributes(look, range: part) }
                    at = NSMaxRange(part)
                }
            }
            storage.endEditing()
        }

        // Only when something changes, so typing and its undo stay UIKit's own.
        func draw(_ view: UITextView, _ text: String) {
            let (newInk, newLink) = (UIColor(Theme.text), UIColor(Theme.accentText))
            let painted = !ink.looks(like: newInk) || !link.looks(like: newLink)
            if painted { (ink, link) = (newInk, newLink) }
            let attributes: [NSAttributedString.Key: Any] = [.font: parent.font, .foregroundColor: ink]
            let next = NSAttributedString.drawn(text, attributes, font: parent.font, picture: parent.picture)
            let now = view.attributedText!
            let fresh = painted || now.string != next.string || now.typed != text
            if fresh { view.attributedText = next }
            if fresh || dressed != text { dress(view, text) }
            view.typingAttributes = attributes
            let before = view.selectedRange.location - 1
            if before >= 0, before < view.textStorage.length, let font = view.textStorage.attribute(.font, at: before, effectiveRange: nil) { view.typingAttributes[.font] = font }
        }

        private func selected(_ view: UITextView) -> NSRange {
            let start = view.attributedText.typedOffset(view.selectedRange.location)
            return NSRange(location: start, length: view.attributedText.typedOffset(NSMaxRange(view.selectedRange)) - start)
        }

        func textViewDidChange(_ view: UITextView) {
            if !updating { (parent.text, parent.selection) = (view.attributedText.typed, selected(view)) }
        }

        func textViewDidChangeSelection(_ view: UITextView) {
            if !updating && view.attributedText.typed == parent.text { parent.selection = selected(view) }
        }

        func textView(_ view: UITextView, editMenuForTextIn range: NSRange, suggestedActions: [UIMenuElement]) -> UIMenu? {
            guard range.length > 0 else { return nil }
            let formats = marks.map { label, format in
                UIAction(title: label) { [weak self, weak view] _ in
                    guard let self, let view else { return }
                    var edit = ComposerEdit(text: parent.text, selection: selected(view))
                    edit.format(format)
                    (parent.text, parent.selection) = (edit.text, edit.selection)
                }
            }
            return UIMenu(children: [UIMenu(title: tr("Format"), children: formats)] + suggestedActions)
        }

        func textViewDidBeginEditing(_ view: UITextView) { if !updating { parent.focused = true } }
        func textViewDidEndEditing(_ view: UITextView) { if !updating { parent.focused = false } }
    }
}

private extension UIColor {
    // Two of the theme's colours are never equal, even when they're the same one asked for twice.
    func looks(like other: UIColor) -> Bool {
        [UIUserInterfaceStyle.light, .dark].map(UITraitCollection.init(userInterfaceStyle:)).allSatisfy { resolvedColor(with: $0) == other.resolvedColor(with: $0) }
    }
}
