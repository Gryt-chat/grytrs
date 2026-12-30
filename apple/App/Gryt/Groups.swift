import Gryt
import SwiftUI

private struct SheetHeader: View {
    @Environment(Shell.self) private var shell
    let title: String
    var close: (() -> Void)?

    var body: some View {
        HStack {
            Text(title).font(Theme.font(21, 700)).foregroundStyle(Theme.text)
            Spacer()
            Button { if let close { close() } else { shell.newMessageOpen = false } } label: {
                IconView(.xBold, size: 18, color: Theme.muted).frame(width: 34, height: 34)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(tr("Close"))
        }
    }
}

private struct NameField: View {
    @Binding var name: String
    let placeholder: String

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(tr("Name")).font(Theme.font(14, 700)).foregroundStyle(Theme.text)
            TextField("", text: $name, prompt: Text(placeholder).foregroundStyle(Theme.muted))
                .font(Theme.font(15)).foregroundStyle(Theme.text)
                .padding(.horizontal, 12).frame(minHeight: 40)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                .accessibilityLabel(tr("Name"))
        }
    }
}

struct GroupSettingsSheet: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let group: Conversation
    @State private var name = ""
    @State private var leaving = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            SheetHeader(title: tr("Group settings")) { done() }
            Text(tr("Anybody here can rename it or add people. Nobody can remove anybody else.")).font(Theme.font(14)).foregroundStyle(Theme.muted)
            NameField(name: $name, placeholder: group.title)
            Text(tr("Add people")).font(Theme.font(14, 700)).foregroundStyle(Theme.text)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(connection.members.filter { $0.id != connection.me }.sorted { $0.name.lowercased() < $1.name.lowercased() }, id: \.id) { member in
                        let inside = group.members.contains { $0.id == member.id }
                        Button { if !inside { connection.addToGroup(group.id, member.id) } } label: {
                            HStack(spacing: 12) {
                                Avatar(size: 24, picture: member.picture.flatMap(URL.init(string:)))
                                EmojiText(member.name, size: 15).font(Theme.font(15)).foregroundStyle(Theme.text).lineLimit(1)
                                Spacer(minLength: 0)
                                if inside { Text(tr("Already in")).font(Theme.font(12)).foregroundStyle(Theme.muted) }
                            }
                            .padding(8)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(RowPress())
                        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
                        .accessibilityLabel(inside ? trf("{name}, already in", ["name": member.name]) : trf("Add {name}", ["name": member.name]))
                    }
                }
            }
            HStack(spacing: 8) {
                GrytButton(title: tr("Leave group"), tone: .ghost) { leaving = true }
                Spacer()
                GrytButton(title: tr("Done")) { done() }
            }
        }
        .padding(20).padding(.top, 8)
        .sheetLook([.fraction(0.72), .large])
        .onAppear { name = group.name ?? "" }
        .onDisappear(perform: rename)
        .alert(trf("Leave {title}?", ["title": group.title]), isPresented: $leaving) {
            Button(tr("Leave group"), role: .destructive) {
                name = group.name ?? ""
                connection.leaveGroup(group.id)
                shell.groupSettings = nil
                shell.openDm = nil
            }
            Button(tr("Cancel"), role: .cancel) {}
        }
    }

    private func done() { shell.groupSettings = nil }

    private func rename() {
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        if trimmed != (group.name ?? "") { connection.renameGroup(group.id, trimmed.isEmpty ? nil : trimmed) }
    }
}
