import Gryt
import SwiftUI

struct OpenThread {
    var summary: ThreadSummary
    var root: Message?
    var replies: [Message] = []
    var loading = true
    var hasOlder = false
    var error: String?
    var gone: String?
}

// The message somebody held with everything it answers and everything that answers it. Only this phone knows of it.
struct ReplyChain: Equatable {
    let conversationId: String
    let ids: [String]
    var key: String { "\(conversationId)/\(ids[0])" }
}

// A chat's own message box, inside a chain: its draft is kept apart, and it answers the newest message unless told otherwise.
struct ChainBox {
    let key: String
    let newest: String?
}

extension ThreadSummary {
    var replies: Int { replyCount ?? 0 }
    // What chat:send checks before it takes a reply.
    var takesReplies: Bool { status != "closed" && locked != true }
}

func repliesLabel(_ n: Int) -> String { trn(n, "{count} reply", "{count} replies") }

extension ServerConnection {
    // The loaded messages in the chain with the first of these that's still here.
    private func inChain(_ ids: [String], _ conversationId: String) -> [Message] {
        let list = dms[conversationId] ?? messages[conversationId] ?? []
        guard let id = ids.first(where: { id in list.contains { $0.messageId == id } }) else { return [] }
        return Tour.replyChain(id, list.map { ($0.messageId, $0.replyTo) }).map { list[$0] }
    }

    func openChain(in conversationId: String) -> OpenThread? {
        guard let chain, chain.conversationId == conversationId else { return nil }
        let list = inChain(chain.ids, conversationId)
        var summary = ThreadSummary(root: chain.ids[0])
        summary.replyCount = max(list.count - 1, 0)
        return OpenThread(summary: summary, root: list.first, replies: Array(list.dropFirst()), loading: false, gone: list.isEmpty ? tr("These messages are gone.") : nil)
    }

    // Its own thread, or else the chain it's in when there's more in it.
    func threadItem(_ m: Message) -> (label: String, run: () -> Void)? {
        if let t = threads[m.messageId] { return (t.replies > 0 ? trf("Open thread ({count})", ["count": t.replies]) : tr("Open thread"), { self.openThread(t) }) }
        guard chain == nil else { return nil }
        let ids = inChain([m.messageId], m.conversationId).map(\.messageId)
        return ids.count > 1 ? (tr("View thread"), { self.chain = ReplyChain(conversationId: m.conversationId, ids: ids) }) : nil
    }

    func openThread(_ t: ThreadSummary) {
        thread = OpenThread(summary: t)
        ask(.threadFetch(conversationId: t.conversationId ?? openChannel ?? "", threadId: t.threadId))
    }

    // Opens the thread on this message, starting it first when there is none.
    func startThread(on message: Message) {
        if let t = threads[message.messageId] { return openThread(t) }
        guard online else { return onChatError(tr("Not connected to this server")) }
        pendingRoot = message.messageId
        ask(.threadStart(conversationId: message.conversationId, rootMessageId: message.messageId))
    }

    func olderReplies() {
        guard let t = thread, t.hasOlder, let first = t.replies.first else { return }
        thread?.hasOlder = false
        ask(.threadFetch(conversationId: t.summary.conversationId ?? openChannel ?? "", threadId: t.summary.threadId, before: first.messageId))
    }

    func setThreadStatus(_ status: String, answer: String? = nil) {
        guard let t = thread?.summary else { return }
        ask(.threadStatus(conversationId: t.conversationId ?? openChannel ?? "", threadId: t.threadId, status: status, answerMessageId: answer))
    }

    func setThreadTags(_ tags: [String]) {
        guard let t = thread?.summary else { return }
        ask(.threadTags(conversationId: t.conversationId ?? openChannel ?? "", threadId: t.threadId, tagIds: tags))
    }

    func threadsChanged(_ kind: String, _ list: [ThreadSummary]) {
        for t in list {
            if kind == "deleted" {
                threads[t.rootMessageId] = nil
                if thread?.summary.threadId == t.threadId { thread?.gone = tr("This thread was deleted.") }
                continue
            }
            threads[t.rootMessageId] = t
            if thread?.summary.threadId == t.threadId { thread?.summary = t }
            if kind == "created", pendingRoot == t.rootMessageId {
                pendingRoot = nil
                openThread(t)
            } else if kind == "created", forum?.creating == true, t.createdBy == me {
                openThread(t)
            }
        }
    }
}

struct RepliesLine: View {
    let thread: ThreadSummary
    let connection: ServerConnection

