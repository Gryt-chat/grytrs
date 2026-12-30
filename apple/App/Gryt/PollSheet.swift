import Gryt
import SwiftUI

private let durations: [(label: String, seconds: Int?)] = [(msg("1 hour"), 3600), (msg("1 day"), 86400), (msg("2 days"), 172_800), (msg("1 week"), 604_800), (msg("Never"), nil)]

// TS PollSheet: one empty option stays at the end to type into, up to ten.
struct PollSheet: View {
    let roles: [PollRole]
    let post: (Command) -> Void
    let conversationId: String
    @Environment(\.dismiss) private var dismiss
    @State private var question = ""
    @State private var options = ["", ""]
    @State private var multi = false
    @State private var anonymous = false
    @State private var duration: Int? = 86400
    @State private var limitRoles = false
    @State private var picked: [String] = []
    @State private var tried = false
    @FocusState private var focus: Int?

    private var filled: [String] { options.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty } }
    private var repeated: Bool { Set(filled.map { $0.lowercased() }).count != filled.count }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Button(tr("Cancel")) { dismiss() }.font(Theme.font(16)).foregroundStyle(Theme.accent)
                Spacer()
                Text(tr("New poll")).font(Theme.font(17, 700)).foregroundStyle(Theme.text)
                Spacer()
                Button(tr("Post"), action: send).font(Theme.font(16, 700)).foregroundStyle(problem == nil ? Theme.accent : Theme.muted)
                    .accessibilityHint(problem ?? "")
            }
            .padding(16).padding(.top, 8)
            if tried, let problem {
                Text(problem).font(Theme.font(13)).foregroundStyle(Theme.danger).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 16).padding(.bottom, 12)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    VStack(alignment: .leading, spacing: 6) {
                        label(tr("Question"))
                        field(0, $question, tr("What are we playing Friday?"), max: 300, name: tr("Question"))
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        label(tr("Options"))
                        ForEach(options.indices, id: \.self) { i in
                            HStack(spacing: 4) {
                                field(i + 1, Binding { options[i] } set: { setOption(i, $0) }, i < 2 ? trf("Option {number}", ["number": i + 1]) : tr("Add an option"), max: 100, name: trf("Option {number}", ["number": i + 1]))
                                if !options[i].trimmingCharacters(in: .whitespaces).isEmpty {
                                    icon(.arrowUpBold, trf("Move option {number} up", ["number": i + 1]), on: i > 0) { move(i, i - 1) }
                                    icon(.arrowDownBold, trf("Move option {number} down", ["number": i + 1]), on: i + 1 < options.count && !options[i + 1].trimmingCharacters(in: .whitespaces).isEmpty) { move(i, i + 1) }
                                    icon(.xBold, trf("Remove option {number}", ["number": i + 1]), on: true) { remove(i) }
                                }
                            }
                        }
                        if repeated { Text(tr("Two of the options are the same.")).font(Theme.font(13)).foregroundStyle(Theme.danger) }
                    }
                    toggle(tr("Allow more than one answer"), tr("People can pick several options."), $multi)
                    toggle(tr("Anonymous"), tr("Nobody sees who voted for what, only the totals."), $anonymous)
                    toggle(tr("Only some roles can answer"), tr("Everyone else sees the results."), $limitRoles)
                    if limitRoles {
                        Pills {
                            ForEach(roles) { r in
                                let on = picked.contains(r.id)
                                pill(on) { picked = on ? picked.filter { $0 != r.id } : picked + [r.id] } label: {
                                    if let c = r.color.flatMap(UIColor.init(hex:)) { Circle().fill(Color(uiColor: c)).frame(width: 10, height: 10) }
                                    Text(r.name).font(Theme.font(14)).foregroundStyle(Theme.text)
                                }
                                .accessibilityAddTraits(on ? .isSelected : [])
                            }
                        }
                    }
                    VStack(alignment: .leading, spacing: 6) {
                        label(tr("Ends"))
                        Pills {
                            ForEach(durations, id: \.label) { d in
                                pill(duration == d.seconds) { duration = d.seconds } label: { Text(tr(d.label)).font(Theme.font(14)).foregroundStyle(Theme.text) }
                                    .accessibilityAddTraits(duration == d.seconds ? .isSelected : [])
                            }
                        }
                    }
                }
                .padding(16).padding(.top, -16)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .sheetLook([.large])
        .onAppear { focus = 0 }
    }

    private var problem: String? {
        if question.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return tr("Add a question first.") }
        if filled.count < 2 { return tr("Add at least two options.") }
        if repeated { return tr("Two of the options are the same.") }
        if limitRoles && picked.isEmpty { return tr("Pick at least one role.") }
        return nil
    }

    private func send() {
        tried = true
        if problem != nil { return }
        post(.poll(conversationId: conversationId, question: question.trimmingCharacters(in: .whitespacesAndNewlines), options: filled, multi: multi, anonymous: anonymous, endsInSeconds: duration, allowedRoles: limitRoles ? picked : nil))
        dismiss()
    }

    private func setOption(_ i: Int, _ value: String) {
        options[i] = String(value.prefix(100))
        if !options.contains(where: { $0.trimmingCharacters(in: .whitespaces).isEmpty }) && options.count < 10 { options.append("") }
    }

    private func remove(_ i: Int) {
        options.remove(at: i)
        while options.count < 2 { options.append("") }
    }

    private func move(_ from: Int, _ to: Int) {
        guard options.indices.contains(to) else { return }
        options.swapAt(from, to)
    }

    private func label(_ text: String) -> some View { Text(text).font(Theme.font(13, 700)).foregroundStyle(Theme.muted) }

    private func field(_ tag: Int, _ text: Binding<String>, _ prompt: String, max: Int, name: String) -> some View {
        TextField("", text: text, prompt: Text(prompt).foregroundStyle(Theme.muted))
            .onChange(of: text.wrappedValue) { _, t in if t.count > max { text.wrappedValue = String(t.prefix(max)) } }
            .focused($focus, equals: tag).font(Theme.font(16)).foregroundStyle(Theme.text)
            .accessibilityLabel(name)
            .padding(.horizontal, 14).frame(minHeight: 44)
            .contentShape(Rectangle()).onTapGesture { focus = tag }
            .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Theme.border))
    }

    private func icon(_ icon: Icon, _ name: String, on: Bool, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { IconView(icon, size: 18, color: Theme.muted).frame(width: 32, height: 44).opacity(on ? 1 : 0.3) }
            .buttonStyle(.plain).accessibilityLabel(name)
    }

    private func toggle(_ title: String, _ hint: String, _ value: Binding<Bool>) -> some View {
        Toggle(isOn: value) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(Theme.font(16)).foregroundStyle(Theme.text)
                Text(hint).font(Theme.font(13)).foregroundStyle(Theme.muted)
            }
        }
        .tint(Theme.accent)
    }

    private func pill(_ on: Bool, _ action: @escaping () -> Void, @ViewBuilder label: () -> some View) -> some View {
        Button(action: action) {
            HStack(spacing: 6) { label() }
                .padding(.horizontal, 14).frame(height: 36)
                .background(on ? Theme.accent.opacity(0.16) : .clear, in: Capsule())
                .overlay(Capsule().strokeBorder(on ? Theme.accent : Theme.border))
        }
        .buttonStyle(.plain)
    }
}

private struct Pills<Content: View>: View {
    @ViewBuilder let content: () -> Content
    var body: some View { ScrollView(.horizontal, showsIndicators: false) { HStack(spacing: 6) { content() } } }
}
