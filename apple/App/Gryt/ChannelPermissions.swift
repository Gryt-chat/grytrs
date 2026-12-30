import Gryt
import SwiftUI

// TS ChannelScopeScreen: Everyone, a template or Custom, and Custom's rules one role at a time.
// The page in front opens them: the channel list, or server settings over it.
struct PermissionsCover: ViewModifier {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let inSettings: Bool

    func body(content: Content) -> some View {
        content.fullScreenCover(isPresented: Binding(get: { connection.scopeChannel != nil && shell.settingsOpen == inSettings }, set: { if !$0 { connection.scopeChannel = nil } })) {
            if let channel = connection.scopeChannel { ChannelPermissions(connection: connection, channel: channel) }
        }
    }
}

struct ChannelPermissions: View {
    let connection: ServerConnection
    let channel: Channel

    var body: some View {
        let view = connection.scope.flatMap { $0.channelId == channel.id ? $0 : nil }
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                Button { connection.scopeChannel = nil } label: {
                    IconView(.caretLeftBold, size: 20).frame(width: 40, height: 40).glass(in: Circle())
                }
                .buttonStyle(PressScale())
                .accessibilityLabel(tr("Back"))
                VStack(alignment: .leading, spacing: 0) {
                    Text(tr("Permissions")).font(Theme.font(18, 700)).foregroundStyle(Theme.text)
                    Text(channel.name).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 16).padding(.vertical, 10)
            .background(Theme.surface)
            .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
            ScrollView {
                if let view, !view.loading {
                    content(view).padding(16).padding(.bottom, 16)
                } else {
                    ProgressView().tint(Theme.muted).padding(.vertical, 64).frame(maxWidth: .infinity)
                }
            }
        }
        .background(Theme.bg.ignoresSafeArea())
    }

    private func content(_ view: ScopeView) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            if let note = view.folderNote {
                VStack(alignment: .leading, spacing: 8) {
                    Text(note).font(Theme.font(12)).lineSpacing(4).foregroundStyle(Theme.muted)
                    if view.canFollow { GrytButton(title: tr("Follow folder"), tone: .neutral, size: .small) { connection.ask(.scopeFollow) } }
                }
            }
            VStack(spacing: 8) {
                ForEach(view.options, id: \.value) { option in
                    Button { connection.ask(.scopeChoose(value: option.value)) } label: {
                        HStack(spacing: 12) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(option.label).font(Theme.font(15, 600)).foregroundStyle(Theme.text)
                                Text(option.hint).font(Theme.font(12)).foregroundStyle(Theme.muted).multilineTextAlignment(.leading)
                            }
                            Spacer(minLength: 0)
                            if option.selected { IconView(.checkBold, size: 18, color: Theme.accent) }
                        }
                        .padding(12)
                        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
                        .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
                    }
                    .buttonStyle(PressScale())
                    .accessibilityAddTraits(option.selected ? .isSelected : [])
                }
            }
            Text(view.line).font(Theme.font(12)).lineSpacing(4).foregroundStyle(Theme.muted)
            if view.custom { matrix(view) }
            GrytButton(title: view.saving ? tr("Saving…") : tr("Save"), wide: true) {
                if !view.saving, !view.unchanged { connection.ask(.scopeSave) }
                connection.scopeChannel = nil
            }
        }
    }

    @ViewBuilder private func matrix(_ view: ScopeView) -> some View {
        if view.roles.isEmpty || view.rows.isEmpty {
            Text(tr("This server has no roles to set permissions for yet.")).font(Theme.font(14)).foregroundStyle(Theme.muted)
        } else {
            let role = view.roles.first { $0.selected } ?? view.roles[0]
            VStack(alignment: .leading, spacing: 8) {
                Text(tr("Role")).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(view.roles, id: \.id) { r in
                            GrytButton(title: r.name, tone: r.selected ? .primary : .neutral, size: .small) { connection.ask(.scopeRole(roleId: r.id)) }
                        }
                    }
                }
            }
            VStack(spacing: 0) {
                ForEach(Array(view.rows.enumerated()), id: \.element.permission) { i, row in
                    if i > 0 { Rectangle().fill(Theme.border).frame(height: 1) }
                    Button { connection.ask(.scopeCell(roleId: role.id, permission: row.permission)) } label: {
                        HStack(spacing: 8) {
                            Text(row.label).font(Theme.font(14)).foregroundStyle(Theme.text)
                            Spacer(minLength: 0)
                            Text(word(row.state)).font(Theme.font(12)).foregroundStyle(colour(row.state))
                            IconView(row.state == "deny" ? .prohibitBold : row.state == "allow" || row.inherited ? .checkBold : .minusBold, size: 16, color: colour(row.state))
                        }
                        .padding(12).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(trf("{permission} for {role}: {state}", ["permission": row.label, "role": role.name, "state": word(row.state)]))
                    .accessibilityHint(tr("Cycles between inherit, denied and allowed"))
                }
            }
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
        }
    }

    private func word(_ state: String) -> String { state == "allow" ? tr("Allowed") : state == "deny" ? tr("Denied") : tr("Inherits") }
    private func colour(_ state: String) -> Color { state == "allow" ? Theme.success : state == "deny" ? Theme.danger : Theme.muted }
}
