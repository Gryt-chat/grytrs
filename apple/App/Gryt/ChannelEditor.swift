import Gryt
import SwiftUI

struct ChannelEditing: Identifiable {
    var channel: Channel?
    var folder: String?
    var id: String { channel?.id ?? "new" }
}

extension ServerConnection {
    var managesChannels: Bool { may("", "manage_channels") }
}

struct ChannelEditor: View {
    @Environment(\.dismiss) private var dismiss
    let connection: ServerConnection
    let editing: ChannelEditing
    @State private var name = ""
    @State private var about = ""
    @State private var kind = "chat"
    @State private var deleting = false
    @State private var tried = false
    @State private var more: More?
    @FocusState private var naming: Bool

    private struct More: Identifiable { let id: String }

    var body: some View {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        VStack(spacing: 0) {
            HStack {
                Button(tr("Cancel")) { dismiss() }.font(Theme.font(16)).foregroundStyle(Theme.accentText)
                Spacer()
                Text(editing.channel == nil ? tr("New channel") : tr("Edit channel")).font(Theme.font(17, 700)).foregroundStyle(Theme.text)
                Spacer()
                Button(editing.channel == nil ? tr("Create") : tr("Save")) {
                    tried = true
                    guard !trimmed.isEmpty else { return }
                    connection.ask(.channelSave(channelId: editing.channel?.id, name: trimmed, kind: kind, description: about, folder: editing.folder))
                    dismiss()
                }
                .font(Theme.font(16, 700)).foregroundStyle(trimmed.isEmpty ? Theme.muted : Theme.accentText)
            }
            .padding(16).padding(.top, 8)
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    field(tr("Name")) { TextField("", text: $name).focused($naming).submitLabel(.done).accessibilityLabel(tr("Name")) }
                    if tried, trimmed.isEmpty { Text(tr("Give the channel a name.")).font(Theme.font(13)).foregroundStyle(Theme.dangerText).padding(.top, -10) }
                    VStack(alignment: .leading, spacing: 6) {
                        label(tr("Kind"))
                        VStack(spacing: 0) {
                            ForEach(Array(connection.kinds.enumerated()), id: \.element.id) { i, k in
                                Button { kind = k.id } label: {
                                    HStack(spacing: 12) {
                                        IconShape(data: k.glyph).fill(kind == k.id ? Theme.accentText : Theme.muted).frame(width: 20, height: 20)
                                        Text(k.label).font(Theme.font(16, kind == k.id ? 600 : 400)).foregroundStyle(Theme.text)
                                        Spacer(minLength: 0)
                                        if kind == k.id { IconView(.checkBold, size: 16, color: Theme.accentText) }
                                    }
                                    .padding(.horizontal, 14).frame(minHeight: 48).contentShape(Rectangle())
                                    .overlay(alignment: .top) { if i > 0 { Theme.border.frame(height: 1) } }
                                }
                                .buttonStyle(RowPress())
                                .accessibilityAddTraits(kind == k.id ? .isSelected : [])
                            }
                        }
                        .background(Theme.surfaceRaised).clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg))
                        .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
                        if let hint = connection.kinds.first(where: { $0.id == kind })?.hint { Text(hint).font(Theme.font(13)).foregroundStyle(Theme.muted) }
                    }
                    field(tr("Description")) { TextField("", text: $about, axis: .vertical).lineLimit(1 ... 5).accessibilityLabel(tr("Description")) }
                    if let channel = editing.channel {
                        AdminRow(icon: .paletteFill, label: channel.type == "forum" || channel.type == "readme" ? tr("Icon and colour") : tr("Icon, colour and poster"), hint: tr("How it looks to everyone")) { more = More(id: "look:\(channel.id)") }
                        if channel.type == "forum" { AdminRow(icon: .tagFill, label: tr("Tags"), hint: tr("What people pick from when they post")) { more = More(id: "tags:\(channel.id)") } }
                        AdminRow(icon: channel.type == "voice" ? .speakerHighFill : .bellFill, label: channel.type == "voice" ? tr("Voice and notifications") : tr("Notifications"), hint: tr("Saved as you change them")) { more = More(id: "channel:\(channel.id)") }
                        Button { deleting = true } label: {
                            Text(tr("Delete channel")).font(Theme.font(16, 600)).foregroundStyle(Theme.dangerText).frame(maxWidth: .infinity, minHeight: 48).contentShape(Rectangle())
                        }
                        .buttonStyle(PressScale())
                    }
                }
                .padding(.horizontal, 16).padding(.bottom, 24)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .sheetLook([.large])
        .sheet(item: $more) { page in NavigationStack { SettingsFormScreen(connection: connection, value: page.id) }.sheetLook([.large]) }
        .modifier(DeleteChannel(connection: connection, channel: Binding { deleting ? editing.channel : nil } set: { if $0 == nil { deleting = false } }) { dismiss() })
        .onAppear {
            if let c = editing.channel { (name, about, kind) = (c.name, c.description ?? "", c.type ?? "chat") } else { naming = true }
        }
    }

    private func label(_ text: String) -> some View { Text(text).font(Theme.font(13, 700)).foregroundStyle(Theme.muted) }

    private func field(_ title: String, @ViewBuilder _ input: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            label(title)
            input().font(Theme.font(16)).foregroundStyle(Theme.text)
                .padding(.horizontal, 14).padding(.vertical, 11).frame(minHeight: 44)
                .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
        }
    }
}

struct DeleteChannel: ViewModifier {
    let connection: ServerConnection
    @Binding var channel: Channel?
    var done: () -> Void = {}

    func body(content: Content) -> some View {
        content.alert(tr("Delete channel?"), isPresented: Binding { channel != nil } set: { if !$0 { channel = nil } }, presenting: channel) { c in
            Button(tr("Delete"), role: .destructive) {
                connection.ask(.channelDelete(channelId: c.id))
                done()
            }
            Button(tr("Cancel"), role: .cancel) {}
        } message: { Text(trf("This will permanently delete the channel \"{name}\" and all associated data. This action cannot be undone.", ["name": $0.name])) }
    }
}
