import Gryt
import SwiftUI

private let statusLabel = ["in_voice": "In Voice", "online": "Online", "afk": "AFK", "offline": "Offline"]
private let levelLabel = ["all": "Everything", "mentions": "Only mentions", "none": "Muted"]

// Tapping a conversation's header: who it's with, what's pinned and the pictures shared in it.
struct DmInfoSheet: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    let connection: ServerConnection
    let conversation: Conversation
    @Binding var open: Bool
    let pick: (String) -> Void
    @State private var leaving = false
    @State private var choosing = false
    @State private var importing = false

    private var group: Bool { conversation.kind == "group" }

    var body: some View {
        let insets = (UIApplication.shared.connectedScenes.first as? UIWindowScene)?.keyWindow?.safeAreaInsets ?? .zero
        ZStack(alignment: .bottom) {
            if open {
                Theme.scrim.padding(.bottom, -insets.bottom).ignoresSafeArea().onTapGesture { open = false }.transition(.opacity).accessibilityLabel("Close")
                VStack(spacing: 0) {
                    Capsule().fill(Theme.border).frame(width: 40, height: 5).padding(.vertical, 10)
                        .frame(maxWidth: .infinity).contentShape(Rectangle()).onTapGesture { open = false }
                        .accessibilityLabel("Close").accessibilityAddTraits(.isButton)
                    ScrollView {
                        VStack(alignment: .leading, spacing: 16) { content }
                            .padding(.horizontal, 16).padding(.bottom, 40)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .background(alignment: .top) {
                    UnevenRoundedRectangle(topLeadingRadius: 28, topTrailingRadius: 28).fill(Theme.surface).padding(.bottom, -insets.bottom)
                }
                .padding(.top, max(0, 150 - insets.top))
                .transition(.move(edge: .bottom))
                .gesture(DragGesture().onEnded { if $0.translation.height > 40 { open = false } })
            }
        }
        .animation(.easeOut(duration: 0.26), value: open)
        .sheet(isPresented: $importing, onDismiss: { connection.discordStop() }) {
            DiscordImportSheet(connection: connection, conversationId: conversation.id, peerName: conversation.other?.nickname ?? conversation.title, open: $importing)
        }
        .confirmationDialog("Notifications", isPresented: $choosing, titleVisibility: .visible) {
            let level = shell.notify?.level(server.host, conversation.id) ?? "all"
            ForEach(group ? ["all", "mentions", "none"] : ["all", "none"], id: \.self) { value in
                Button(value == level ? "\(choice(value)) ✓" : choice(value)) {
                    shell.setNotify(.notifyConversation(host: server.host, id: conversation.id, level: value == "all" ? nil : value))
                }
            }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog("Leave \(conversation.title)?", isPresented: $leaving, titleVisibility: .visible) {
            Button("Leave group", role: .destructive) {
                connection.leaveGroup(conversation.id)
                open = false
                shell.openDm = nil
            }
            Button("Cancel", role: .cancel) {}
        }
    }

    @ViewBuilder private var content: some View {
        let other = conversation.other
        if !group, let member = connection.members.first(where: { $0.id == other?.id }) {
            MemberCard(member: member, connection: connection, width: UIScreen.main.bounds.width - 32)
        } else {
            VStack(spacing: 8) {
                Avatar(size: 72, picture: group ? nil : connection.picture(of: other?.id))
                Text(conversation.title).font(Theme.font(20, 700)).foregroundStyle(Theme.text).multilineTextAlignment(.center)
                if group {
                    Text("Anybody here can rename it or add people.").font(Theme.font(13)).foregroundStyle(Theme.muted)
                    GrytButton(title: "Edit group", tone: .neutral, size: .small) { editGroup() }
                }
            }
            .frame(maxWidth: .infinity).padding(.top, 8)
        }

        if !group {
            Button(action: startImport) {
                HStack(spacing: 10) {
                    IconView(.archiveFill, size: 18, color: Theme.muted)
                    Text("Import from Discord").font(Theme.font(15)).foregroundStyle(Theme.text)
                    Spacer(minLength: 0)
                }
                .padding(.vertical, 8).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }

        let level = shell.notify?.level(server.host, conversation.id) ?? "all"
        Button { choosing = true } label: {
            HStack(spacing: 10) {
                IconView(level == "none" ? .bellSlashFill : .bellFill, size: 18, color: Theme.muted)
                Text("Notifications").font(Theme.font(15)).foregroundStyle(Theme.text)
                Spacer(minLength: 0)
                Text(levelLabel[level] ?? "Everything").font(Theme.font(14)).foregroundStyle(Theme.muted)
            }
            .padding(.vertical, 8).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Notifications, \(levelLabel[level] ?? "Everything")")

        if let by = askedBy {
            VStack(alignment: .leading, spacing: 8) {
                Text("\(by) is bringing your Discord chat over").font(Theme.font(15.5, 700)).foregroundStyle(Theme.text)
                Text("Your half is in your own Discord data. Add your messages from here. Your files need the desktop app.")
                    .font(Theme.font(14)).lineSpacing(4).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                GrytButton(title: "Add my side", size: .small, action: startImport)
            }
            .padding(14).frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 18))
        }

        if group {
            VStack(alignment: .leading, spacing: 8) {
                section("Members", "\(conversation.members.count + 1) with you")
                ForEach(conversation.members, id: \.id) { person in
                    let status = connection.members.first { $0.id == person.id }?.presence
                    HStack(spacing: 10) {
                        Avatar(size: 32, picture: connection.picture(of: person.id))
                        Text(person.nickname ?? "Someone").font(Theme.font(15, 600)).foregroundStyle(Theme.text).lineLimit(1)
                        Spacer(minLength: 0)
                        if let label = status.flatMap({ statusLabel[$0] }) { Text(label).font(Theme.font(13)).foregroundStyle(statusColor(status)) }
                    }
                    .padding(.vertical, 4)
                    .accessibilityElement(children: .combine)
                }
                Button(action: editGroup) {
                    HStack(spacing: 8) {
                        IconView(.plusBold, size: 16, color: Theme.accent)
                        Text("Add someone").font(Theme.font(15, 600)).foregroundStyle(Theme.accent)
                    }
                    .padding(.vertical, 6)
                }
                .buttonStyle(.plain)
            }
        }

        if let pins = connection.pins[conversation.id], !pins.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                section("Pinned", "\(pins.count)")
                ForEach(pins.prefix(3), id: \.messageId) { m in
                    Button {
                        open = false
                        pick(m.messageId)
                    } label: {
                        Text(verbatim: m.text.isEmpty ? (m.sealed != nil ? "Encrypted message" : m.files?.isEmpty == false ? "Attachment" : "") : m.text)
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
            section("Shared files", pictures.isEmpty ? nil : "\(pictures.count)")
            if pictures.isEmpty {
                Text("Nothing shared yet.").font(Theme.font(13)).foregroundStyle(Theme.muted)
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
                    Text("Leave group").font(Theme.font(15, 600)).foregroundStyle(Theme.danger)
                }
                .padding(.vertical, 8)
            }
            .buttonStyle(.plain)
        }
    }

    private var shared: [MessageFile] {
        let list = (group ? connection.messages : connection.dms)[conversation.id] ?? []
        return list.reversed().flatMap { connection.opened($0.files) ?? [] }.filter { $0.state == "image" }
    }

    private var askedBy: String? {
        let by = Set((connection.dms[conversation.id] ?? []).filter { $0.importedFrom != nil }.compactMap(\.senderId))
        guard let me = connection.me, !group, !by.contains(me), by.contains(where: { $0 != me }) else { return nil }
        return conversation.other?.nickname ?? "They"
    }

    private func startImport() {
        open = false
        importing = true
    }

    private func choice(_ value: String) -> String { value == "none" ? "Nothing" : levelLabel[value] ?? value }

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

    private func statusColor(_ presence: String?) -> Color {
        switch presence {
        case "in_voice": Theme.accent
        case "afk": Theme.warning
        case "offline": Theme.muted
        default: Theme.success
        }
    }
}
