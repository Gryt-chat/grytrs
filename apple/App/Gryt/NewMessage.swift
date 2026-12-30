import Gryt
import SwiftUI

struct PageHeader: View {
    let title: String
    let back: () -> Void

    var body: some View {
        ZStack {
            Text(title).font(Theme.font(18, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
            HStack {
                Button(action: back) {
                    IconView(.caretLeftBold, size: 20).frame(width: 44, height: 44).glass(in: Circle())
                }
                .buttonStyle(PressScale()).accessibilityLabel(tr("Back"))
                Spacer()
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 6)
    }
}

struct NewMessageScreen: View {
    @Environment(Shell.self) private var shell
    @State private var query = ""
    @State private var group = false
    @State private var settled = false
    @FocusState private var typing: Bool

    var body: some View {
        ZStack {
            picking.background(Theme.bg.ignoresSafeArea()).swipeBack(enabled: !group) { shell.newMessageOpen = false }.accessibilityHidden(group)
            if group { NewGroupScreen { group = false }.background(Theme.bg.ignoresSafeArea()).swipeBack { group = false }.transition(.move(edge: .trailing)) }
        }
        .animation(.easeOut(duration: 0.25), value: group)
        .task {
            shell.askReachable()
            try? await Task.sleep(for: .seconds(3))
            settled = true
        }
    }

    private var picking: some View {
        let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
        let all = answered ? shell.people : []
        let people = all.filter { needle.isEmpty || $0.name.lowercased().contains(needle) || shell.serverName($0.host).lowercased().contains(needle) }
        return VStack(alignment: .leading, spacing: 0) {
            PageHeader(title: tr("New message")) { shell.newMessageOpen = false }
            HStack(spacing: 8) {
                Text(tr("To:")).foregroundStyle(Theme.muted)
                TextField("", text: $query, prompt: Text(tr("Search")).foregroundStyle(Theme.muted)).foregroundStyle(Theme.text).autocorrectionDisabled().focused($typing).accessibilityLabel(tr("To"))
            }
            .font(Theme.font(17)).padding(.horizontal, 16).frame(height: 52)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if needle.isEmpty {
                        Button { group = true } label: {
                            HStack(spacing: 14) {
                                IconView(.usersThreeFill, size: 24).frame(width: 46, height: 46).background(Theme.text.opacity(0.07), in: Circle())
                                Text(tr("Group chat")).font(Theme.font(16, 600)).foregroundStyle(Theme.text)
                                Spacer()
                                IconView(.caretRightBold, size: 16, color: Theme.muted)
                            }
                            .padding(.horizontal, 16).padding(.vertical, 9).contentShape(Rectangle())
                        }
                        .buttonStyle(RowPress())
                        if !people.isEmpty { ListTitle(title: tr("Suggested")) }
                    }
                    if people.isEmpty {
                        Text(empty(all.isEmpty)).font(Theme.font(14)).foregroundStyle(Theme.muted).padding(16)
                    }
                    ForEach(people, id: \.key) { p in
                        PersonRow(person: p) {
                            shell.newMessageOpen = false
                            p.connection.startDm(with: p.id)
                        }
                    }
                }
                .padding(.bottom, 24)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .onAppear { typing = true }
    }

    private var answered: Bool {
        settled || shell.connections.values.filter { $0.status == .ready }.allSatisfy { $0.reachable != nil }
    }

    private func empty(_ nobody: Bool) -> String {
        if !answered { return tr("Finding people…") }
        if !nobody { return trf("Nobody matches “{query}”.", ["query": query]) }
        let others = shell.connections.values.contains { c in c.members.contains { $0.id != c.me } }
        return others ? tr("Nobody on your servers takes messages from you yet. Add them as a friend first.") : tr("There’s nobody else on your servers yet.")
    }
}

// A group lives on one server, so the first pick leaves only the people on that one.
private struct NewGroupScreen: View {
    @Environment(Shell.self) private var shell
    let back: () -> Void
    @State private var name = ""
    @State private var query = ""
    @State private var picked: [PersonPick] = []
    @State private var before: Set<String>?

    var body: some View {
        let needle = query.trimmingCharacters(in: .whitespaces).lowercased()
        let people = shell.people.filter { (picked.isEmpty || $0.host == picked[0].host) && (needle.isEmpty || $0.name.lowercased().contains(needle)) }
        VStack(alignment: .leading, spacing: 0) {
            PageHeader(title: tr("New group chat"), back: back)
            TextField("", text: $name, prompt: Text(tr("Group name (optional)")).foregroundStyle(Theme.muted))
                .font(Theme.font(17)).foregroundStyle(Theme.text).padding(.horizontal, 18).frame(height: 56)
                .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Theme.border))
                .padding(.horizontal, 16).padding(.vertical, 12).accessibilityLabel(tr("Group name"))
            SearchPill(text: $query, label: tr("Search")).padding(.horizontal, 16).padding(.bottom, 8)
            if !picked.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(alignment: .top, spacing: 18) { ForEach(picked, id: \.key) { chosen($0) } }.padding(.horizontal, 16).padding(.vertical, 8)
                }
                .transition(.opacity)
            }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if people.isEmpty {
                        Text(needle.isEmpty ? tr("There’s nobody to add yet.") : trf("Nobody matches “{query}”.", ["query": query])).font(Theme.font(14)).foregroundStyle(Theme.muted).padding(16)
                    } else if needle.isEmpty { ListTitle(title: tr("Suggested")) }
                    ForEach(people, id: \.key) { p in
                        let on = picked.contains { $0.key == p.key }
                        PersonRow(person: p, picked: on) { if on { drop(p) } else { picked.append(p) } }
                    }
                }
                .padding(.bottom, 24)
            }
            .scrollDismissesKeyboard(.interactively)
            if !picked.isEmpty {
                GrytButton(title: before == nil ? tr("Create chat") : tr("Creating…"), size: .large, wide: true) { create() }
                    .padding(.horizontal, 16).padding(.vertical, 10)
            }
        }
        .animation(.easeOut(duration: 0.2), value: picked.isEmpty)
        .onChange(of: picked.first?.connection.conversations) { _, list in
            guard let before, let list, let c = picked.first?.connection else { return }
            let wanted = Set(picked.map(\.id))
            guard let made = list.first(where: { $0.kind == "group" && !before.contains($0.id) && Set($0.members.map(\.id)) == wanted }) else { return }
            self.before = nil
            let title = name.trimmingCharacters(in: .whitespaces)
            if !title.isEmpty { c.renameGroup(made.id, title) }
            shell.newMessageOpen = false
            shell.openDm = DmTarget(host: c.server.host, id: made.id)
        }
        .task(id: before) {
            guard before != nil else { return }
            try? await Task.sleep(for: .seconds(10))
            guard !Task.isCancelled, before != nil else { return }
            before = nil
            shell.show(tr("The server didn’t answer"), tr("Try again in a moment."))
        }
    }

    private func drop(_ p: PersonPick) { if before == nil { picked.removeAll { $0.key == p.key } } }

    private func chosen(_ p: PersonPick) -> some View {
        Button { drop(p) } label: {
            VStack(spacing: 6) {
                Avatar(size: 68, picture: p.connection.picture(of: p.id)).overlay(alignment: .topTrailing) {
                    IconView(.xBold, size: 12, color: Theme.bg).frame(width: 22, height: 22).background(Theme.text, in: Circle()).padding(2).background(Theme.bg, in: Circle()).offset(x: 4, y: -4)
                }
                EmojiText(p.name, size: 13).font(Theme.font(13)).foregroundStyle(Theme.text).lineLimit(1).frame(maxWidth: 76)
            }
        }
        .buttonStyle(PressScale()).accessibilityLabel(trf("Remove {name}", ["name": p.name]))
    }

    private func create() {
        guard before == nil, let c = picked.first?.connection else { return }
        guard picked.count >= 2 else { return shell.show(tr("Pick one more"), tr("With only two of you, it’s a direct message.")) }
        before = Set(c.conversations.map(\.id))
        c.createGroup(picked.map(\.id))
    }
}
