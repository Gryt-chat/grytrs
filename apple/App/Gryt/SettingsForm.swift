import Gryt
import PhotosUI
import SwiftUI

// One page of server settings. Every change saves itself.
struct SettingsFormScreen: View {
    let connection: ServerConnection
    let value: String
    var sheet = false
    @Environment(\.dismiss) private var dismiss
    @State private var asking: SettingsForm.Card.Action?
    @State private var pictureFor: [String: String]?
    @State private var picking = false
    @State private var photo: PhotosPickerItem?
    @State private var tab = ""
    @State private var next: Next?
    @State private var sheetFor: Next?

    private struct Next: Identifiable, Hashable { let id: String }

    static let icons: [String: Icon] = ["profile": .pencilSimpleFill, "uploads": .uploadSimpleFill, "chat": .chatTeardropTextFill, "joining": .doorOpenFill, "reports": .shieldWarningFill, "waiting": .userPlusFill, "audit": .listChecksFill, "bots": .robotFill, "webhooks": .linkFill, "storage": .archiveFill, "folders": .listChecksFill]

    var body: some View {
        let loads = connection.rights?.forms.first { $0.value == value }
        let form = connection.settingsPages[value] ?? connection.overview?.pages.first { $0.value == value }
        let loading = loads != nil || value.contains(":")
        let tabs = form?.tabs ?? []
        let open = tabs.first { $0.value == tab } ?? tabs.first
        VStack(spacing: 0) {
            if sheet {
                Text(form?.label ?? "").font(Theme.font(19, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 16).padding(.top, 24)
            } else {
                YouHeader(title: form?.label ?? loads?.label ?? (loading ? "" : "Server settings"), trailing: form?.top.map { top in (top.label, { run(top.command) }) })
            }
            VStack(spacing: 12) {
                if let preview = open?.preview ?? form?.preview { SettingsPreview(connection: connection, preview: preview) }
                if tabs.count > 1 {
                    Picker("", selection: Binding(get: { open?.value ?? "" }, set: { tab = $0 })) { ForEach(tabs, id: \.value) { Text($0.label).tag($0.value) } }.pickerStyle(.segmented)
                }
            }
            .padding(.horizontal, 16).padding(.top, (open?.preview ?? form?.preview) == nil && tabs.count < 2 ? 0 : 12)
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if form == nil { ProgressView().tint(Theme.muted).frame(maxWidth: .infinity).padding(.top, 24) }
                    ForEach(Array((form?.sections ?? []).enumerated()).filter { $0.element.tab == nil || $0.element.tab == open?.value }, id: \.offset) { _, section in
                        VStack(alignment: .leading, spacing: 8) {
                            if !section.title.isEmpty { Text(section.title).font(Theme.font(15, 600)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader) }
                            if section.bare == true {
                                VStack(alignment: .leading, spacing: 14) { parts(section) }
                            } else if !section.parts.isEmpty {
                                AdminCard { parts(section) }
                            }
                            ForEach(section.cards ?? []) { card($0) }
                        }
                    }
                    if let foot = form?.foot {
                        VStack(spacing: 8) {
                            ForEach(foot, id: \.label) { action in
                                GrytButton(title: action.label, tone: action.danger ? .danger : .primary, size: .large, wide: true) { act(action) }
                            }
                        }
                    }
                }
                .padding(16).padding(.bottom, sheet ? 8 : 40)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .background { if !sheet { Theme.bg.ignoresSafeArea() } }
        .toolbar(.hidden, for: .navigationBar)
        .navigationDestination(item: $next) { SettingsFormScreen(connection: connection, value: $0.id) }
        .sheet(item: $sheetFor) { SettingsFormScreen(connection: connection, value: $0.id, sheet: true).sheetLook([.medium, .large]) }
        // Not kept: what was half typed isn't there the next time it opens.
        .onDisappear { if sheet || value.hasPrefix("look:") { connection.settingsPages[value] = nil } }
        .onChange(of: connection.settingsDone) { _, done in if done == value { dismiss() } }
        .onChange(of: connection.sidebar) { if value == "folders" { connection.ask(.settingsPage(value)) } }
        .onChange(of: connection.refusals) { if value.hasPrefix("channel:") { connection.ask(.settingsPage(value)) } }
        .task {
            connection.settingsDone = nil
            if loading { connection.ask(.settingsPage(value)) }
        }
        .photosPicker(isPresented: $picking, selection: $photo, matching: pictureFor?["pick"] == "media" ? .any(of: [.images, .videos]) : .images, preferredItemEncoding: .compatible)
        .onChange(of: photo) { _, item in
            guard let item, let command = pictureFor else { return }
            photo = nil
            Task {
                guard let file = await stagedPhoto(item)?.file else { return connection.onChatError("Couldn’t read that picture.") }
                connection.ask(.answer(command.merging(["path": file.path, "name": file.name, "mime": file.mime]) { $1 }))
            }
        }
        .alert(asking?.confirm?.title ?? "", isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } }), presenting: asking) { action in
            Button(action.confirm?.label ?? action.label, role: .destructive) { connection.ask(.answer(action.command)) }
            Button("Cancel", role: .cancel) {}
        } message: { Text($0.confirm?.text ?? "") }
    }

    private func save(_ p: SettingsForm.Part, _ text: String) {
        if let command = p.command { connection.ask(.answer(command.merging(["value": text]) { $1 })) } else { connection.ask(.serverSetting(key: p.key ?? "", text: text)) }
    }

    private func run(_ command: [String: String]) {
        if command["type"] == "scope", let id = command["id"] { return connection.openScope(Channel(folder: id, name: command["label"] ?? "Folder")) }
        if command["pick"] != nil { return (pictureFor, picking) = (command, true) }
        if let to = command["value"] {
            if command["type"] == "page" { return next = Next(id: to) }
            if command["type"] == "sheet" { return sheetFor = Next(id: to) }
        }
        guard command["type"] == "copy" else { return connection.ask(.answer(command)) }
        UIPasteboard.general.string = command["text"]
        connection.onChatError(command["toast"] ?? "")
    }

    private func act(_ action: SettingsForm.Card.Action) {
        if action.confirm == nil { run(action.command) } else { asking = action }
    }

    private func parts(_ section: SettingsForm.Section) -> some View {
        ForEach(section.parts.enumerated().map { (id: $1.key ?? $1.command?["value"] ?? "\($0)", at: $0, part: $1) }, id: \.id) { _, i, p in
            if i > 0, p.kind == "link" { Theme.border.frame(height: 1) }
            part(p, in: section.title)
        }
    }

    private func toggle(_ p: SettingsForm.Part) -> some View {
        SettingsSwitch(part: p, again: connection.refusals) { on in
            if let command = p.command { connection.ask(.answer(command.merging(["on": "\(on)"]) { $1 })) } else { connection.ask(.serverSwitch(key: p.key ?? "", on: on)) }
        }
    }

    private func card(_ card: SettingsForm.Card) -> some View {
        AdminCard {
            HStack(spacing: 12) {
                if let face = card.face { Avatar(size: 40, picture: face.url.flatMap(URL.init), initial: face.letter) }
                VStack(alignment: .leading, spacing: 4) {
                    Text(card.title).font(Theme.font(15, 700)).foregroundStyle(Theme.text)
                    let under = ([shortAgo(card.at), card.by ?? ""] + card.chips).filter { !$0.isEmpty }
                    if !under.isEmpty { Text(under.joined(separator: " · ")).font(Theme.font(12)).foregroundStyle(Theme.muted) }
                }
            }
            ForEach(Array(card.lines.enumerated()), id: \.offset) { _, line in
                VStack(alignment: .leading, spacing: 4) {
                    if let text = line.text { Text(text).font(Theme.font(14)).foregroundStyle(Theme.text) }
                    if let note = line.note { Text(note).font(Theme.font(12)).foregroundStyle(Theme.muted) }
                }
            }
            ForEach(card.parts ?? [], id: \.key) { part($0, in: "") }
            if let files = card.files, !files.isEmpty { Attachments(files: files) }
            if !card.actions.isEmpty {
                HStack(spacing: 8) {
                    ForEach(card.actions, id: \.label) { action in
                        GrytButton(title: action.label, tone: action.danger ? .ghost : .neutral, size: .small) { act(action) }
                    }
                }
            }
        }
    }

    @ViewBuilder private func part(_ p: SettingsForm.Part, in title: String) -> some View {
        let key = p.key ?? "", label = p.label ?? ""
        switch p.kind {
        case "switch":
            toggle(p)
        case "pick":
            VStack(alignment: .leading, spacing: 6) {
                if label != title { Text(label).font(Theme.font(13, 600)).foregroundStyle(Theme.text) }
                Picker(label, selection: Binding(get: { p.value ?? "" }, set: { save(p, $0) })) {
                    ForEach(p.options ?? [], id: \.value) { Text($0.label).tag($0.value) }
                }
                .pickerStyle(.menu).tint(Theme.text)
            }
        case "segment":
            VStack(alignment: .leading, spacing: 8) {
                if !label.isEmpty { SettingsLabel(text: label) }
                Picker(label, selection: Binding(get: { p.value ?? "" }, set: { save(p, $0) })) {
                    ForEach(p.options ?? [], id: \.value) { Text($0.label).tag($0.value) }
                }
                .pickerStyle(.segmented)
            }
        case "chips": SettingsChips(part: p) { save(p, $0) }
        case "tiles": SettingsTiles(connection: connection, part: p) { save(p, $0) }
        case "colour": SettingsColours(part: p) { save(p, $0) }
        case "range": SettingsRange(part: p) { save(p, $0) }
        case "link": SettingsLink(part: p) { if let command = p.command { run(command) } }
        case "button": GrytButton(title: label, tone: p.danger == true ? .danger : .neutral, wide: true) { if let command = p.command { run(command) } }
        case "form":
            SettingsAsk(part: p) { save(p, $0) }
        case "text", "lines", "number":
            SettingsField(part: p) { save(p, $0) }
        default:
            Text(p.text ?? "").font(Theme.font(12)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
        }
    }
}

