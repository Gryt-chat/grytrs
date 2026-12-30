import Gryt
import SwiftUI

struct ThemeScreen: View {
    @Environment(Shell.self) private var shell
    @Environment(\.colorScheme) private var scheme
    @State private var open: Set<String> = []
    @State private var deleting: ThemeCollection.Entry?

    var body: some View {
        VStack(spacing: 0) {
            YouHeader(title: tr("Theme"))
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text(tr("Every palette Gryt ships, plus anything imported from a link. Pick one to use it right away."))
                        .font(Theme.font(15)).foregroundStyle(Theme.muted).lineSpacing(4)
                    ForEach(painted) { group in
                        section(group.title, group.note ?? "", group.themes.map { $0.look(scheme).tokens["accent"] }) {
                            DmThemeGrid {
                                ForEach(group.themes) { theme in
                                    let id = "art:\(theme.id)"
                                    DmThemeChoice(name: theme.name, look: theme.look(scheme), on: id == shell.themeId) { shell.themeId = id }
                                }
                            }
                        }
                    }
                    ForEach(shell.themePresets, id: \.name) { group in
                        section(group.name, group.note, group.themes) { entry in
                            ThemeRow(entry: entry, active: entry.id == (shell.themeId ?? "preset:gryt")) { shell.themeId = entry.id == "preset:gryt" ? nil : entry.id }
                        }
                    }
                    if !shell.yourThemes.isEmpty {
                        section(tr(Themes.yours), tr("Imported from a link."), shell.yourThemes) { entry in
                            ThemeRow(entry: entry, active: entry.id == shell.themeId, copy: { entry.link.map(shell.copyThemeLink) }, delete: { deleting = entry }) { shell.themeId = entry.id }
                        }
                    }
                    HStack(spacing: 12) {
                        GrytButton(title: tr("Import a theme"), size: .small, icon: .uploadSimpleFill) { shell.importingTheme = true }
                        Link(destination: Themes.generator) {
                            Text(tr("Make one")).font(Theme.font(13, 600)).foregroundStyle(Theme.accent).underline()
                        }
                    }
                    GrytButton(title: tr("Edit colours"), tone: .neutral, size: .small, icon: .paletteFill) { shell.youPath.append(.themeEditor) }
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .onAppear { shell.loadThemePresets() }
        .sheet(isPresented: Bindable(shell).importingTheme, onDismiss: { shell.themeReading = nil }) { ThemeImport() }
        .alert(trf("Delete {name}?", ["name": deleting?.name ?? ""]), isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), presenting: deleting) { entry in
            Button(tr("Delete"), role: .destructive) { shell.deleteTheme(entry.id) }
            Button(tr("Cancel"), role: .cancel) {}
        } message: { _ in Text(tr("It's only on this phone. Import it again from the link it came from, if you kept it.")) }
        .onChange(of: shell.themePresets, initial: true) { if open.isEmpty, let collection { open = [collection] } }
        .onChange(of: shell.dmThemes) { if open.isEmpty, let collection { open = [collection] } }
    }

    // The chat themes with a picture. The ones that are only colours are in the lists below already.
    private var painted: [DmThemeSection] { shell.dmThemes.filter { $0.themes.allSatisfy(\.light.art) } }

    private var collection: String? {
        if let id = Palette.shared.chat?.id { return painted.first { $0.themes.contains { $0.id == id } }?.title }
        if shell.yourThemes.contains(where: { $0.id == shell.themeId }) { return tr(Themes.yours) }
        return shell.themePresets.first { $0.themes.contains { $0.id == (shell.themeId ?? "preset:gryt") } }?.name
    }

    private func section(_ name: String, _ note: String, _ themes: [ThemeCollection.Entry], row: @escaping (ThemeCollection.Entry) -> ThemeRow) -> some View {
        section(name, note, themes.map(\.accent)) { ForEach(themes, id: \.id) { row($0) } }
    }

    private func section(_ name: String, _ note: String, _ accents: [String?], @ViewBuilder _ themes: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Button { toggle(name) } label: { CollectionLabel(name: name, note: note, accents: accents, open: open.contains(name)) }
                .buttonStyle(PressScale())
            if open.contains(name) { themes() }
        }
    }

    private func toggle(_ name: String) {
        if open.contains(name) { open.remove(name) } else { open.insert(name) }
    }
}

private struct CollectionLabel: View {
    let name: String
    let note: String
    let accents: [String?]
    let open: Bool

    var body: some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 1) {
                Text(name).font(Theme.font(15, 600)).foregroundStyle(Theme.text)
                Text(note).font(Theme.font(12)).foregroundStyle(Theme.muted).multilineTextAlignment(.leading).lineLimit(open ? nil : 1)
            }
            Spacer(minLength: 0)
            HStack(spacing: 4) {
                ForEach(Array(accents.prefix(4).enumerated()), id: \.offset) { _, accent in
                    Circle().fill(Color(uiColor: accent.flatMap(UIColor.init(hex:)) ?? .gray)).frame(width: 10, height: 10)
                        .overlay(Circle().strokeBorder(Theme.border))
                }
            }
            Text("\(accents.count)").font(Theme.font(12)).foregroundStyle(Theme.muted)
            IconView(.caretDownBold, size: 12, color: Theme.muted).rotationEffect(.degrees(open ? 180 : 0))
        }
        .padding(.vertical, 10)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityValue(open ? tr("Open") : tr("Closed"))
    }
}

