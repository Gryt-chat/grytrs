import Gryt
import SwiftUI

private let levelLabel = ["all": msg("Everything"), "mentions": msg("Only mentions"), "none": msg("Muted")]

// Tapping a conversation's header: who it's with, what's pinned and the pictures shared in it.
struct DmInfoSheet: View {
    @Environment(Shell.self) private var shell
    @Environment(\.colorScheme) private var scheme
    let server: JoinedServer
    let connection: ServerConnection
    let conversation: Conversation
    @Binding var open: Bool
    let pick: (String) -> Void
    @State private var leaving = false
    @State private var choosing = false
    @State private var importing = false
    @State private var comparing = false
    @State private var person: Member?

    private var group: Bool { conversation.kind == "group" }

    var body: some View {
        Color.clear.allowsHitTesting(false)
            .sheet(isPresented: $open) { sheet }
            .background { Color.clear.sheet(isPresented: $importing, onDismiss: { connection.discordStop() }) {
                DiscordImportSheet(connection: connection, conversationId: conversation.id, peerName: conversation.other?.nickname ?? conversation.title, open: $importing)
            } }
    }

    private var sheet: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) { content }
                .padding(.horizontal, 16).padding(.top, 28).padding(.bottom, 40)
        }
        .sheetLook([.fraction(0.82), .large])
        .task {
            guard !group else { return }
            connection.ask(.dmPictures(conversationId: conversation.id))
            if let id = conversation.other?.id { connection.ask(.dmCodes(peer: id)) }
        }
        .modifier(CompareCodes(connection: connection, conversation: conversation, open: $comparing) { open = false })
        .modifier(MemberMenu(held: $person, on: connection))
        .alert(trf("Leave {title}?", ["title": conversation.title]), isPresented: $leaving) {
            Button(tr("Leave group"), role: .destructive) {
                connection.leaveGroup(conversation.id)
                open = false
                shell.openDm = nil
            }
            Button(tr("Cancel"), role: .cancel) {}
        }
    }

    private func option(_ icon: Icon, _ label: String, _ run: @escaping () -> Void) -> some View {
        Button(action: run) {
            HStack(spacing: 10) {
                IconView(icon, size: 18, color: Theme.muted)
                Text(label).font(Theme.font(15)).foregroundStyle(Theme.text)
                Spacer(minLength: 0)
            }
            .padding(.vertical, 8).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder private var content: some View {
        let other = conversation.other
        if !group, let member = connection.members.first(where: { $0.id == other?.id }) {
            MemberCard(member: member, connection: connection, width: UIScreen.main.bounds.width - 32, buttons: [(tr("More"), { person = member })])
                .contentShape(Rectangle()).onTapGesture { person = member }
        } else {
            VStack(spacing: 8) {
                Avatar(size: 72, picture: group ? nil : connection.picture(of: other?.id))
                EmojiText(conversation.title, size: 20).font(Theme.font(20, 700)).foregroundStyle(Theme.text).multilineTextAlignment(.center)
                if group {
                    Text(tr("Anybody here can rename it or add people.")).font(Theme.font(13)).foregroundStyle(Theme.muted)
                    GrytButton(title: tr("Edit group"), tone: .neutral, size: .small) { editGroup() }
                }
            }
            .frame(maxWidth: .infinity).padding(.top, 8)
        }

        if !group {
            if let other, connection.members.contains(where: { $0.id == other.id }) {
                ForEach(connection.friendSteps(other.id)) { option($0.icon, $0.label, $0.run) }
            }
            option(.archiveFill, tr("Import from Discord"), startImport)
            let compared = connection.dmCodes[conversation.other?.id ?? ""]?.comparedAt != nil
            Button { comparing = true } label: {
                HStack(spacing: 10) {
                    IconView(.shieldCheckFill, size: 18, color: Theme.muted)
                    Text(tr("Compare codes")).font(Theme.font(15)).foregroundStyle(Theme.text)
                    Spacer(minLength: 0)
                    if compared { Text(tr("Compared")).font(Theme.font(14)).foregroundStyle(Theme.muted) }
                }
                .padding(.vertical, 8).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }

        let level = shell.notify?.level(server.host, conversation.id) ?? "all"
        Button { choosing = true } label: {
            HStack(spacing: 10) {
                IconView(level == "none" ? .bellSlashFill : .bellFill, size: 18, color: Theme.muted)
                Text(tr("Notifications")).font(Theme.font(15)).foregroundStyle(Theme.text)
                Spacer(minLength: 0)
                Text(tr(levelLabel[level] ?? "Everything")).font(Theme.font(14)).foregroundStyle(Theme.muted)
            }
            .padding(.vertical, 8).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(trf("Notifications, {level}", ["level": tr(levelLabel[level] ?? "Everything")]))
        .confirmationDialog(tr("Notifications"), isPresented: $choosing, titleVisibility: .visible) {
            ForEach(group ? ["all", "mentions", "none"] : ["all", "none"], id: \.self) { value in
                Button(value == level ? "\(choice(value)) ✓" : choice(value)) {
                    shell.setNotify(.notifyConversation(host: server.host, id: conversation.id, level: value == "all" ? nil : value))
                }
            }
            Button(tr("Cancel"), role: .cancel) {}
        }

        if conversation.themes {
            Button {
                open = false
                shell.openDmThemes(DmTarget(host: server.host, id: conversation.id), conversation.theme)
            } label: {
                HStack(spacing: 10) {
                    IconView(.paletteFill, size: 18, color: Theme.muted)
                    Text(tr("Theme")).font(Theme.font(15)).foregroundStyle(Theme.text)
                    Spacer(minLength: 0)
                    DmThemeSwatch(look: conversation.theme?.look(scheme))
                    Text(conversation.theme?.name ?? tr("Default")).font(Theme.font(14)).foregroundStyle(Theme.muted)
                }
                .padding(.vertical, 8).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(trf("Theme, {name}", ["name": conversation.theme?.name ?? tr("Default")]))
        }

        if let by = askedBy {
            VStack(alignment: .leading, spacing: 8) {
                Text(trf("{name} is bringing your Discord chat over", ["name": by])).font(Theme.font(15.5, 700)).foregroundStyle(Theme.text)
                Text(tr("Your half is in your own Discord data. Add your messages from here. Your files need the desktop app."))
                    .font(Theme.font(14)).lineSpacing(4).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                GrytButton(title: tr("Add my side"), size: .small, action: startImport)
            }
            .padding(14).frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 18))
        }

        if group {
            VStack(alignment: .leading, spacing: 8) {
                section(tr("Members"), trn(conversation.members.count + 1, "{count} with you", "{count} with you"))
                ForEach(conversation.members, id: \.id) { person in
                    let status = connection.members.first { $0.id == person.id }?.presence
                    HStack(spacing: 10) {
                        Avatar(size: 32, picture: connection.picture(of: person.id))
                        Text(person.nickname ?? tr("Someone")).font(Theme.font(15, 600)).foregroundStyle(Theme.text).lineLimit(1)
                        Spacer(minLength: 0)
                        if let label = status.flatMap({ presenceLabel[$0] }) { Text(tr(label)).font(Theme.font(13)).foregroundStyle(presenceColor(status)) }
                    }
                    .padding(.vertical, 4)
                    .accessibilityElement(children: .combine)
                }
                Button(action: editGroup) {
                    HStack(spacing: 8) {
                        IconView(.plusBold, size: 16, color: Theme.accentText)
                        Text(tr("Add someone")).font(Theme.font(15, 600)).foregroundStyle(Theme.accentText)
                    }
                    .padding(.vertical, 6)
                }
                .buttonStyle(.plain)
            }
        }

        if let pins = connection.pins[conversation.id], !pins.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                section(tr("Pinned"), "\(pins.count)")
                ForEach(pins.prefix(3), id: \.messageId) { m in
                    Button {
                        open = false
                        pick(m.messageId)
                    } label: {
                        EmojiText(m.text.isEmpty ? (m.sealed != nil ? tr("Encrypted message") : m.files?.isEmpty == false ? tr("Attachment") : "") : m.text, size: 14)
                            .font(Theme.font(14)).foregroundStyle(Theme.text).lineLimit(2)
                            .frame(maxWidth: .infinity, alignment: .leading).padding(12)
                            .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                    }
                    .buttonStyle(.plain)
                }
            }
        }

        let pictures = shared
        VStack(alignment: .leading, spacing: 8) {
            section(tr("Shared files"), pictures.isEmpty ? nil : "\(pictures.count)")
            if pictures.isEmpty {
                Text(tr("Nothing shared yet.")).font(Theme.font(13)).foregroundStyle(Theme.muted)
            } else {
                let side = (UIScreen.main.bounds.width - 32 - 12) / 3
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(side), spacing: 6), count: 3), alignment: .leading, spacing: 6) {
                    ForEach(pictures.prefix(9)) { Picture(file: $0, size: CGSize(width: side, height: side)) {} }
                }
            }
        }

        if group {
            Button { leaving = true } label: {
                HStack(spacing: 8) {
                    IconView(.doorOpenFill, size: 16, color: Theme.danger)
                    Text(tr("Leave group")).font(Theme.font(15, 600)).foregroundStyle(Theme.danger)
                }
                .padding(.vertical, 8)
            }
            .buttonStyle(.plain)
        }
    }

    private var shared: [MessageFile] {
        let files = group ? (connection.messages[conversation.id] ?? []).flatMap { $0.files ?? [] } : connection.dmPictures[conversation.id] ?? []
        return (connection.opened(files) ?? []).reversed().filter { $0.state == "image" }
    }

    private var askedBy: String? {
        let by = connection.dmImporters[conversation.id] ?? []
        guard let me = connection.me, !group, !by.contains(me), by.contains(where: { $0 != me }) else { return nil }
        return conversation.other?.nickname ?? tr("They")
    }

    private func startImport() {
        open = false
        importing = true
    }

    private func choice(_ value: String) -> String { value == "none" ? tr("Nothing") : tr(levelLabel[value] ?? value) }

    private func editGroup() {
        open = false
        shell.groupSettings = DmTarget(host: server.host, id: conversation.id)
    }

    private func section(_ title: String, _ count: String?) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(title).font(Theme.font(13, 700)).foregroundStyle(Theme.muted)
            Spacer()
            if let count { Text(count).font(Theme.font(12)).foregroundStyle(Theme.muted) }
        }
        .padding(.horizontal, 2)
    }

}

