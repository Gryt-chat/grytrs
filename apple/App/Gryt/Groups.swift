import Gryt
import SwiftUI

struct NewGroupForm: View {
    @Environment(Shell.self) private var shell
    let back: () -> Void
    @State private var query = ""
    @State private var picked: [String] = []
    @State private var before: Set<String>?
    @State private var made: String?
    @State private var name = ""
    @State private var problem: String?

    var body: some View {
        if let connection = shell.connection {
            if let made, let group = connection.conversations.first(where: { $0.id == made }) {
                naming(connection, group)
            } else {
                picking(connection)
            }
        }
    }

    private func picking(_ c: ServerConnection) -> some View {
        let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
        let people = c.members.filter { c.me != nil && $0.id != c.me && c.reachable?.contains($0.id) != false }
            .sorted { $0.name.lowercased() < $1.name.lowercased() }
            .filter { needle.isEmpty || $0.name.lowercased().contains(needle) }
        return VStack(alignment: .leading, spacing: 12) {
            SheetHeader(title: "New group")
            Text("Pick two or more people.").font(Theme.font(14)).foregroundStyle(Theme.muted)
            SearchField(text: $query, label: "Search people")
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if people.isEmpty { Text("There’s nobody else on this server yet.").font(Theme.font(13)).foregroundStyle(Theme.muted).padding(.vertical, 8) }
                    ForEach(people, id: \.id) { member in
                        let on = picked.contains(member.id)
                        Button { if on { picked.removeAll { $0 == member.id } } else { picked.append(member.id) } } label: {
                            HStack(spacing: 12) {
                                Avatar(size: 24, picture: member.picture.flatMap(URL.init(string:)))
                                Text(member.name).font(Theme.font(15)).foregroundStyle(Theme.text).lineLimit(1)
                                Spacer(minLength: 0)
                                Circle().strokeBorder(on ? Theme.accent : Theme.border, lineWidth: 2)
                                    .background(Circle().fill(on ? Theme.accent : .clear).padding(5))
                                    .frame(width: 20, height: 20)
                            }
                            .padding(8)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(RowPress())
                        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
                        .accessibilityLabel(member.name)
                        .accessibilityAddTraits(on ? [.isSelected, .isButton] : .isButton)
                    }
                }
            }
            .frame(maxHeight: 300)
            if picked.count == 1 {
                Text("Pick one more. With only two of you, it’s a direct message.").font(Theme.font(12)).foregroundStyle(Theme.muted)
            }
            if let problem { Text(problem).font(Theme.font(13)).foregroundStyle(Theme.danger) }
            HStack(spacing: 8) {
                Spacer()
                GrytButton(title: "Back", tone: .ghost) { back() }
                GrytButton(title: before == nil ? "Create group" : "Creating…") { create(c) }
            }
        }
        .onChange(of: c.conversations) { _, list in
            guard let before else { return }
            let wanted = Set(picked)
            if let group = list.first(where: { $0.kind == "group" && !before.contains($0.id) && Set($0.members.map(\.id)) == wanted }) {
                self.before = nil
                made = group.id
            }
        }
        .task(id: before) {
            guard before != nil else { return }
            try? await Task.sleep(for: .seconds(10))
            if before != nil {
                before = nil
                problem = "The server didn’t answer. Try again in a moment."
            }
        }
    }

    private func create(_ c: ServerConnection) {
        guard before == nil else { return }
        guard picked.count >= 2 else { return shell.show("Pick two or more people.") }
        problem = nil
        before = Set(c.conversations.map(\.id))
        c.createGroup(picked)
    }

    private func naming(_ c: ServerConnection, _ group: Conversation) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            SheetHeader(title: "Name it")
            Text("Optional, and you can change it later in Group settings.").font(Theme.font(14)).foregroundStyle(Theme.muted)
            NameField(name: $name, placeholder: group.title)
            HStack {
                Spacer()
                GrytButton(title: "Done") {
                    let trimmed = name.trimmingCharacters(in: .whitespaces)
                    if !trimmed.isEmpty { c.renameGroup(group.id, trimmed) }
                    shell.newMessageOpen = false
                    shell.openDm = DmTarget(host: c.server.host, id: group.id)
                }
            }
        }
    }
}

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
            .accessibilityLabel("Close")
        }
    }
}

private struct NameField: View {
    @Binding var name: String
    let placeholder: String

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Name").font(Theme.font(14, 700)).foregroundStyle(Theme.text)
            TextField("", text: $name, prompt: Text(placeholder).foregroundStyle(Theme.muted))
                .font(Theme.font(15)).foregroundStyle(Theme.text)
                .padding(.horizontal, 12).frame(minHeight: 40)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                .accessibilityLabel("Name")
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
        ZStack(alignment: .bottom) {
            Theme.scrim.ignoresSafeArea().onTapGesture { done() }.accessibilityLabel("Close")
            VStack(alignment: .leading, spacing: 12) {
                SheetHeader(title: "Group settings") { done() }
                Text("Anybody here can rename it or add people. Nobody can remove anybody else.").font(Theme.font(14)).foregroundStyle(Theme.muted)
                NameField(name: $name, placeholder: group.title)
                Text("Add people").font(Theme.font(14, 700)).foregroundStyle(Theme.text)
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(connection.members.filter { $0.id != connection.me }.sorted { $0.name.lowercased() < $1.name.lowercased() }, id: \.id) { member in
                            let inside = group.members.contains { $0.id == member.id }
                            Button { if !inside { connection.addToGroup(group.id, member.id) } } label: {
                                HStack(spacing: 12) {
                                    Avatar(size: 24, picture: member.picture.flatMap(URL.init(string:)))
                                    Text(member.name).font(Theme.font(15)).foregroundStyle(Theme.text).lineLimit(1)
                                    Spacer(minLength: 0)
                                    if inside { Text("Already in").font(Theme.font(12)).foregroundStyle(Theme.muted) }
                                }
                                .padding(8)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(RowPress())
                            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
                            .accessibilityLabel(inside ? "\(member.name), already in" : "Add \(member.name)")
                        }
                    }
                }
                .frame(maxHeight: 240)
                HStack(spacing: 8) {
                    GrytButton(title: "Leave group", tone: .ghost) { leaving = true }
                    Spacer()
                    GrytButton(title: "Done") { done() }
                }
            }
            .padding(20)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 26))
            .overlay(RoundedRectangle(cornerRadius: 26).strokeBorder(Theme.border))
            .padding(.horizontal, 14)
            .padding(.bottom, 14)
        }
        .transition(.opacity)
        .onAppear { name = group.name ?? "" }
        .confirmationDialog("Leave \(group.title)?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Leave group", role: .destructive) {
                connection.leaveGroup(group.id)
                shell.groupSettings = nil
                shell.openDm = nil
            }
            Button("Cancel", role: .cancel) {}
        }
    }

    private func done() {
        let trimmed = name.trimmingCharacters(in: .whitespaces)
        if trimmed != (group.name ?? "") { connection.renameGroup(group.id, trimmed.isEmpty ? nil : trimmed) }
        shell.groupSettings = nil
    }
}
