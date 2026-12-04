import Gryt
import SwiftUI
import UIKit

struct ChannelScreen: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    let connection: ServerConnection
    let channel: Channel
    @State private var pinsOpen = false
    @State private var held: Message?
    @State private var jump: String?

    var body: some View {
        VStack(spacing: 0) {
            ChannelHeader(server: server, channel: channel) { pinsOpen = true }
            ConnectionNotice(connection: connection)
            messages
            Composer(server: server, connection: connection, channel: channel)
        }
        .background(Theme.bg.ignoresSafeArea())
        .overlay { PinsDrawer(pins: connection.pins[channel.id], open: $pinsOpen) { jump = $0 } }
        .overlay {
            if let held {
                MessageActions(message: held, picture: connection.picture(of: held.senderId), pinned: connection.pins[channel.id]?.contains { $0.messageId == held.messageId } == true) {
                    self.held = nil
                } setPinned: { connection.setPinned(held, $0) }
            }
        }
        .animation(.easeOut(duration: 0.15), value: held?.messageId)
        .onChange(of: pinsOpen || held != nil) { _, covered in
            if covered { UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) }
        }
        .task(id: channel.id) { connection.open(channel.id) }
    }

    @ViewBuilder private var messages: some View {
        let list = connection.messages[channel.id] ?? []
        if !connection.loaded.contains(channel.id) {
            ProgressView().tint(Theme.muted).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if list.isEmpty {
            Text("No messages yet. Say something.")
                .font(Theme.font(15)).lineSpacing(6).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                .padding(32).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    let rows = MessageTimes.rows(list)
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(list.enumerated()), id: \.element.messageId) { index, message in
                            if let day = rows[index].day { DayDivider(label: day) }
                            MessageRow(message: message, showHeader: rows[index].header, picture: connection.picture(of: message.senderId), mine: message.senderId == connection.me, connection: connection)
                                .background(jump == message.messageId ? Theme.accent.opacity(0.15) : .clear)
                                .contentShape(Rectangle())
                                .onLongPressGesture { held = message }
                                .accessibilityAction(named: "Actions") { held = message }
                                .id(message.messageId)
                        }
                    }
                    .padding(.vertical, 12)
                }
                .defaultScrollAnchor(.bottom)
                .scrollDismissesKeyboard(.interactively)
                .onChange(of: list.last?.messageId) { _, last in
                    if let last { withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo(last, anchor: .bottom) } }
                }
                .onChange(of: jump) { _, id in
                    guard let id else { return }
                    withAnimation { proxy.scrollTo(id, anchor: .center) }
                }
                .task(id: jump) {
                    try? await Task.sleep(for: .seconds(1.5))
                    jump = nil
                }
            }
        }
    }
}

private struct ChannelHeader: View {
    @Environment(Shell.self) private var shell
    @Environment(\.twoPane) private var twoPane
    let server: JoinedServer
    let channel: Channel
    let openPins: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            if !twoPane {
                Button { shell.closeChannel() } label: {
                    IconView(.caretLeftBold, size: 20)
                        .frame(width: 40, height: 40)
                        .background(Theme.surfaceRaised, in: Circle())
                        .overlay(Circle().strokeBorder(Theme.border))
                }
                .buttonStyle(PressScale())
                .accessibilityLabel("Back")
            }
            HStack(spacing: 10) {
                IconView(.hashBold, size: 16, color: Theme.muted)
                    .frame(width: 32, height: 32)
                    .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 10))
                VStack(alignment: .leading, spacing: 0) {
                    Text(channel.name).font(Theme.font(17, 700)).foregroundStyle(Theme.text).lineLimit(1)
                    Text(server.name).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .accessibilityElement(children: .combine)
            Button(action: openPins) {
                PinnedMessagesIcon(color: Theme.muted).frame(width: 40, height: 40).contentShape(Circle())
            }
            .buttonStyle(PressScale())
            .accessibilityLabel("Pinned messages")
        }
        .padding(.top, 4)
        .padding(.bottom, 8)
        .padding(.leading, 8)
        .padding(.trailing, 16)
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
    }
}

struct ConnectionNotice: View {
    let connection: ServerConnection

    var body: some View {
        if let line {
            HStack(spacing: 8) {
                if line.spinner { ProgressView().controlSize(.small).tint(Theme.muted) }
                Text(line.text).font(Theme.font(13)).foregroundStyle(line.danger ? Theme.danger : Theme.muted).lineLimit(2)
            }
            .padding(.vertical, 8)
            .padding(.horizontal, 16)
            .frame(maxWidth: .infinity)
            .background(Theme.surfaceRaised)
            .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
        }
    }

    private var line: (text: String, danger: Bool, spinner: Bool)? {
        switch connection.status {
        case .refused: ("This is not the same server", true, false)
        case let .error(_, message): (message, true, false)
        case .ready where !connection.online: ("Reconnecting…", false, true)
        default: nil
        }
    }
}

struct MessageRow: View {
    @Environment(Shell.self) private var shell
    let message: Message
    let showHeader: Bool
    var picture: URL?
    var mine = false
    var connection: ServerConnection?