// Moves at once, and falls back to what the server says when it answers or refuses.
struct SettingsSwitch: View {
    let part: SettingsForm.Part
    let again: Int
    let set: (Bool) -> Void
    @State private var changed: Bool?

    var body: some View {
        Toggle(isOn: Binding(get: { changed ?? part.on ?? false }, set: { changed = $0; set($0) })) {
            VStack(alignment: .leading, spacing: 2) {
                Text(part.label ?? "").font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                if let text = part.text { Text(text).font(Theme.font(12)).foregroundStyle(Theme.muted) }
            }
        }
        .tint(Theme.accent)
        .onChange(of: part.on) { changed = nil }
        .onChange(of: again) { changed = nil }
    }
}

// Typed first, then sent with a button, for what can't be undone by typing again.
private struct SettingsAsk: View {
    let part: SettingsForm.Part
    let send: (String) -> Void
    @State private var text = ""

    var body: some View {
        AdminField(label: part.label ?? "", text: $text, placeholder: part.placeholder ?? "")
        GrytButton(title: part.text ?? "", size: .small) {
            send(text)
            text = ""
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

    private func left() { if part.live != true, text != part.value { save(text) } }

    var body: some View {
        AdminField(label: part.label ?? "", text: $text, placeholder: part.placeholder ?? "", keyboard: part.kind == "number" ? .decimalPad : .default, lines: part.kind == "lines", done: left)
            // An echo of an earlier key would take back what was typed since.
            .onChange(of: part.value) { if part.live != true { text = part.value ?? "" } }
            .onChange(of: text) {
                if let limit = part.limit, text.count > limit { text = String(text.prefix(limit)) }
                if part.live == true { save(text) }
            }
            .onDisappear(perform: left)
    }
}