private enum Themes {
    static let yours = msg("Yours")
    static let generator = URL(string: "https://ui.gryt.chat/theme/generator")!
}

private struct ThemeRow: View {
    let entry: ThemeCollection.Entry
    let active: Bool
    var copy: (() -> Void)?
    var delete: (() -> Void)?
    let pick: () -> Void

    var body: some View {
        HStack(spacing: 4) {
            pickButton
            if let copy { RowAction(icon: .linkFill, label: trf("Copy a link to {name}", ["name": entry.name]), action: copy) }
            if let delete { RowAction(icon: .trashSimpleFill, label: trf("Delete {name}", ["name": entry.name]), action: delete) }
        }
        .padding(.trailing, copy == nil && delete == nil ? 0 : 8)
        .background(active ? Theme.surfaceRaised : .clear, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(active ? Theme.accent : Theme.border))
    }

    private var pickButton: some View {
        Button(action: pick) {
            HStack(spacing: 12) {
                Circle().fill(Color(uiColor: entry.accent.flatMap(UIColor.init(hex:)) ?? .gray)).frame(width: 28, height: 28)
                    .overlay(Circle().strokeBorder(Theme.border))
                VStack(alignment: .leading, spacing: 1) {
                    Text(entry.name).font(Theme.font(15, active ? 600 : 500)).foregroundStyle(Theme.text)
                    Text(entry.source.map { "\(entry.note) · \($0)" } ?? entry.note).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
                if active { IconView(.checkCircleFill, size: 20, color: Theme.accent) } else { Color.clear.frame(width: 20, height: 20) }
            }
            .padding(.horizontal, 12).padding(.vertical, 10)
            .contentShape(Rectangle())
        }
        .buttonStyle(PressScale())
        .accessibilityLabel("\(entry.name). \(entry.note)")
        .accessibilityAddTraits(active ? [.isButton, .isSelected] : .isButton)
    }
}

private struct RowAction: View {
    let icon: Icon
    let label: String
    let action: () -> Void

    var body: some View {
        Button(action: action) { IconView(icon, size: 18, color: Theme.muted).frame(width: 36, height: 36) }
            .buttonStyle(PressScale())
            .accessibilityLabel(label)
    }
}

private struct ThemeImport: View {
    @Environment(Shell.self) private var shell
    @State private var input = ""
    @State private var name = ""
    @FocusState private var focused: Bool

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text(tr("Import a theme")).font(Theme.font(21, 700)).foregroundStyle(Theme.text)
                Text(tr("Paste a link from the theme generator, or the JSON it exports.")).font(Theme.font(14)).foregroundStyle(Theme.muted)
                TextField("", text: $input, prompt: Text(verbatim: "https://ui.gryt.chat/theme/generator?accent=…").foregroundStyle(Theme.muted), axis: .vertical)
                    .lineLimit(3...6)
                    .font(Theme.font(14))
                    .foregroundStyle(Theme.text)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .focused($focused)
                    .padding(12)
                    .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(focused ? Theme.accent : Theme.border))
                    .accessibilityLabel(tr("Theme link or JSON"))
                    .onChange(of: input) { shell.themeReading = nil }
                GrytButton(title: tr("Read it"), tone: .neutral, size: .small) { shell.readTheme(input) }
                if let error = shell.themeReading?.error {
                    Text(error).font(Theme.font(13)).foregroundStyle(Theme.danger)
                }
                if let reading = shell.themeReading, reading.error == nil {
                    HStack(spacing: 4) {
                        ForEach(Array(reading.swatches.enumerated()), id: \.offset) { _, hex in
                            Color(uiColor: hex.flatMap(UIColor.init(hex:)) ?? .gray).frame(height: 28)
                        }
                    }
                    .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
                    .accessibilityHidden(true)
                    Text(tr("Name")).font(Theme.font(13, 600)).foregroundStyle(Theme.muted)
                    TextField("", text: $name, prompt: Text(tr("Imported theme")).foregroundStyle(Theme.muted))
                        .font(Theme.font(14))
                        .foregroundStyle(Theme.text)
                        .padding(.horizontal, 12)
                        .frame(minHeight: 40)
                        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                        .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                        .accessibilityLabel(tr("Name"))
                    GrytButton(title: tr("Save and use it"), size: .large, wide: true) { shell.saveTheme(input, name: name) }
                }
                GrytButton(title: tr("Cancel"), tone: .ghost, size: .small) { shell.importingTheme = false }
            }
            .padding(20).padding(.top, 8)
        }
        .sheetLook([.medium, .large])
        .onChange(of: shell.themeReading) { if let n = shell.themeReading?.name { name = n } }
    }
}
