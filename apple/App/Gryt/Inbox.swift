import Gryt
import SwiftUI

extension Shell {
    // The days and ages come back in this phone's own time.
    func askInbox() {
        try? you?.send(.notices(utcOffset: TimeZone.current.secondsFromGMT() / 60, servers: Dictionary(servers.map { ($0.host, serverName($0.host)) }) { a, _ in a }))
    }

    // What lands in the conversation on screen is read already.
    func gotInbox(_ new: Inbox) {
        inbox = new
        guard foreground else { return }
        for item in unreadItems {
            guard let id = item.conversationId else { continue }
            let dm = tab == .messages && openDm == DmTarget(host: item.host, id: id)
            let channel = tab == .server && activeHost == item.host && openChannels[item.host] == id
            if dm || channel { readInbox(item.host, id) }
        }
        if tab == .notices, inbox.unseen > 0 { try? you?.send(.noticesSeen) }
    }

    var unreadItems: [InboxItem] { inbox.groups.flatMap(\.rows).filter { !$0.read } }

    func inboxUnread(_ host: String, _ conversationId: String) -> Bool { unreadInbox.contains(DmTarget(host: host, id: conversationId)) }

    func readInbox(_ host: String, _ conversationId: String) {
        guard inboxUnread(host, conversationId) else { return }
        try? you?.send(.noticesRead(host: host, conversationId: conversationId))
    }

    func open(_ item: InboxItem) {
        guard servers.contains(where: { $0.host == item.host }) else { return show(tr("You’ve left that server")) }
        guard let id = item.conversationId else {
            try? you?.send(.noticesRead(host: item.host, kind: item.kind))
            return tab = .you
        }
        // A sign-in or an invite is about no message in there.
        let spot = ["dm", "group", "channel", "reaction"].contains(item.kind) ? Spot(conversation: id, message: item.messageId, thread: item.threadId) : nil
        open(item.host, id, at: spot, channel: item.kind == "channel")
    }

    func open(_ host: String, _ id: String, at spot: Spot?, channel: Bool) {
        jumpTo = spot
        if channel {
            (activeHost, tab) = (host, .server)
            openChannels[host] = id
        } else {
            (tab, openDm) = (.messages, DmTarget(host: host, id: id))
        }
    }
}

struct InboxScreen: View {
    @Environment(Shell.self) private var shell
    @State private var all = false

    var body: some View {
        let inbox = shell.inbox
        Group {
            if inbox.groups.isEmpty, inbox.requests == nil, inbox.messageRequests == nil {
                VStack(spacing: 12) {
                    IconView(.bellFill, size: 40, color: Theme.muted)
                    Text(tr("Nothing yet")).font(Theme.font(17, 600)).foregroundStyle(Theme.text)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        if let requests = inbox.requests { RequestsRow(requests: requests) { shell.requestsOpen = true } }
                        if let requests = inbox.messageRequests { RequestsRow(requests: requests) { shell.messageRequestsOpen = true } }
                        ForEach(inbox.groups) { group in
                            ListTitle(title: group.title).padding(.top, 8)
                            ForEach(all ? group.rows : Array(group.rows.prefix(group.short ?? .max))) { InboxRow(item: $0).environment(\.emojiServer, shell.connections[$0.host]) }
                            if group.short != nil, !all { more }
                        }
                    }
                    .padding(.bottom, TabBar.space + 24)
                }
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) { header }
        .background(Theme.bg.ignoresSafeArea())
        .onChange(of: shell.tab, initial: true) { opened() }
        .onChange(of: shell.foreground) { opened() }
    }

    private func opened() {
        guard shell.tab == .notices, shell.foreground else { return }
        shell.askInbox()
        try? shell.you?.send(.noticesSeen)
    }

