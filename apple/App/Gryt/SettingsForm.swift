import Gryt
import PhotosUI
import SwiftUI

// One page of server settings. Every change saves itself.
struct SettingsFormScreen: View {
    let connection: ServerConnection
    let value: String
    var sheet = false
    @Environment(Shell.self) private var shell
    @Environment(\.dismiss) private var dismiss
    @State private var asking: SettingsForm.Card.Action?
    @State private var pictureFor: [String: String]?
    @State private var picking = false
    @State private var photo: PhotosPickerItem?
    @State private var choosing = false
    @State private var browsing = false
    @State private var gallery = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var tab = ""
    @State private var next: Next?
    @State private var sheetFor: Next?

    private struct Next: Identifiable, Hashable { let id: String }

    static let icons: [String: Icon] = ["profile": .pencilSimpleFill, "uploads": .uploadSimpleFill, "chat": .chatTeardropTextFill, "joining": .doorOpenFill, "reports": .shieldWarningFill, "waiting": .userPlusFill, "audit": .listChecksFill, "bots": .robotFill, "webhooks": .linkFill, "storage": .archiveFill, "folders": .listChecksFill, "roles": .shieldCheckFill, "emoji": .smileyFill]

    var body: some View {
        let loads = connection.rights?.forms.first { $0.value == value }
        let form = connection.settingsPages[value] ?? connection.overview?.pages.first { $0.value == value }
        let loading = loads != nil || value.contains(":") || value == "card" || value == "owl"
        let tabs = form?.tabs ?? []
        let open = tabs.first { $0.value == tab } ?? tabs.first
        VStack(spacing: 0) {
            if sheet {
                Text(form?.label ?? "").font(Theme.font(19, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 16).padding(.top, 24)
            } else {
                YouHeader(title: form?.label ?? loads?.label ?? (loading ? "" : tr("Server settings")), trailing: form?.top.map { top in (top.label, { run(top.command) }) }, menu: (form?.menu ?? []).map { item in (item.label, { run(item.command) }) })
            }
            VStack(spacing: 12) {
                if let preview = open?.preview ?? form?.preview { SettingsPreview(connection: connection, preview: preview) }
                if tabs.count > 1 {
                    Picker("", selection: Binding(get: { open?.value ?? "" }, set: { tab = $0 })) { ForEach(tabs, id: \.value) { Text($0.label).tag($0.value) } }.pickerStyle(.segmented)
                }
            }
            .padding(.horizontal, 16).padding(.top, (open?.preview ?? form?.preview) == nil && tabs.count < 2 ? 0 : 12)
            ScrollViewReader { reader in
            if let jump = open?.jump { SettingsJump(titles: jump) { title in withAnimation(.easeOut(duration: 0.3)) { reader.scrollTo(title, anchor: .top) } } }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 20) {
                    if form == nil { ProgressView().tint(Theme.muted).frame(maxWidth: .infinity).padding(.top, 24) }
                    ForEach(shown(form, open?.value), id: \.id) { _, section in
                        VStack(alignment: .leading, spacing: 8) {
                            if section.rule == true {
                                HStack(spacing: 12) {
                                    Text(section.title).font(Theme.font(14, 600)).foregroundStyle(Theme.muted).accessibilityAddTraits(.isHeader)
                                    Theme.border.frame(height: 1)
                                }
                            } else if !section.title.isEmpty { Text(section.title).font(Theme.font(15, 600)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader) }
                            if section.bare == true {
                                VStack(alignment: .leading, spacing: 14) { parts(section) }
                            } else if !section.parts.isEmpty {
                                AdminCard { parts(section) }
                            }
                            ForEach(section.cards ?? []) { card($0) }
                        }
                    }
                    if sheet, let foot = form?.foot { VStack(spacing: 8) { buttons(foot) } }
                }
                .padding(16).padding(.bottom, sheet ? 8 : overBar && form?.foot == nil ? TabBar.space + 40 : 40)
            }
            .scrollDismissesKeyboard(.interactively)
            // Every tab starts at its own top, however far down the last one was.
            .id(open?.value)
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if !sheet, let foot = form?.foot {
                HStack(spacing: 8) { buttons(foot) }.padding(16).padding(.bottom, overBar ? TabBar.space : 0)
                    .background { Theme.surface.ignoresSafeArea().overlay(alignment: .top) { Theme.border.frame(height: 1) } }
            }
        }
        .background { if !sheet { Theme.bg.ignoresSafeArea() } }
        .toolbar(.hidden, for: .navigationBar)
        .navigationDestination(item: $next) { SettingsFormScreen(connection: connection, value: $0.id) }
        .sheet(item: $sheetFor) { SettingsFormScreen(connection: connection, value: $0.id, sheet: true).sheetLook([.medium, .large]) }
        // Not kept: what was half typed isn't there the next time it opens.
        .onDisappear { if sheet || value.hasPrefix("look:") { connection.settingsPages[value] = nil } }
        .onChange(of: connection.settingsDone) { _, done in if done == value { dismiss() } }
        .confirmationDialog(tr("Add emoji"), isPresented: $choosing) {
            Button(tr("Photos")) { gallery = true }
            Button(tr("Files")) { browsing = true }
        } message: { Text(tr("Files can be several pictures, or a zip of them.")) }
        .photosPicker(isPresented: $gallery, selection: $photos, maxSelectionCount: 50, matching: .images, preferredItemEncoding: .compatible)
        .fileImporter(isPresented: $browsing, allowedContentTypes: [.image, .movie, .zip], allowsMultipleSelection: true) { result in
            hand((try? result.get())?.compactMap { stagedFile($0) } ?? [])
        }
        .onChange(of: photos) { _, items in
            guard !items.isEmpty else { return }
            photos = []
            Task {
                var staged: [StagedFile] = []
                for item in items { if let file = await stagedPhoto(item) { staged.append(file) } }
                hand(staged)
            }
        }
        .onChange(of: connection.settingsNext) { _, next in
            guard let next, !sheet, next.hasPrefix("\(value):") else { return }
            connection.settingsNext = nil
            sheetFor = Next(id: next)
        }
        .onChange(of: connection.overview) { if value == "server:invite" { connection.ask(.settingsPage(value)) } }
        .onChange(of: connection.customEmojis) { if value == "emoji" { connection.ask(.settingsPage(value)) } }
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
                guard let file = await stagedPhoto(item)?.file else { return connection.onChatError(tr("Couldn’t read that picture.")) }
                connection.ask(.answer(command.merging(["path": file.path, "name": file.name, "mime": file.mime]) { $1 }))
            }
        }
        .alert(asking?.confirm?.title ?? "", isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } }), presenting: asking) { action in
            Button(action.confirm?.label ?? action.label, role: .destructive) { connection.ask(.answer(action.command)) }
            Button(tr("Cancel"), role: .cancel) {}
        } message: { Text($0.confirm?.text ?? "") }
    }

    private func save(_ p: SettingsForm.Part, _ text: String) {
        if let command = p.command { run(command.merging(["value": text]) { $1 }) } else { connection.ask(.serverSetting(key: p.key ?? "", text: text)) }
    }

    private func run(_ command: [String: String]) {
        if command["type"] == "scope", let id = command["id"] { return connection.openScope(Channel(folder: id, name: command["label"] ?? tr("Folder"))) }
        if command["everywhere"] != nil { return shell.connections.values.forEach { $0.ask(.answer(command)) } }
        if command["paste"] != nil { return connection.ask(.answer(command.merging(["value": UIPasteboard.general.string ?? ""]) { $1 })) }
        if command["pick"] == "files" { return (pictureFor, choosing) = (command, true) }
        if command["pick"] != nil { return (pictureFor, picking) = (command, true) }
        if let to = command["value"] {
            if command["type"] == "page" { return next = Next(id: to) }
            if command["type"] == "sheet" { return sheetFor = Next(id: to) }
        }
        guard command["type"] == "copy" else { return connection.ask(.answer(command)) }
        UIPasteboard.general.string = command["text"]
        connection.onChatError(command["toast"] ?? "")
    }

    // The pages under You have the tab bar over their bottom edge.
    private var overBar: Bool { !sheet && (value == "card" || value == "owl") }

    // Its title is what the shortcuts scroll to.
    private func shown(_ form: SettingsForm?, _ tab: String?) -> [(id: String, section: SettingsForm.Section)] {
        (form?.sections ?? []).enumerated().filter { $1.tab == nil || $1.tab == tab }.map { ($1.rule == true ? $1.title : "section-\($0)", $1) }
    }

    private func hand(_ staged: [StagedFile]) {
        guard !staged.isEmpty, let command = pictureFor else { return }
        let files = staged.map { ["path": $0.file.path, "name": $0.file.name, "mime": $0.file.mime] }
        let text = (try? JSONEncoder().encode(files)).flatMap { String(data: $0, encoding: .utf8) } ?? "[]"
        connection.ask(.answer(command.merging(["files": text]) { $1 }))
    }

    private func buttons(_ foot: [SettingsForm.Card.Action]) -> some View {
        ForEach(foot, id: \.label) { action in
            GrytButton(title: action.label, tone: action.danger ? .danger : action.plain == true ? .neutral : .primary, size: .large, wide: true) { act(action) }
        }
    }

    private func act(_ action: SettingsForm.Card.Action) {
        if action.confirm == nil { run(action.command) } else { asking = action }
    }

    private func parts(_ section: SettingsForm.Section) -> some View {
        ForEach(section.parts.enumerated().map { (id: $1.key ?? $1.command?["value"] ?? "\($0)", at: $0, part: $1) }, id: \.id) { _, i, p in
            if i > 0, p.kind == "link" || p.kind == "group" { Theme.border.frame(height: 1) }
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
        case "group": SettingsGroup(part: p) { AnyView(part($0, in: "")) }
        case "form":
            SettingsAsk(part: p) { save(p, $0) }
        case "text", "lines", "number":
            HStack(alignment: .top, spacing: 12) {
                if let picture = p.picture { SettingsArt(png: nil, picture: picture, square: true).frame(width: 44, height: 44).clipShape(RoundedRectangle(cornerRadius: 10)) }
                VStack(alignment: .leading, spacing: 4) {
                    SettingsField(part: p) { save(p, $0) }
                    if let problem = p.problem { Text(problem).font(Theme.font(12)).foregroundStyle(Theme.dangerText) }
                }
                if let drop = p.drop {
                    Button { run(drop) } label: { IconView(.xBold, size: 16, color: Theme.muted).frame(width: 40, height: 44).contentShape(Rectangle()) }
                        .buttonStyle(PressScale()).accessibilityLabel(tr("Leave this one out"))
                }
            }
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
        AdminField(label: part.label ?? "", count: part.kind == "lines" ? part.limit.map { trf("{number} of {total}", ["number": text.count, "total": $0]) } ?? "" : "", text: $text, placeholder: part.placeholder ?? "", keyboard: part.kind == "number" ? .decimalPad : .default, lines: part.kind == "lines", done: left)
            // An echo of an earlier key would take back what was typed since.
            .onChange(of: part.value) { if part.live != true { text = part.value ?? "" } }
            .onChange(of: text) {
                if let limit = part.limit, text.count > limit { text = String(text.prefix(limit)) }
                if part.live == true { save(text) }
            }
            .onDisappear(perform: left)
    }
}