    var body: some View {
        if message.senderId == "system" {
            HStack(spacing: 8) {
                IconView(.signInBold, size: 14, color: Theme.muted)
                Text(verbatim: message.text.withoutMentionMarkup).font(Theme.font(14)).foregroundStyle(Theme.muted)
                if let time { Text(time).font(Theme.font(12)).foregroundStyle(Theme.muted) }
            }
            .padding(.leading, 16 + 52).padding(.trailing, 16).padding(.vertical, 6)
        } else {
            let (compact, bubbles) = (shell.messageLayout == "compact", shell.messageLayout == "bubbles")
            let right = mine && shell.ownSide == "right"
            let face = !compact && !(bubbles && right)
            HStack(alignment: .top, spacing: compact ? 0 : 12) {
                if face && !right { avatar }
                VStack(alignment: right ? .trailing : .leading, spacing: bubbles ? 4 : compact ? 2 : 0) {
                    if showHeader {
                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            // Your own bubbles on the right carry only the time.
                            if !(bubbles && right) {
                                Text(compact ? name.uppercased() : name)
                                    .font(Theme.font(bubbles ? 13 : compact ? 12.5 : 16, bubbles ? 600 : 700))
                                    .tracking(compact ? 0.7 : 0)
                                    .foregroundStyle(bubbles ? Theme.muted : Theme.text).lineLimit(1)
                            }
                            if let time { Text(time).font(compact ? .system(size: 11, design: .monospaced) : Theme.font(13)).foregroundStyle(Theme.muted) }
                        }
                    }
                    let words = message.sealedNote == nil ? message.spans.map { Text(spanned($0, size: compact ? 16.5 : 16)) } : nil
                    let body = (words ?? Text(verbatim: message.sealedNote ?? message.text))
                        .font(Theme.font(compact ? 16.5 : 16)).italic(message.sealedNote != nil).lineSpacing(compact ? 8 : 6)
                        .foregroundStyle(message.sealedNote == nil ? Theme.text : Theme.muted)
                    if bubbles {
                        body.padding(10)
                            .background(mine ? Theme.accent.opacity(0.2) : Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd + 10))
                            .padding(right ? .leading : .trailing, 40)
                    } else {
                        body.multilineTextAlignment(right ? .trailing : .leading)
                    }
                    if let connection, let links = message.links, !links.isEmpty {
                        LinkCards(urls: links, conversationId: message.conversationId, connection: connection)
                    }
                }
                .frame(maxWidth: .infinity, alignment: right ? .trailing : .leading)
                if face && right { avatar }
            }
            .padding(.horizontal, 16)
            .padding(.top, showHeader ? (compact ? 12 : 8) : 0)
            .padding(.bottom, 2)
            .accessibilityElement(children: .combine)
        }
    }

    @ViewBuilder private var avatar: some View {
        if showHeader { Avatar(size: 40, picture: picture) } else { Color.clear.frame(width: 40, height: 1) }
    }

    private var name: String { message.nickname ?? message.senderId ?? "" }
    private var time: String? { message.createdAt.map { MessageTimes.time(MessageTimes.date($0)) } }
}

private struct Composer: View {
    @Environment(Shell.self) private var shell
    @Environment(\.twoPane) private var twoPane
    let server: JoinedServer
    let connection: ServerConnection
    let channel: Channel
    @State private var draft = ""
    @FocusState private var focused: Bool

    var body: some View {
        HStack(alignment: .bottom, spacing: 4) {
            TextField("", text: $draft, prompt: Text("Message #\(channel.name)").foregroundStyle(Theme.muted), axis: .vertical)
                .font(Theme.font(16))
                .foregroundStyle(Theme.text)
                .lineLimit(1...6)
                .focused($focused)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .accessibilityLabel("Message #\(channel.name)")
            if !trimmed(draft).isEmpty {
                Button(action: send) {
                    IconView(.arrowUpBold, size: 18, color: Theme.onAccent)
                        .frame(width: 32, height: 32)
                        .background(Theme.accent, in: Circle())
                }
                .buttonStyle(PressScale())
                .padding(.bottom, 2)
                .accessibilityLabel("Send")
            }
        }
        .padding(6)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 28))
        .overlay(RoundedRectangle(cornerRadius: 28).strokeBorder(Theme.border))
        .padding(.horizontal, 12)
        .padding(.bottom, 8 + (twoPane && !focused ? TabBar.space : 0))
        .onChange(of: connection.returned[channel.id], initial: true) { _, text in
            if let text { (draft, connection.returned[channel.id]) = (text, nil) }
        }
    }

    private func trimmed(_ text: String) -> String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    private func send() {
        guard connection.status == .ready, connection.online else {
            return shell.show("\(server.name) isn’t connected", "Your message is still in the box. Send it again once the server is back.")
        }
        connection.send(trimmed(draft), to: channel.id)
        draft = ""
    }
}

extension String {
    var withoutMentionMarkup: String { replacingOccurrences(of: #"\[([^\]]+)\]\(mention:[^)]*\)"#, with: "$1", options: .regularExpression) }
}

// A mention of you gets a tint behind it, like the phone app; an unknown channel reads as private.
@MainActor
func spanned(_ spans: [Span], size: CGFloat) -> AttributedString {
    spans.reduce(into: AttributedString()) { out, span in
        var run = AttributedString(span.text)
        switch span.style {
        case "hit": (run.foregroundColor, run.font, run.backgroundColor) = (Theme.accent, Theme.font(size, 800), Theme.surfaceHover)
        case "token", "channel": (run.foregroundColor, run.font) = (Theme.accent, Theme.font(size, 600))
        case "private": (run.foregroundColor, run.font) = (Theme.muted, Theme.font(size, 600))
        default: break
        }
        out += run
    }
}
