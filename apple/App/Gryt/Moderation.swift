import Gryt
import SwiftUI

struct Moderating: Equatable {
    enum Kind { case disconnect, kick, ban, report }
    let kind: Kind
    let id: String
    let name: String
}

struct MemberModeration: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let member: Member

    var body: some View {
        if let actions = connection.memberActions, actions.id == member.id {
            ForEach(actions.items, id: \.kind) { item in
                Button(item.label, role: item.danger ? .destructive : nil) { run(item) }
            }
            if actions.report {
                Button("Report") { shell.moderating = Moderating(kind: .report, id: member.id, name: member.name) }
            }
        }
    }

    private func run(_ item: MemberAction) {
        let on = item.on ?? false
        switch item.kind {
        case "mute": connection.ask(.serverMute(serverUserId: member.id, muted: !on))
        case "deafen": connection.ask(.serverDeafen(serverUserId: member.id, deafened: !on))
        case "disconnect": shell.moderating = Moderating(kind: .disconnect, id: member.id, name: member.name)
        case "kick": shell.moderating = Moderating(kind: .kick, id: member.id, name: member.name)
        default: shell.moderating = Moderating(kind: .ban, id: member.id, name: member.name)
        }
    }
}

struct ModerationSheet: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let target: Moderating
    @State private var reason = ""
    @State private var phrase = ""
    @State private var duration = "permanent"
    @State private var deleteContent = true

    private static let durations = [("1h", "1 hour"), ("1d", "1 day"), ("7d", "7 days"), ("30d", "30 days"), ("permanent", "Permanent")]

    var body: some View {
        ZStack(alignment: .bottom) {
            Theme.scrim.ignoresSafeArea().onTapGesture { shell.moderating = nil }.accessibilityLabel("Close")
            VStack(alignment: .leading, spacing: 14) {
                Text(title).font(Theme.font(19, 700)).foregroundStyle(Theme.text)
                Text(text).font(Theme.font(14)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                fields
                HStack(spacing: 8) {
                    GrytButton(title: "Cancel", tone: .neutral, wide: true) { shell.moderating = nil }
                    GrytButton(title: confirm, wide: true) { send() }
                        .opacity(ready ? 1 : 0.5)
                }
            }
            .padding(20)
            .background(Theme.surface, in: UnevenRoundedRectangle(topLeadingRadius: 20, topTrailingRadius: 20))
        }
    }

    private var title: String {
        switch target.kind {
        case .disconnect: "Disconnect \(target.name)?"
        case .kick: "Kick \(target.name)?"
        case .ban: "Ban \(target.name)?"
        case .report: "Report \(target.name)?"
        }
    }

    private var text: String {
        switch target.kind {
        case .disconnect: "This will disconnect \(target.name) from the voice channel."
        case .kick: "They will be removed from the server and can rejoin later."
        case .ban: "They will be removed and cannot rejoin until the ban lifts."
        case .report: "This goes to the moderators of this server, who can see that it came from you. \(target.name) is told nothing."
        }
    }

    private var confirm: String {
        switch target.kind {
        case .disconnect: "Disconnect"
        case .kick: "Kick"
        case .ban: "Ban"
        case .report: "Report"
        }
    }

    private var ready: Bool {
        switch target.kind {
        case .ban: phrase.trimmingCharacters(in: .whitespaces).lowercased() == target.name.trimmingCharacters(in: .whitespaces).lowercased()
        case .report: !reason.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && reason.utf16.count <= 1000
        default: true
        }
    }

    @ViewBuilder private var fields: some View {
        switch target.kind {
        case .disconnect: EmptyView()
        case .kick:
            AdminField(label: "Reason (optional — shown to them)", text: $reason, placeholder: "Spamming the general channel")
        case .ban:
            AdminField(label: "Reason (optional — shown to them)", text: $reason, placeholder: "Repeated harassment after a warning")
            HStack {
                Text("Duration").font(Theme.font(13, 600)).foregroundStyle(Theme.text)
                Spacer()
                Picker("Duration", selection: $duration) {
                    ForEach(Self.durations, id: \.0) { Text($0.1).tag($0.0) }
                }
                .pickerStyle(.menu).tint(Theme.text)
            }
            Toggle(isOn: $deleteContent) { Text("Delete their messages and reactions").font(Theme.font(14)).foregroundStyle(Theme.text) }.tint(Theme.accent)
            if !deleteContent {
                Text("Their messages stay. Unbanning restores access but never restores deleted messages, so this is the only chance to keep them.")
                    .font(Theme.font(12)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
            }
            AdminField(label: "Type \(target.name) to confirm", text: $phrase)
        case .report:
            AdminField(label: "What happened?", text: $reason, placeholder: "Following me between channels and repeating it after I asked them to stop")
            Text("\(reason.trimmingCharacters(in: .whitespacesAndNewlines).utf16.count)/1000").font(Theme.font(12)).foregroundStyle(Theme.muted)
        }
    }

    private func send() {
        guard ready else { return }
        switch target.kind {
        case .disconnect: connection.ask(.voiceDisconnect(serverUserId: target.id))
        case .kick: connection.ask(.kick(serverUserId: target.id, reason: reason))
        case .ban: connection.ask(.ban(serverUserId: target.id, name: target.name, phrase: phrase, duration: duration, reason: reason, deleteContent: deleteContent))
        case .report: connection.ask(.reportUser(serverUserId: target.id, reason: reason))
        }
        shell.moderating = nil
    }
}

struct BansScreen: View {
    let connection: ServerConnection

    var body: some View {
        VStack(spacing: 0) {
            YouHeader(title: "Bans")
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    if let bans = connection.bans, bans.loaded {
                        Text(bans.bans.count == 1 ? "1 ban" : "\(bans.bans.count) bans").font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                        if bans.bans.isEmpty { Text("Nobody is banned from this server.").font(Theme.font(14)).foregroundStyle(Theme.muted) }
                        ForEach(bans.bans) { row($0) }
                    } else {
                        Text("Loading…").font(Theme.font(14)).foregroundStyle(Theme.muted)
                    }
                }
                .padding(16)
                .padding(.bottom, 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .task { connection.ask(.bans) }
    }

    private func row(_ ban: Ban) -> some View {
        let who = ban.nickname.flatMap { $0.isEmpty ? nil : $0 } ?? ban.id
        let when = ban.createdMs.map { Date(timeIntervalSince1970: $0 / 1000).formatted(date: .abbreviated, time: .shortened) } ?? ""
        let length = ban.expiresMs.map { "until " + Date(timeIntervalSince1970: $0 / 1000).formatted(date: .abbreviated, time: .shortened) } ?? "permanent"
        return AdminCard {
            HStack(alignment: .top, spacing: 12) {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 8) {
                        Text(who).font(Theme.font(14, 600)).foregroundStyle(Theme.text).lineLimit(1)
                        Text(length).font(Theme.font(11, 600)).foregroundStyle(ban.expiresMs == nil ? Theme.danger : Theme.muted)
                            .padding(.horizontal, 6).padding(.vertical, 2)
                            .overlay(Capsule().strokeBorder(ban.expiresMs == nil ? Theme.danger : Theme.border))
                    }
                    if let reason = ban.reason, !reason.isEmpty { Text(reason).font(Theme.font(12)).foregroundStyle(Theme.text) }
                    Text("\(when) · by \(ban.by)").font(Theme.font(12)).foregroundStyle(Theme.muted)
                }
                .accessibilityElement(children: .combine)
                Spacer(minLength: 0)
                GrytButton(title: "Unban", tone: .neutral, size: .small) { connection.ask(.unban(grytUserId: ban.id)) }
                    .accessibilityLabel("Unban \(who)")
            }
        }
    }
}
