import Gryt
import SwiftUI

struct ThemeScreen: View {
    @Environment(Shell.self) private var shell
    @State private var open: Set<String> = []

    var body: some View {
        VStack(spacing: 0) {
            YouHeader(title: "Theme")
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text("Every palette Gryt ships. Pick one to use it right away.")
                        .font(Theme.font(15)).foregroundStyle(Theme.muted).lineSpacing(4)
                    ForEach(shell.themePresets, id: \.name) { group in
                        VStack(alignment: .leading, spacing: 4) {
                            Button { toggle(group.name) } label: { CollectionLabel(group: group, open: open.contains(group.name)) }
                                .buttonStyle(PressScale())
                            if open.contains(group.name) {
                                ForEach(group.themes, id: \.id) { entry in
                                    ThemeRow(entry: entry, active: entry.id == (shell.themeId ?? "preset:gryt")) { shell.themeId = entry.id == "preset:gryt" ? nil : entry.id }
                                }
                            }
                        }
                    }
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .onAppear { shell.loadThemePresets() }
        .onChange(of: shell.themePresets, initial: true) { if open.isEmpty, let collection { open = [collection] } }
    }

    private var collection: String? { shell.themePresets.first { $0.themes.contains { $0.id == (shell.themeId ?? "preset:gryt") } }?.name }

    private func toggle(_ name: String) {
        if open.contains(name) { open.remove(name) } else { open.insert(name) }
    }
}

private struct CollectionLabel: View {
    let group: ThemeCollection
    let open: Bool

    var body: some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 1) {
                Text(group.name).font(Theme.font(15, 600)).foregroundStyle(Theme.text)
                Text(group.note).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1)
            }
            Spacer(minLength: 0)
            HStack(spacing: 4) {
                ForEach(Array(group.themes.prefix(4).enumerated()), id: \.offset) { _, entry in
                    Circle().fill(Color(uiColor: entry.accent.flatMap(UIColor.init(hex:)) ?? .gray)).frame(width: 10, height: 10)
                        .overlay(Circle().strokeBorder(Theme.border))
                }
            }
            Text("\(group.themes.count)").font(Theme.font(12)).foregroundStyle(Theme.muted)
            IconView(.caretDownBold, size: 12, color: Theme.muted).rotationEffect(.degrees(open ? 180 : 0))
        }
        .padding(.vertical, 10)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityValue(open ? "Open" : "Closed")
    }
}

private struct ThemeRow: View {
    let entry: ThemeCollection.Entry
    let active: Bool
    let pick: () -> Void

    var body: some View {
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
            .background(active ? Theme.surfaceRaised : .clear, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(active ? Theme.accent : Theme.border))
            .contentShape(Rectangle())
        }
        .buttonStyle(PressScale())
        .accessibilityLabel("\(entry.name). \(entry.note)")
        .accessibilityAddTraits(active ? [.isButton, .isSelected] : .isButton)
    }
}
