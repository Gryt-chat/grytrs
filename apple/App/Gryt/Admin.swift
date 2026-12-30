import Gryt
import SwiftUI
import UIKit

enum AdminPage: Hashable {
    case invites, bans, members, form(String)

    static let tabs: [String: (page: AdminPage, icon: Icon, hint: String)] = [
        "invites": (.invites, .linkFill, msg("Codes that let people in")),
        "moderation": (.bans, .flagFill, msg("Who is banned, and unbanning")),
    ]

    static func entry(_ tab: SettingsTab) -> (page: AdminPage, icon: Icon, hint: String)? {
        tab.value == "moderation" && !tab.pages.contains { $0.value == "bans" } ? nil : tabs[tab.value]
    }
}

extension Shell {
    func openSettings(at page: AdminPage? = nil) {
        settingsPath = page.map { [$0] } ?? []
        settingsOpen = true
    }

    func copyInvite(_ link: String) {
        UIPasteboard.general.string = link
        show(tr("Copied invite link"))
    }
}

struct ServerSettingsScreen: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    let connection: ServerConnection

    var body: some View {
        @Bindable var shell = shell
        NavigationStack(path: $shell.settingsPath) {
            VStack(spacing: 0) {
                YouHeader(title: tr("Server settings")) { shell.settingsOpen = false }
                ScrollView {
                    VStack(alignment: .leading, spacing: 16) { overview }
                        .padding(16)
                        .padding(.bottom, 40)
                }
            }
            .background(Theme.bg.ignoresSafeArea())
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: AdminPage.self) { page in
                switch page {
                case .invites: InvitesScreen(connection: connection)
                case .bans: BansScreen(connection: connection)
                case .members: EmptyView()
                case let .form(value): SettingsFormScreen(connection: connection, value: value)
                }
            }
        }
        .modifier(PermissionsCover(connection: connection, inSettings: true))
        .task { connection.ask(.serverSettings) }
    }

    @ViewBuilder private var overview: some View {
        HStack(spacing: 12) {
            ServerIcon(server: server, size: 56)
            VStack(alignment: .leading, spacing: 2) {
                Text(server.name).font(Theme.font(18, 600)).foregroundStyle(Theme.text).lineLimit(1)
                Text(server.host).font(.system(size: 13, design: .monospaced)).foregroundStyle(Theme.muted).lineLimit(1)
            }
        }
        GrytButton(title: tr("Invite a friend"), size: .large, wide: true) {
            if let o = connection.overview, o.join == "open" { shell.copyInvite(o.link) } else { shell.settingsPath.append(.invites) }
        }
        HStack(spacing: 8) {
            stat(tr("Members"), "\(connection.members.count)")
            if let count = connection.overview?.messageCount { stat(tr("Messages"), count.formatted(.number.locale(Lang.locale))) }
            stat(tr("Online"), "\(connection.members.filter { $0.presence != "offline" }.count)")
        }
        let tabs = (connection.rights?.tabs ?? []).compactMap { tab in AdminPage.entry(tab).map { (tab.value == "moderation" ? tr("Bans") : tab.label, $0, tab.value) } }
        let forms = (connection.overview?.pages ?? []) + (connection.rights?.forms ?? [])
        if tabs.isEmpty && forms.isEmpty {
            Text(tr("Your role does not include any of the permissions these settings need.")).font(Theme.font(14)).foregroundStyle(Theme.muted)
        }
        ForEach(forms) { form in
            AdminRow(icon: SettingsFormScreen.icons[form.value] ?? .gearSixFill, label: form.label, hint: form.hint) { shell.settingsPath.append(.form(form.value)) }
        }
        ForEach(tabs, id: \.0) { label, tab, value in
            AdminRow(icon: tab.icon, label: label, hint: tr(tab.hint)) { shell.settingsPath.append(tab.page) }.tourTarget("server-settings-\(value)")
        }
        if connection.rights?.owner == true {
            Button(tr("Show me around")) { (shell.tourAsks, shell.touring) = (false, .owner) }
                .font(Theme.font(14, 600)).foregroundStyle(Theme.accent).padding(.vertical, 4)
        }
    }

    private func stat(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label.uppercased()).font(Theme.font(11, 600)).tracking(0.9).foregroundStyle(Theme.muted)
            Text(value).font(Theme.font(20, 700)).foregroundStyle(Theme.text)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
        .accessibilityElement(children: .combine)
    }
}

struct AdminRow: View {
    let icon: Icon
    let label: String
    let hint: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                IconView(icon, size: 20, color: Theme.muted)
                VStack(alignment: .leading, spacing: 2) {
                    Text(label).font(Theme.font(15, 600)).foregroundStyle(Theme.text)
                    Text(hint).font(Theme.font(12)).foregroundStyle(Theme.muted)
                }
                Spacer(minLength: 0)
                IconView(.caretRightBold, size: 14, color: Theme.muted)
            }
            .padding(12)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
            .contentShape(Rectangle())
        }
        .buttonStyle(PressScale())
        .accessibilityLabel(label)
        .accessibilityHint(hint)
    }
}