struct CompareCodes: ViewModifier {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let conversation: Conversation
    @Binding var open: Bool
    var calling: () -> Void = {}

    func body(content: Content) -> some View {
        content.sheet(isPresented: $open) {
            if let id = conversation.other?.id {
                CompareSheet(connection: connection, peer: id, name: conversation.title, close: { open = false }, call: shell.inCall != nil || connection.calling != nil ? nil : {
                    open = false
                    calling()
                    shell.startCall(connection, conversation)
                })
            }
        }
    }
}

private struct CompareSheet: View {
    let connection: ServerConnection
    let peer: String
    let name: String
    let close: () -> Void
    let call: (() -> Void)?
    @State private var different = false

    var body: some View {
        let codes = connection.dmCodes[peer]
        VStack(alignment: .leading, spacing: 14) {
            Text(trf("Compare codes with {name}", ["name": name])).font(Theme.font(20, 700)).foregroundStyle(Theme.text).lineLimit(2).accessibilityAddTraits(.isHeader)
            if let code = codes?.code {
                hint(trf("Read these numbers to each other on a call, show them with a screen share, or compare in person. If {name} sees the same ones, nobody is in between.", ["name": name]))
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 4), count: 4), spacing: 10) {
                    ForEach(Array(code.split(separator: " ").enumerated()), id: \.offset) { _, group in
                        Text(verbatim: String(group)).font(.system(size: 18, design: .monospaced)).foregroundStyle(Theme.accentText).lineLimit(1).minimumScaleFactor(0.7)
                    }
                }
                .padding(.vertical, 16).padding(.horizontal, 8)
                .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 18))
                .accessibilityElement(children: .combine)
                if let note = codes?.note { hint(note, Theme.dangerText) }
                if different { hint(trf("Don\u{2019}t trust this key. Somebody may be between you and {name}. Check again on another app or in person.", ["name": name]), Theme.dangerText) }
                if let at = codes?.comparedAt {
                    if !different { hint(trf("You compared codes on {date}.", ["date": Date(timeIntervalSince1970: at / 1000).formatted(date: .long, time: .omitted)])) }
                    GrytButton(title: tr("Close"), tone: .neutral, wide: true, action: close)
                } else {
                    GrytButton(title: tr("They match"), wide: true) { connection.ask(.dmCodes(peer: peer, name: name, match: code)) }
                    GrytButton(title: tr("Not the same"), tone: .neutral, wide: true) { different = true }
                }
                if let call { GrytButton(title: trf("Call {name}", ["name": name]), tone: .neutral, wide: true, action: call) }
            } else {
                hint(trf("There\u{2019}s no key from {name} on this device yet, so there\u{2019}s nothing to compare.", ["name": name]))
                GrytButton(title: tr("Close"), tone: .neutral, wide: true, action: close)
            }
        }
        .padding(.horizontal, 16).padding(.top, 28).padding(.bottom, 16)
        .sheetLook()
        .onAppear { connection.ask(.dmCodes(peer: peer)) }
        .onChange(of: codes?.comparedAt) { was, now in if was == nil, now != nil { close() } }
        .onChange(of: codes?.code) { different = false }
    }

    private func hint(_ text: String, _ color: Color = Theme.muted) -> some View {
        Text(text).font(Theme.font(15)).lineSpacing(3).foregroundStyle(color).fixedSize(horizontal: false, vertical: true)
    }
}
