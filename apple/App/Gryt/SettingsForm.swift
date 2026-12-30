import Gryt
import SwiftUI

// One page of server settings. Every change saves itself.
struct SettingsFormScreen: View {
    let connection: ServerConnection
    let value: String
    @State private var changed: [String: Bool] = [:]

    static let icons: [String: Icon] = ["profile": .pencilSimpleFill, "uploads": .uploadSimpleFill, "chat": .chatTeardropTextFill, "joining": .doorOpenFill]

    var body: some View {
        let form = connection.overview?.pages.first { $0.value == value }
        VStack(spacing: 0) {
            YouHeader(title: form?.label ?? "Server settings")
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    ForEach(form?.sections ?? [], id: \.title) { section in
                        VStack(alignment: .leading, spacing: 8) {
                            if !section.title.isEmpty { Text(section.title).font(Theme.font(15, 600)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader) }
                            AdminCard { ForEach(Array(section.parts.enumerated()), id: \.offset) { part($0.element, in: section.title) } }
                        }
                    }
                }
                .padding(16).padding(.bottom, 40)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .onChange(of: connection.overview) { changed = [:] }
        .onChange(of: connection.refusals) { changed = [:] }
    }

    @ViewBuilder private func part(_ p: SettingsForm.Part, in title: String) -> some View {
        let key = p.key ?? "", label = p.label ?? ""
        switch p.kind {
        case "switch":
            Toggle(isOn: Binding(get: { changed[key] ?? p.on ?? false }, set: { changed[key] = $0; connection.ask(.serverSwitch(key: key, on: $0)) })) {
                Text(label).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
            }
            .tint(Theme.accent)
        case "pick":
            VStack(alignment: .leading, spacing: 6) {
                if label != title { Text(label).font(Theme.font(13, 600)).foregroundStyle(Theme.text) }
                Picker(label, selection: Binding(get: { p.value ?? "" }, set: { connection.ask(.serverSetting(key: key, text: $0)) })) {
                    ForEach(p.options ?? [], id: \.value) { Text($0.label).tag($0.value) }
                }
                .pickerStyle(.menu).tint(Theme.text)
            }
        case "text", "lines", "number":
            SettingsField(part: p) { connection.ask(.serverSetting(key: key, text: $0)) }
        default:
            Text(p.text ?? "").font(Theme.font(12)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
        }
    }
}

private struct SettingsField: View {
    let part: SettingsForm.Part
    let save: (String) -> Void
    @State private var text: String

    init(part: SettingsForm.Part, save: @escaping (String) -> Void) {
        (self.part, self.save) = (part, save)
        _text = State(initialValue: part.value ?? "")
    }

    var body: some View {
        AdminField(label: part.label ?? "", text: $text, placeholder: part.placeholder ?? "", keyboard: part.kind == "number" ? .decimalPad : .default, lines: part.kind == "lines") {
            if text != part.value { save(text) }
        }
        .onChange(of: part.value) { text = part.value ?? "" }
        .onDisappear { if text != part.value { save(text) } }
    }
}