    var body: some View {
        let faces = (thread.recentRepliers ?? []).prefix(3).compactMap { connection.people[$0] }
        let unread = connection.threadUnread[thread.threadId] ?? 0
        let mentions = connection.unread.threadMentions[thread.threadId] ?? 0
        let tint = unread + mentions > 0 ? Theme.accent : Theme.text
        Button { connection.openThread(thread) } label: {
            HStack(spacing: 6) {
                if faces.isEmpty {
                    IconView(.chatsTeardropFill, size: 15, color: tint)
                } else {
                    HStack(spacing: -6) {
                        ForEach(faces, id: \.id) { m in
                            Avatar(size: 20, picture: m.picture.flatMap(URL.init(string:))).overlay(Circle().strokeBorder(Theme.surface, lineWidth: 1.5))
                        }
                    }
                }
                Text(repliesLabel(thread.replies)).font(Theme.font(13, 600)).foregroundStyle(tint)
                if let at = thread.lastMessageAt { Text("· \(MessageTimes.time(MessageTimes.date(at)))").font(Theme.font(13)).foregroundStyle(Theme.muted) }
                UnreadPill(count: unread, mentions: mentions)
            }
            .padding(.leading, 10).padding(.trailing, 12).frame(height: 32)
            .background(Theme.surface, in: Capsule())
            .overlay(Capsule().strokeBorder(Theme.border))
        }
        .buttonStyle(PressScale())
        .padding(.top, 8)
        .accessibilityLabel([repliesLabel(thread.replies), mentions > 0 ? trf("{count} naming you", ["count": mentions]) : unread > 0 ? trf("{count} new", ["count": unread]) : nil].compactMap { $0 }.joined(separator: ", ") + ". " + tr("Open thread"))
    }
}

struct UnreadPill: View {
    let count: Int
    var mentions = 0

    var body: some View {
        if count > 0 || mentions > 0 {
            let shown = mentions > 0 ? mentions : count
            let capped = shown > 9 ? "9+" : "\(shown)"
            Text(mentions > 0 ? "@\(capped)" : capped).font(Theme.font(12, 700)).foregroundStyle(Theme.onAccent).lineLimit(1)
                .padding(.horizontal, 6).frame(minWidth: 20, minHeight: 20).background(Theme.accent, in: Capsule())
                .accessibilityLabel(mentions > 0 ? trn(mentions, "{count} mention", "{count} mentions") : trn(count, "{count} unread", "{count} unread"))
        }
    }
}

// The open thread or chain, over its chat, which stays where it was.
struct ThreadPages: ViewModifier {
    let server: JoinedServer
    let connection: ServerConnection
    var channel: Channel?
    var conversation: Conversation?
    let pinned: (String) -> Bool
    let can: (Message, String?) -> MessageCan

    func body(content: Content) -> some View {
        let chain = (channel?.id ?? conversation?.id).flatMap(connection.openChain)
        let thread = channel == nil ? nil : connection.thread
        ZStack {
            content.accessibilityHidden(chain != nil || thread != nil)
            if let chain { page(chain, chained: true) { connection.chain = nil } }
            if let thread { page(thread, chained: false) { connection.thread = nil } }
        }
        .animation(.easeOut(duration: 0.25), value: chain?.summary.threadId)
        .animation(.easeOut(duration: 0.25), value: thread?.summary.threadId)
        .onChange(of: chain != nil || thread != nil) { _, covered in
            if covered { UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) }
        }
    }

    private func page(_ open: OpenThread, chained: Bool, _ close: @escaping () -> Void) -> some View {
        ThreadScreen(server: server, connection: connection, channel: channel, conversation: conversation, open: open, chained: chained, pinned: pinned, can: can, close: close)
            .swipeBack(anywhere: true, close).transition(.page)
    }
}

// The message it hangs off, then its replies, then the composer.
struct ThreadScreen: View {
    let server: JoinedServer
    let connection: ServerConnection
    let channel: Channel?
    let conversation: Conversation?
    let open: OpenThread
    let chained: Bool
    let pinned: (String) -> Bool
    let can: (Message, String?) -> MessageCan
    let close: () -> Void
    @Environment(Shell.self) private var shell
    @State private var held: HeldMessage?
    @State private var jump: String?
    @State private var statusMenu = false