struct AdminField: View {
    let label: String
    var count = ""
    @Binding var text: String
    var placeholder = ""
    var keyboard = UIKeyboardType.default
    var lines = false
    var done: (() -> Void)?
    @FocusState private var typing: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if !label.isEmpty { SettingsLabel(text: label, value: count) }
            TextField("", text: $text, prompt: Text(placeholder).foregroundStyle(Theme.muted), axis: lines ? .vertical : .horizontal)
                .font(Theme.font(15)).foregroundStyle(Theme.text)
                .keyboardType(keyboard)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .focused($typing).onSubmit { done?() }.onChange(of: typing) { if !typing { done?() } }
                .padding(.horizontal, 12).padding(.vertical, lines ? 10 : 0).frame(minHeight: 44)
                .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                .accessibilityLabel(label.isEmpty ? placeholder : label)
        }
    }
}

struct AdminCard<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) { content }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
    }
}

private struct InvitesScreen: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    @State private var draft = InviteDraft()
    @State private var creating = false

    var body: some View {
        VStack(spacing: 0) {
            YouHeader(title: tr("Invites"))
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let list = connection.inviteList {
                        Text(list.intro).font(Theme.font(13)).foregroundStyle(Theme.muted)
                        form(list.roles)
                        Text(tr("Active & past invites")).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                        if list.invites.isEmpty { Text(tr("No invites yet.")).font(Theme.font(14)).foregroundStyle(Theme.muted) }
                        ForEach(list.invites) { row($0) }
                    } else {
                        Text(tr("Loading…")).font(Theme.font(14)).foregroundStyle(Theme.muted)
                    }
                }
                .padding(16)
                .padding(.bottom, 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .task { connection.ask(.invites) }
        .onChange(of: connection.inviteList) { creating = false }
        .onChange(of: connection.refusals) { creating = false }
    }

    private func form(_ roles: [RoleName]) -> some View {
        AdminCard {
            Toggle(isOn: $draft.infinite) { Text(tr("Infinite uses")).font(Theme.font(14, 600)).foregroundStyle(Theme.text) }.tint(Theme.accent)
            if !draft.infinite { AdminField(label: tr("Max uses"), text: $draft.maxUses, placeholder: "1", keyboard: .numberPad) }
            AdminField(label: tr("Expires (hours)"), text: $draft.expiresInHours, placeholder: tr("e.g. 24"), keyboard: .decimalPad)
            AdminField(label: tr("Custom code"), text: $draft.customCode, placeholder: tr("Leave blank for random"))
            AdminField(label: tr("Note"), text: $draft.note, placeholder: tr("Optional"))
            VStack(alignment: .leading, spacing: 6) {
                Text(tr("Gives the role")).font(Theme.font(13, 600)).foregroundStyle(Theme.text)
                if roles.isEmpty {
                    hint(tr("No role can be handed out by an invite yet, so there’s nothing to pick here. Turn on “Can be given out by an invite” for a role in the Role editor and it’ll show up. Owner, admin, and any role that can hand out permissions are never eligible."))
                } else {
                    Picker(tr("Gives the role"), selection: $draft.grantsRole) {
                        Text(tr("No role, they join as normal")).tag("")
                        ForEach(roles) { Text($0.name).tag($0.id) }
                    }
                    .pickerStyle(.menu).tint(Theme.text)
                    hint(tr("Anybody joining on this link arrives holding that role, so the link is worth as much as the role is. Set the uses or an expiry unless you mean to hand it out forever. Only roles you have marked as invite-grantable appear here, and only ones below your own."))
                }
            }
            GrytButton(title: creating ? tr("Creating…") : tr("Create invite"), wide: true) {
                guard !creating else { return }
                creating = true
                connection.ask(.inviteCreate(draft))
            }
        }
    }

    private func hint(_ text: String) -> some View {
        Text(text).font(Theme.font(12)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
    }

    private func row(_ invite: Invite) -> some View {
        AdminCard {
            VStack(alignment: .leading, spacing: 4) {
                Text(invite.code).font(Theme.font(15, 700)).foregroundStyle(Theme.text)
                Text(invite.line).font(Theme.font(12)).foregroundStyle(Theme.muted)
                if let note = invite.note { Text(note).font(Theme.font(12)).foregroundStyle(Theme.muted) }
            }
            .accessibilityElement(children: .combine)
            HStack(spacing: 8) {
                GrytButton(title: tr("Copy"), tone: .ghost, size: .small, icon: .copy) { shell.copyInvite(invite.link) }
                    .accessibilityLabel(trf("Copy {code}", ["code": invite.code]))
                if !invite.revoked {
                    GrytButton(title: tr("Revoke"), tone: .ghost, size: .small) { connection.ask(.inviteRevoke(code: invite.code)) }
                        .accessibilityLabel(trf("Revoke {code}", ["code": invite.code]))
                }
            }
        }
    }
}