    private var header: some View {
        HStack {
            Text(tr("Notifications")).font(Theme.font(28, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
            Spacer()
            if !shell.inbox.groups.isEmpty {
                Button(tr("Clear")) { try? shell.you?.send(.noticesClear) }.font(Theme.font(15, 600)).foregroundStyle(Theme.muted).buttonStyle(.plain)
            }
        }
        .padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 4)
        .background {
            VStack(spacing: 0) {
                Theme.bg
                LinearGradient(colors: [Theme.bg, Theme.bg.opacity(0)], startPoint: .top, endPoint: .bottom).frame(height: 20)
            }
            .padding(.bottom, -20).ignoresSafeArea(edges: .top).allowsHitTesting(false)
        }
    }

    private var more: some View {
        Button { all = true } label: {
            HStack(spacing: 6) {
                Text(tr("Show more")).font(Theme.font(15, 600)).foregroundStyle(Theme.muted)
                IconView(.caretDownBold, size: 14, color: Theme.muted)
            }
            .frame(maxWidth: .infinity, minHeight: 48).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

private struct RequestsRow: View {
    @Environment(Shell.self) private var shell
    let requests: Inbox.Requests
    let open: () -> Void

    var body: some View {
        Button {
            open()
            if requests.unread { try? shell.you?.send(.noticesRead(kind: requests.kind)) }
        } label: {
            HStack(spacing: 12) {
                Faces(pictures: requests.people.map { shell.connections[$0.host]?.picture(of: $0.id) })
                VStack(alignment: .leading, spacing: 2) {
                    Text(requests.title).font(Theme.font(16, 700)).foregroundStyle(Theme.text)
                    EmojiText(requests.line, size: 15).font(Theme.font(15)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
                if requests.unread { Circle().fill(Theme.accent).frame(width: 9, height: 9) }
                IconView(.caretRightBold, size: 16, color: Theme.muted)
            }
            .padding(.horizontal, 16).padding(.vertical, 10).contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityElement(children: .combine).accessibilityValue(requests.unread ? tr("Unread") : "")
    }
}

private struct InboxRow: View {
    @Environment(Shell.self) private var shell
    let item: InboxItem

    private var line: AttributedString {
        var out = item.parts.reduce(into: AttributedString()) { out, part in
            var words = AttributedString(part.text)
            words.font = Theme.font(15.5, part.bold ? 700 : 400)
            out += words
        }
        var age = AttributedString(" " + item.age)
        age.foregroundColor = Theme.muted
        out += age
        return out
    }

    var body: some View {
        Button { shell.open(item) } label: {
            HStack(spacing: 12) {
                face
                EmojiText(line, size: 15.5).font(Theme.font(15.5)).foregroundStyle(Theme.text).multilineTextAlignment(.leading)
                Spacer(minLength: 0)
                if let picture = item.picture { thumb(picture) }
                if !item.read { Circle().fill(Theme.accent).frame(width: 9, height: 9) }
            }
            .padding(.horizontal, 16).padding(.vertical, 9).contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityElement(children: .combine).accessibilityValue(item.read ? "" : tr("Unread"))
    }

    @ViewBuilder private var face: some View {
        switch item.badge {
        case "security": IconView(.warningFill, size: 26, color: Theme.onDanger).frame(width: 56, height: 56).background(Theme.danger, in: Circle())
        case "device": IconView(.devicesFill, size: 26, color: Theme.text).frame(width: 56, height: 56).background(Theme.surfaceHover, in: Circle())
        default:
            let connection = shell.connections[item.host]
            Faces(pictures: item.people.map { connection?.picture(of: $0) }).overlay(alignment: .bottomTrailing) { badge(connection).offset(x: 4, y: 4) }
        }
    }

    @ViewBuilder private func badge(_ connection: ServerConnection?) -> some View {
        switch item.badge {
        case "reaction":
            if let emoji = item.emoji { ring(Theme.surfaceRaised) { EmojiGlyph(src: emoji, size: 14, picture: connection?.emojiPicture(emoji)) } } else { ring(Theme.danger) { IconView(.heartFill, size: 13, color: Theme.onDanger) } }
        case "mention": ring(Theme.accent) { IconView(.atBold, size: 13, color: Theme.onAccent) }
        case "reply": ring(Theme.accent) { IconView(.arrowBendUpLeftBold, size: 13, color: Theme.onAccent) }
        case "thread": ring(Theme.accent) { IconView(.chatsTeardropFill, size: 13, color: Theme.onAccent) }
        case "invite": ring(Theme.accent) { IconView(.linkFill, size: 13, color: Theme.onAccent) }
        case "call": ring(Theme.danger) { IconView(.phoneFill, size: 13, color: Theme.onDanger) }
        default: EmptyView()
        }
    }

    private func ring(_ fill: Color, @ViewBuilder _ mark: () -> some View) -> some View {
        mark().frame(width: 22, height: 22).background(fill, in: Circle()).padding(2).background(Theme.bg, in: Circle())
    }

    // Asked for once the server is there, since a kept link has lapsed and needs a new one.
    private func thumb(_ file: MessageFile) -> some View {
        let connection = shell.connections[item.host]
        let url = connection?.status == .ready ? connection?.opened([file])?.first?.url.flatMap(URL.init(string:)) : nil
        return ServerImage(url: url) { $0.resizable().scaledToFill() } waiting: { _ in Theme.surfaceHover }
            .frame(width: 44, height: 56).clipShape(RoundedRectangle(cornerRadius: 8)).accessibilityHidden(true)
    }
}
