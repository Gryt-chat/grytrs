import Gryt
import SwiftUI

// TS ChannelSheet: what a channel is for and what can be done with it, from a tap on its name.
struct ChannelSheet: View {
    let channel: Channel
    let pins: () -> Void
    let search: () -> Void
    let notifications: () -> Void
    let markRead: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let about = channel.description?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                ChannelGlyph(channel: channel, size: 20)
                EmojiText(channel.name, size: 20).font(Theme.font(20, 700)).foregroundStyle(Theme.text)
            }
            if !about.isEmpty { Text(verbatim: about).font(Theme.font(14.5)).lineSpacing(6.5).foregroundStyle(Theme.muted) }
            VStack(spacing: 0) {
                row(.pushPin, tr("Pinned messages"), first: true, pins)
                row(.magnifyingGlass, tr("Search this channel"), search)
                row(.bell, tr("Notifications"), notifications)
                row(.check, tr("Mark as read"), markRead)
            }
            .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg))
        }
        .padding(.horizontal, 16).padding(.top, 20).padding(.bottom, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .sheetLook()
    }

    // Closed first: what each row opens is a sheet of its own, and iOS shows one at a time.
    private func row(_ icon: Icon, _ label: String, first: Bool = false, _ run: @escaping () -> Void) -> some View {
        Button {
            dismiss()
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.35, execute: run)
        } label: {
            HStack(spacing: 12) {
                IconView(icon, size: 19, color: Theme.muted)
                Text(label).font(Theme.font(16)).foregroundStyle(Theme.text)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 16).frame(minHeight: 50).contentShape(Rectangle())
            .overlay(alignment: .top) { if !first { Theme.border.frame(height: 1) } }
        }
        .buttonStyle(RowPress())
    }
}

// TS ChannelSearchScreen: messages in one channel that match, newest first. A tap goes back to the channel at that message.
struct ChannelSearch: View {
    let connection: ServerConnection
    let channel: Channel
    let pick: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var asked = ""
    @FocusState private var focused: Bool

    var body: some View {
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let answer = term.isEmpty || asked != term ? nil : connection.searchAnswer.flatMap { $0.loading ? nil : $0 }
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                Button { dismiss() } label: {
                    IconView(.caretLeftBold, size: 20).frame(width: 40, height: 40).glass(in: Circle())
                }
                .buttonStyle(PressScale()).accessibilityLabel(tr("Back"))
                TextField("", text: $query, prompt: Text(trf("Search #{channel}", ["channel": channel.name])).foregroundStyle(Theme.muted))
                    .font(Theme.font(16)).foregroundStyle(Theme.text)
                    .textInputAutocapitalization(.never).autocorrectionDisabled().submitLabel(.search)
                    .focused($focused).accessibilityLabel(tr("Search this channel"))
                    .padding(.horizontal, 14).frame(height: 44)
                    .background(Theme.bg, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(focused ? Theme.accent : Theme.border))
            }
            .padding(.leading, 8).padding(.trailing, 16).padding(.top, 4).padding(.bottom, 8)
            if let answer, !answer.hits.isEmpty {
                Text(verbatim: trn(answer.total, "{count} result in #{channel}", "{count} results in #{channel}", ["channel": channel.name]))
                    .font(Theme.font(13)).foregroundStyle(Theme.muted).padding(.horizontal, 20).padding(.bottom, 8)
            }
            if !term.isEmpty && answer == nil {
                ProgressView().tint(Theme.muted).frame(maxWidth: .infinity).padding(.top, 24)
            }
            if let answer, answer.hits.isEmpty {
                Text(answer.error != nil ? tr("Search didn’t work this time. Try again in a moment.") : tr("Nothing here matches."))
                    .font(Theme.font(14)).foregroundStyle(Theme.muted).multilineTextAlignment(.center).frame(maxWidth: .infinity).padding(32)
            }
            ScrollView {
                LazyVStack(spacing: 10) {
                    ForEach(answer?.hits ?? []) { hit in hitRow(hit) }
                }
                .padding(.horizontal, 16).padding(.bottom, 16)
            }
            .scrollDismissesKeyboard(.immediately)
        }
        .background(Theme.bg.ignoresSafeArea())
        .onAppear { focused = true }
        .task(id: term) {
            guard !term.isEmpty else { return }
            // Asked once typing pauses: the server rate-limits search.
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            asked = term
            connection.search(term, in: channel.id)
        }
    }

    private func hitRow(_ hit: SearchHit) -> some View {
        let name = connection.members.first { $0.id == hit.senderId }?.name ?? hit.name ?? tr("Someone")
        let when = MessageTimes.parse(hit.createdAt)?.formatted(.dateTime.day().month(.abbreviated).hour().minute().locale(Lang.locale)) ?? ""
        return Button { dismiss(); pick(hit.messageId) } label: {
            HStack(alignment: .top, spacing: 12) {
                Avatar(size: 36, picture: connection.picture(of: hit.senderId))
                VStack(alignment: .leading, spacing: 2) {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(verbatim: name).font(Theme.font(15, 700)).foregroundStyle(Theme.text)
                        Text(verbatim: when).font(Theme.font(12)).foregroundStyle(Theme.muted)
                    }
                    snippet(hit.snippet).font(Theme.font(15)).lineSpacing(6).foregroundStyle(Theme.text).lineLimit(3).multilineTextAlignment(.leading)
                }
                Spacer(minLength: 0)
            }
            .padding(12)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 16))
            .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Theme.border))
            .contentShape(RoundedRectangle(cornerRadius: 16))
        }
        .buttonStyle(PressScale())
    }

    // The server marks a hit with \u{2} before it and \u{3} after.
    private func snippet(_ text: String) -> some View {
        guard !text.isEmpty else { return EmojiText(tr("Attachment"), size: 15) }
        var out = AttributedString()
        var hit = false
        var run = ""
        func flush() {
            guard !run.isEmpty else { return }
            var part = AttributedString(run)
            if hit {
                part.foregroundColor = Theme.accent
                part.font = Theme.font(15, 700)
                part.backgroundColor = Theme.accent.opacity(0.16)
            }
            out += part
            run = ""
        }
        for ch in text {
            if ch == "\u{2}" || ch == "\u{3}" {
                flush()
                hit = ch == "\u{2}"
            } else {
                run.append(ch)
            }
        }
        flush()
        return EmojiText(out, size: 15)
    }
}

// One presenter per side, so the list and an open channel never both answer the same menu.
struct NotifyMenuDialog: ViewModifier {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let fromChannel: Bool

    func body(content: Content) -> some View {
        content.confirmationDialog(tr("Notifications"), isPresented: Binding(get: { connection.notifyMenu != nil && connection.notifyFromChannel == fromChannel }, set: { if !$0 { (connection.notifyMenu, connection.notifyFromChannel) = (nil, false) } }),
                                   titleVisibility: .visible, presenting: connection.notifyMenu) { menu in
            ForEach(menu.choices, id: \.label) { choice in
                Button(choice.label) { shell.setNotify(.notifyConversation(host: menu.host, id: menu.conversationId, level: choice.level)) }
            }
        } message: { Text($0.message) }
    }
}
