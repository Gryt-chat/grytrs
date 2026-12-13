import Gryt
import SwiftUI
import UIKit

private let formats = [
    ("Bold", "**"), ("Italic", "*"), ("Strikethrough", "~~"), ("Code", "`"), ("Link", "[]"),
    ("Heading 1", "# "), ("Heading 2", "## "), ("Heading 3", "### "),
    ("Bullet list", "- "), ("Numbered list", "1. "), ("Quote", "> ")
]

struct ComposerTools: View {
    @Binding var text: String
    @Binding var selection: NSRange
    let connection: ServerConnection
    var conversation: Conversation?

    private struct Pick: Identifiable {
        let id: String
        let name: String
        let label: String
        let insert: String
    }

    private var edit: ComposerEdit { ComposerEdit(text: text, selection: selection) }

    private func choices(_ trigger: Character, _ term: String) -> [Pick] {
        let candidates: [Pick]
        if trigger == "#" {
            candidates = connection.channels.filter { !$0.name.contains("]") && !$0.id.contains(")") }.map { Pick(id: $0.id, name: $0.name, label: "#\($0.name)", insert: "[#\($0.name)](channel:\($0.id)) ") }
        } else {
            let participants = conversation.map { Set($0.members.map(\.id) + [$0.other?.id].compactMap { $0 }) }
            candidates = connection.members.compactMap { member in
                guard !member.name.contains("]"), !member.id.contains(")"), participants?.contains(member.id) ?? true else { return nil }
                return Pick(id: member.id, name: member.name, label: "@\(member.name)\(member.tag ?? "")",
                            insert: "[@\(member.name)](mention:\(member.id)) ")
            }
        }
        let needle = term.lowercased()
        let matches = candidates.filter { needle.isEmpty || $0.name.lowercased().contains(needle) }
        let first = matches.filter { $0.name.lowercased().hasPrefix(needle) }
        let rest = matches.filter { !$0.name.lowercased().hasPrefix(needle) }
        return Array((first + rest).prefix(8))
    }

    var body: some View {
        VStack(spacing: 0) {
            if let query = edit.query {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack {
                        ForEach(choices(query.trigger, query.term)) { pick in
                            Button(pick.label) {
                                var next = edit
                                next.replace(query.range, with: pick.insert)
                                (text, selection) = (next.text, next.selection)
                            }.padding(8)
                        }
                    }
                }
            }
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 4) {
                    ForEach(formats, id: \.0) { label, mark in
                        Button(label) {
                            var next = edit
                            next.format(mark)
                            (text, selection) = (next.text, next.selection)
                        }.padding(8)
                    }
                }
            }
        }.font(Theme.font(14, 600)).foregroundStyle(Theme.text)
    }
}

struct ComposerField: UIViewRepresentable {
    @Binding var text: String
    @Binding var selection: NSRange
    @Binding var focused: Bool
    let label: String

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.delegate = context.coordinator
        view.backgroundColor = .clear
        view.font = UIFont(name: "AtkinsonHyperlegibleNext-Regular", size: 16) ?? .systemFont(ofSize: 16)
        view.textContainerInset = .zero
        view.textContainer.lineFragmentPadding = 0
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        let coordinator = context.coordinator
        coordinator.parent = self
        coordinator.updating = true
        defer { coordinator.updating = false }
        view.accessibilityLabel = label
        view.accessibilityValue = text.isEmpty ? label : nil
        view.textColor = UIColor(Theme.text)
        if view.markedTextRange == nil {
            if view.text != text { view.text = text }
            if Range(selection, in: text) != nil && view.selectedRange != selection {
                view.selectedRange = selection
                view.scrollRangeToVisible(selection)
            }
        }
        if focused && !view.isFirstResponder {
            if view.window != nil { view.becomeFirstResponder() }
            else { Task { @MainActor [weak view] in if coordinator.parent.focused { view?.becomeFirstResponder() } } }
        }
        if !focused && view.isFirstResponder { view.resignFirstResponder() }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UITextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width > 0, let line = uiView.font?.lineHeight else { return nil }
        let height = uiView.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        return CGSize(width: width, height: min(ceil(line * 6), max(ceil(line), height)))
    }

    final class Coordinator: NSObject, UITextViewDelegate {
        var parent: ComposerField
        var updating = false
        init(_ parent: ComposerField) { self.parent = parent }

        func textViewDidChange(_ view: UITextView) {
            if !updating { (parent.text, parent.selection) = (view.text, view.selectedRange) }
        }

        func textViewDidChangeSelection(_ view: UITextView) {
            if !updating && view.text == parent.text { parent.selection = view.selectedRange }
        }

        func textViewDidBeginEditing(_ view: UITextView) { if !updating { parent.focused = true } }
        func textViewDidEndEditing(_ view: UITextView) { if !updating { parent.focused = false } }
    }
}