    private var id: String { channel?.id ?? conversation?.id ?? "" }
    private var key: String { "\(id)/\(open.summary.threadId)" }
    private func may(_ permission: String) -> Bool { connection.may(id, permission) }
    private var mayModerate: Bool { !chained && (open.summary.createdBy == connection.me || may("manage_messages")) }

    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: 0) {
                header
                if !chained, let palette = channel?.tags, !palette.isEmpty, open.gone == nil {
                    let picked = open.summary.tags ?? []
                    TagRow(palette: palette, picked: Set(picked), toggle: mayModerate ? { id in connection.setThreadTags(picked.contains(id) ? picked.filter { $0 != id } : picked + [id]) } : nil)
                }
            }
            .background(Theme.bg.ignoresSafeArea(edges: .top))
            ConnectionNotice(connection: connection)
            Group {
                if let gone = open.gone {
                    VStack(spacing: 16) {
                        Text(gone).font(Theme.font(15)).lineSpacing(6).foregroundStyle(Theme.muted).multilineTextAlignment(.center).onPill()
                        GrytButton(title: tr("Back to the conversation"), tone: .neutral, action: close)
                    }
                    .padding(32).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let error = open.error {
                    Text(error).font(Theme.font(15)).foregroundStyle(Theme.dangerText).multilineTextAlignment(.center).onPill().padding(32).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if open.loading {
                    ProgressView().tint(Theme.muted).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    list
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 0) {
                    if open.gone == nil {
                        if let offered { offer(offered) }
                        if open.summary.takesReplies {
                            TypingLine(label: connection.threadTyping?.threadId == open.summary.threadId ? connection.threadTyping?.label : nil)
                            let box = chained ? ChainBox(key: key, newest: newest) : nil
                            if let conversation { DmComposer(server: server, connection: connection, conversation: conversation, chain: box) }
                            else if let channel, connection.canWrite(channel, key: key) { Composer(server: server, connection: connection, channel: channel, threadId: chained ? nil : open.summary.threadId, chain: box).id(key) } else { ReadOnlyLine() }
                        } else {
                            Text(tr("This thread is closed, so you can’t reply to it. Nothing is deleted, and the author or a moderator can open it again."))
                                .font(Theme.font(13)).foregroundStyle(Theme.muted).multilineTextAlignment(.center).padding(.horizontal, 24).padding(.vertical, 12).background(Theme.bg.ignoresSafeArea(edges: .bottom))
                        }
                    }
                }
            }
        }
        .chatGround()
        .modifier(HoldMenu(held: $held, connection: connection, pinned: pinned) { m in
            if chained { return can(m, key) }
            var can = connection.can(m, in: id, key: key)
            if m.messageId == open.root?.messageId { (can.reply, can.delete) = (nil, nil) }
            return can
        })
        .confirmationDialog(open.summary.title ?? tr("Thread"), isPresented: $statusMenu, titleVisibility: .visible) {
            if open.summary.status == "open" || open.summary.status == nil {
                Button(tr("Mark solved")) { connection.setThreadStatus("solved") }
            } else {
                Button(tr("Reopen")) { connection.setThreadStatus("open") }
            }
            if open.summary.status != "closed" { Button(tr("Close topic")) { connection.setThreadStatus("closed") } }
            Button(tr("Cancel"), role: .cancel) {}
        } message: {
            Text(tr("Nothing is deleted, and you can open it again."))
        }
    }

    // The newest reply from someone else, offered as the answer while the topic is open.
    private var offered: Message? {
        guard channel?.forum == true, mayModerate, open.summary.status == "open" else { return nil }
        return open.replies.last { $0.senderId != connection.me && $0.messageId != open.root?.messageId }
    }

    // One still on its way can't be answered yet.
    private var newest: String? { open.replies.last { $0.canReply && connection.acknowledged($0.messageId) }?.messageId ?? open.root?.messageId }

    private func offer(_ m: Message) -> some View {
        HStack(spacing: 12) {
            Text(m.nickname.flatMap { $0.isEmpty ? nil : trf("Did {name}’s reply answer it?", ["name": $0]) } ?? tr("Did the last reply answer it?"))
                .font(Theme.font(14)).lineSpacing(3).foregroundStyle(Theme.text).lineLimit(2).frame(maxWidth: .infinity, alignment: .leading)
            GrytButton(title: tr("Mark solved"), size: .small, icon: .checkBold) { connection.setThreadStatus("solved", answer: m.messageId) }
        }
        .padding(.leading, 16).padding(.trailing, 10).padding(.vertical, 10)
        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 18))
        .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(Theme.border))
        .padding(.horizontal, 16).padding(.bottom, 8)
    }

    private var header: some View {
        HStack(spacing: 8) {
            Button(action: close) {
                IconView(.caretLeftBold, size: 20)
                    .frame(width: 40, height: 40).glass(in: Circle())
            }
            .buttonStyle(PressScale())
            .accessibilityLabel(tr("Back to the conversation"))
            HStack(spacing: 10) {
                IconView(.chatsTeardropFill, size: 16, color: Theme.muted)
                    .frame(width: 32, height: 32)
                    .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 10))
                VStack(alignment: .leading, spacing: 0) {
                    EmojiText(open.summary.title ?? tr("Thread"), size: 17).font(Theme.font(17, 700)).foregroundStyle(Theme.text).lineLimit(1)
                    (Text(chained ? repliesLabel(open.summary.replies) : trf("Thread in #{channel}", ["channel": channel?.name ?? ""]))
                        + (open.summary.status == "solved" ? Text(" · \(tr("Solved"))").foregroundColor(Theme.success).fontWeight(.semibold) : Text(""))
                        + Text(open.summary.takesReplies ? "" : " · \(tr("Closed"))"))
                        .font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .accessibilityElement(children: .combine)
            if mayModerate && open.gone == nil {
                Button { statusMenu = true } label: {
                    IconView(.dotsThreeVerticalBold, size: 20).frame(width: 40, height: 40).glass(in: Circle())
                }
                .buttonStyle(PressScale())
                .accessibilityLabel(tr("More for this topic"))
            }
        }
        .padding(.top, 4).padding(.bottom, 8).padding(.leading, 8).padding(.trailing, 16)
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
    }

    private func row(_ raw: Message, _ place: ChatLayout.Place, parent: Message? = nil, replies: Bool = true) -> some View {
        let show = { (m: Message) in conversation.map { connection.shown(m, in: $0) } ?? m }
        let message = show(raw)
        return MessageView(message: message, place: place, connection: connection, parent: parent.map(show), named: conversation == nil || conversation?.kind == "group", pinned: chained && pinned(message.messageId), threads: replies, answer: message.messageId == open.summary.answerMessageId, lit: jump == message.messageId,
                           jump: { jump = parent?.messageId },
                           reply: replies && message.canReply && connection.dmStates[message.messageId] == nil && may("send_messages") ? { connection.replying[key] = message } : nil) { held = $0 }.equatable()
    }

    private var list: some View {
        ScrollViewReader { proxy in
            ScrollView {
                let replies = connection.unblocked(open.replies)
                let places = ChatLayout.places(replies)
                let byId = Dictionary((replies + [open.root].compactMap { $0 }).map { ($0.messageId, $0) }) { first, _ in first }
                LazyVStack(alignment: .leading, spacing: 0) {
                    if open.hasOlder { ProgressView().tint(Theme.muted).frame(maxWidth: .infinity).padding(16).onAppear { connection.olderReplies() } }
                    Group {
                        if let root = open.root {
                            row(root, .alone, replies: chained)
                        } else {
                            Text(tr("The message this thread started from is gone.")).font(Theme.font(14)).foregroundStyle(Theme.muted).padding(16)
                        }
                    }
                    .padding(.vertical, 8)
                    .background(Theme.surface, in: RoundedRectangle(cornerRadius: 18))
                    .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(Theme.border))
                    .padding(.horizontal, 12)
                    if open.summary.replies > 0, !chained {
                        Text(repliesLabel(open.summary.replies)).font(Theme.font(12, 600)).foregroundStyle(Theme.muted).onPill().padding(.horizontal, 16).padding(.top, 12)
                    } else if replies.isEmpty, open.root != nil {
                        Text(tr("No replies yet. Start the conversation.")).font(Theme.font(14)).foregroundStyle(Theme.muted).onPill().padding(16)
                    }
                    ForEach(Array(replies.enumerated()), id: \.element.messageId) { index, message in
                        row(message, places[index], parent: message.replyTo.flatMap { byId[$0] })
                            .id(message.messageId)
                    }
                    Color.clear.frame(height: 12).id(ScrollViewProxy.end)
                }
                .padding(.top, 12)
            }
            .defaultScrollAnchor(.bottom)
            .modifier(KeepsEnd(atEnd: true) { proxy.scrollTo(ScrollViewProxy.end, anchor: .bottom) })
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: open.replies.last?.messageId) { _, last in
                if last != nil { proxy.toEnd() }
            }
            .modifier(Jumps(jump: $jump, proxy: proxy))
            .task(id: open.replies.contains { $0.messageId == shell.jumpTo?.message } ? shell.jumpTo : nil) {
                guard let to = shell.jumpTo, to.thread == open.summary.threadId, open.replies.contains(where: { $0.messageId == to.message }) else { return }
                try? await Task.sleep(for: .milliseconds(400))
                guard !Task.isCancelled else { return }
                (shell.jumpTo, jump) = (nil, to.message)
            }
        }
    }
}
