import AVFoundation
import Gryt
import PhotosUI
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
    @State private var deleting: Message?
    @State private var info = false
    @State private var searching = false
    @State private var top = false
    @State private var near = true
    @State private var far = false
    @State private var moving = false
    @State private var parked: String?

    private func may(_ permission: String) -> Bool { connection.may(channel.id, permission) }

    // The channel's list stays out of the hierarchy while a thread is open.
    var body: some View {
        ZStack {
            if let open = connection.thread {
                ThreadScreen(server: server, connection: connection, channel: channel, open: open).transition(.move(edge: .trailing))
            } else if channel.forum == true {
                forumView
            } else {
                channelView
            }
        }
        .animation(.easeOut(duration: 0.2), value: connection.thread?.summary.threadId)
        .sheet(isPresented: Binding { connection.picking != nil } set: { if !$0 { connection.picking = nil } }) {
            EmojiPicker(connection: connection) { src in if let m = connection.picking { connection.react(m, src, record: true) } }
        }
        .task(id: channel.id) { connection.open(channel.id) }
        .onDisappear { connection.close(channel.id) }
    }

    private var forumView: some View {
        @Bindable var connection = connection
        return VStack(spacing: 0) {
            ChannelHeader(server: server, channel: channel, newTopic: may("send_messages") ? { connection.composingTopic = true } : nil) { pinsOpen = true }
            ConnectionNotice(connection: connection)
            ForumTopics(connection: connection, channel: channel)
            if !may("send_messages") {
                Text("You can read here, but not post.").font(Theme.font(15)).foregroundStyle(Theme.muted).multilineTextAlignment(.center).padding(12)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .overlay { PinsDrawer(pins: connection.pins[channel.id], open: $pinsOpen) { _ in } }
        .sheet(isPresented: $connection.composingTopic) { NewTopicSheet(connection: connection, palette: channel.tags ?? []) }
    }

    private var channelView: some View {
        VStack(spacing: 0) {
            ChannelHeader(server: server, channel: channel, openInfo: { info = true }) { pinsOpen = true }
            ConnectionNotice(connection: connection)
            messages
            TypingLine(label: connection.typing?.conversationId == channel.id ? connection.typing?.label : nil)
            Composer(server: server, connection: connection, channel: channel)
        }
        .background(Theme.bg.ignoresSafeArea())
        .overlay { PinsDrawer(pins: connection.pins[channel.id], open: $pinsOpen) { id in connection.jumpTo(channel.id, id) { jump = $0 } } }
        .sheet(isPresented: $info) {
            ChannelSheet(channel: channel, pins: { pinsOpen = true }, search: { searching = true },
                         notifications: { connection.notifyFromChannel = true; connection.ask(.notifyMenu(conversationId: channel.id)) },
                         markRead: { connection.markRead(channel.id) })
        }
        .fullScreenCover(isPresented: $searching) {
            ChannelSearch(connection: connection, channel: channel) { id in
                connection.jumpTo(channel.id, id) { jump = $0 }
            }
        }
        .modifier(NotifyMenuDialog(connection: connection, fromChannel: true))
        .onChange(of: connection.openedAt) { _, at in
            guard let at else { return }
            connection.openedAt = nil
            switch at.result {
            case "window": jump = at.messageId
            case "missing": shell.show("That message isn’t there any more")
            default: shell.show("That message is further back than what’s loaded")
            }
        }
        .overlay {
            if let held {
                let ours = held.canReply && connection.acknowledged(held.messageId)
                let mine = held.senderId == connection.me
                let thread = connection.threads[held.messageId]
                MessageActions(message: held, picture: connection.picture(of: held.senderId), pinned: connection.pins[channel.id]?.contains { $0.messageId == held.messageId } == true,
                               reply: held.canReply && may("send_messages") ? { connection.replying[channel.id] = held } : nil,
                               thread: !ours ? nil : thread.map { t in (t.replies > 0 ? "Open thread (\(t.replies))" : "Open thread", { connection.openThread(t) }) }
                                   ?? (may("send_messages") ? ("Start thread", { connection.startThread(on: held) }) : nil),
                               edit: ours && mine && !held.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && held.sealedNote == nil && may("edit_own_messages")
                                   ? { (connection.replying[channel.id], connection.editing[channel.id]) = (nil, held) } : nil,
                               report: ours && !mine && may("report_messages") ? { connection.report(held) } : nil,
                               delete: ours && mine && may("delete_own_messages") ? { if (thread?.replies ?? 0) > 0 { deleting = held } else { connection.delete(held) } } : nil,
                               close: { self.held = nil },
                               setPinned: ours && may("manage_messages") ? { connection.setPinned(held, $0) } : nil,
                               quick: connection.quickReactions,
                               react: ours && may("add_reactions") ? { connection.react(held, $0, record: true) } : nil,
                               more: ours && may("add_reactions") ? { connection.pickEmoji(for: held) } : nil, emoji: connection.emojiPicture)
            }
        }
        .animation(.easeOut(duration: 0.15), value: held?.messageId)
        .confirmationDialog("Delete message?", isPresented: Binding { deleting != nil } set: { if !$0 { deleting = nil } }, titleVisibility: .visible, presenting: deleting) { m in
            Button("Delete", role: .destructive) { connection.delete(m) }
            Button("Cancel", role: .cancel) {}
        } message: { m in
            Text("This deletes the message and the \(repliesLabel(connection.threads[m.messageId]?.replies ?? 0)) in its thread. You can’t undo it.")
        }
        .onChange(of: pinsOpen || held != nil) { _, covered in
            if covered { UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) }
        }
    }

    @ViewBuilder private var messages: some View {
        let list = connection.messages[channel.id] ?? []
        let detached = connection.detached.contains(channel.id)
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
                    let byId = Dictionary(list.map { ($0.messageId, $0) }) { first, _ in first }
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(list.enumerated()), id: \.element.messageId) { index, message in
                            if let day = rows[index].day { DayDivider(label: day) }
                            MessageRow(message: message, showHeader: rows[index].header, picture: connection.picture(of: message.senderId), mine: message.senderId == connection.me, connection: connection,
                                       parent: message.replyTo.flatMap { byId[$0] }) { if let id = message.replyTo { connection.jumpTo(channel.id, id) { jump = $0 } } }
                                .modifier(SwipeToReply(enabled: message.canReply && may("send_messages")) { connection.replying[channel.id] = message })
                                .background(jump == message.messageId ? Theme.accent.opacity(0.15) : .clear)
                                .contentShape(Rectangle())
                                .onLongPressGesture { held = message }
                                .accessibilityAction(named: "Actions") { held = message }
                                .id(message.messageId)
                        }
                    }
                    .padding(.vertical, 12)
                    .modifier(ListFrame(top: $top, near: $near, far: $far))
                }
                .coordinateSpace(.named(ListFrame.space))
                .defaultScrollAnchor(.bottom)
                .scrollDismissesKeyboard(.interactively)
                .modifier(ScrollDistance(top: $top, near: $near, far: $far, moving: $moving))
                .onChange(of: top) { _, top in
                    if top && connection.hasOlder.contains(channel.id) { connection.ask(.history(.older, conversationId: channel.id)) }
                }
                .onChange(of: list.last?.messageId) { old, last in
                    guard let last else { return }
                    if detached, let old { return proxy.scrollTo(old, anchor: .bottom) }
                    if near { return withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo(last, anchor: .bottom) } }
                    connection.newBelow[channel.id, default: 0] += 1
                }
                .onChange(of: list.first?.messageId) { old, _ in
                    guard let old, list.dropFirst().contains(where: { $0.messageId == old }) else { return }
                    if moving { parked = old } else { proxy.scrollTo(old, anchor: .top) }
                }
                .onChange(of: moving) { _, moving in
                    guard !moving, let id = parked else { return }
                    parked = nil
                    proxy.scrollTo(id, anchor: .top)
                }
                .onChange(of: near) { _, near in
                    if near && detached { connection.ask(.history(.newer, conversationId: channel.id)) }
                    if near && !detached { connection.newBelow[channel.id] = nil }
                }
                .overlay(alignment: .top) {
                    if top && connection.hasOlder.contains(channel.id) { ProgressView().tint(Theme.muted).padding(12) }
                }
                .overlay(alignment: .bottom) {
                    let fresh = connection.newBelow[channel.id] ?? 0
                    if detached || far || fresh > 0 {
                        Button {
                            connection.toPresent(channel.id)
                            guard let last = list.last?.messageId else { return }
                            proxy.scrollTo(last, anchor: .bottom)
                            // Lazy rows above are estimated until drawn, so the first pass can land short.
                            DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { proxy.scrollTo(last, anchor: .bottom) }
                        } label: {
                            HStack(spacing: 8) {
                                IconView(.arrowDownBold, size: 16, color: Theme.text)
                                Text("Jump to latest").font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                                if fresh > 0 { UnreadPill(count: fresh, mentions: 0) }
                            }
                            .padding(.horizontal, 16).frame(height: 40)
                            .background(Theme.surfaceRaised, in: Capsule()).overlay(Capsule().strokeBorder(Theme.border))
                            .shadow(color: .black.opacity(0.4), radius: 12, y: 8)
                        }
                        .buttonStyle(PressScale()).padding(.bottom, 8)
                        .accessibilityLabel(fresh > 0 ? "\(fresh) new. Jump to latest" : "Jump to latest")
                    }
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
    var newTopic: (() -> Void)? = nil
    var openInfo: (() -> Void)? = nil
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
                IconView(channel.forum == true ? .chatsTeardropFill : .hashBold, size: 16, color: Theme.muted)
                    .frame(width: 32, height: 32)
                    .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 10))
                VStack(alignment: .leading, spacing: 0) {
                    Text(channel.name).font(Theme.font(17, 700)).foregroundStyle(Theme.text).lineLimit(1)
                    Text(server.name).font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .contentShape(Rectangle())
            .onTapGesture { openInfo?() }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(openInfo == nil ? [] : .isButton)
            if let newTopic { NewTopicButton(action: newTopic) }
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
    @Environment(\.colorScheme) private var scheme
    let message: Message
    let showHeader: Bool
    var picture: URL?
    var mine = false
    var connection: ServerConnection?
    var parent: Message?
    var pinned = false
    var showsThread = true
    var answer = false
    var jump: (() -> Void)?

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
                    if answer {
                        HStack(spacing: 4) {
                            IconView(.checkBold, size: 12, color: Theme.success)
                            Text("The answer").font(Theme.font(12, 700)).foregroundStyle(Theme.success)
                        }
                    }
                    if message.replyTo != nil { ReplyStub(parent: parent, jump: jump) }
                    if showHeader {
                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            // Your own bubbles on the right carry only the time.
                            if !(bubbles && right) {
                                Text(compact ? name.uppercased() : name)
                                    .font(Theme.font(bubbles ? 13 : compact ? 12.5 : 16, bubbles ? 600 : 700))
                                    .tracking(compact ? 0.7 : 0)
                                    .foregroundStyle(nameColor ?? (bubbles ? Theme.muted : Theme.text)).lineLimit(1)
                                    .onTapGesture(perform: openCard)
                            }
                            if let time { Text(time).font(compact ? .system(size: 11, design: .monospaced) : Theme.font(13)).foregroundStyle(Theme.muted) }
                        }
                    }
                    let body = MessageText(message: message, host: connection?.server.host, size: compact ? 16.5 : 16, lineSpacing: compact ? 8 : 6)
                    let filesOnly = message.text.isEmpty && (message.files?.isEmpty == false || message.poll != nil)
                    if bubbles && !filesOnly {
                        body.padding(10)
                            .background(mine ? Theme.accent.opacity(0.2) : Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd + 10))
                            .padding(right ? .leading : .trailing, 40)
                    } else if !filesOnly {
                        body.multilineTextAlignment(right ? .trailing : .leading)
                    }
                    if let poll = message.poll {
                        PollCard(poll: poll) { connection?.ask(.pollVote(conversationId: message.conversationId, messageId: message.messageId, choices: $0)) }
                    }
                    if let files = message.files, !files.isEmpty { Attachments(files: files) }
                    if let connection, let links = message.links, !links.isEmpty {
                        LinkCards(urls: links, conversationId: message.conversationId, connection: connection)
                    }
                    let marks = [pinned || connection?.pins[message.conversationId]?.contains { $0.messageId == message.messageId } == true ? "pinned" : nil, message.edited == true ? "edited" : nil].compactMap { $0 }
                    if !marks.isEmpty { Text(verbatim: marks.joined(separator: " · ")).font(Theme.font(12)).foregroundStyle(Theme.muted) }
                    if let connection, let r = message.reactions, !r.isEmpty {
                        let can = connection.may(message.conversationId, "add_reactions")
                        ReactionChips(reactions: r, toggle: can ? { connection.react(message, $0) } : nil, add: can ? { connection.pickEmoji(for: message) } : nil, emoji: connection.emojiPicture) { connection.picture(of: $0) }
                    }
                    if showsThread, let connection, message.threadId == nil, let t = connection.threads[message.messageId], t.replies > 0 { RepliesLine(thread: t, connection: connection) }
                }
                .frame(maxWidth: .infinity, alignment: right ? .trailing : .leading)
                if face && right { avatar }
            }
            .padding(.horizontal, 16)
            .padding(.top, showHeader ? (compact ? 12 : 8) : 0)
            .padding(.bottom, 2)
            .accessibilityElement(children: .combine)
            .accessibilityAction(named: "Show card", openCard)
        }
    }

    @ViewBuilder private var avatar: some View {
        if showHeader { Avatar(size: 40, picture: picture).onTapGesture(perform: openCard) } else { Color.clear.frame(width: 40, height: 1) }
    }

    private func openCard() {
        guard let connection, let member = connection.members.first(where: { $0.id == message.senderId }) else { return }
        shell.card = CardOpen(host: connection.server.host, member: member)
    }

    private var name: String { message.nickname ?? message.senderId ?? "" }
    private var nameColor: Color? {
        let member = connection?.members.first { $0.id == message.senderId }
        return (scheme == .dark ? member?.color : member?.colorLight).flatMap(UIColor.init(hex:)).map(Color.init(uiColor:))
    }
    private var time: String? { message.createdAt.map { MessageTimes.time(MessageTimes.date($0)) } }
}

// TS TypingLine: grows in over 160ms, three dots breathing on a 1240ms cycle.
struct TypingLine: View {
    let label: String?

    var body: some View {
        VStack(spacing: 0) {
            if let label {
                HStack(spacing: 8) {
                    TimelineView(.animation) { t in
                        HStack(spacing: 3) {
                            ForEach(0 ..< 3, id: \.self) { i in Circle().fill(Theme.muted).frame(width: 4, height: 4).opacity(breath(t.date, delay: Double(i) * 0.16)) }
                        }
                    }
                    Text(verbatim: label).font(Theme.font(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16).padding(.bottom, 4)
                .transition(.opacity)
                .accessibilityElement(children: .ignore).accessibilityLabel(label)
            }
        }
        .clipped()
        .animation(.easeInOut(duration: 0.16), value: label == nil)
        .onChange(of: label) { _, now in if let now { AccessibilityNotification.Announcement(now).post() } }
    }

    private func breath(_ date: Date, delay: Double) -> Double {
        let p = date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 1.24) - delay
        guard p > 0, p < 0.76 else { return 0.3 }
        let x = p < 0.38 ? p / 0.38 : 2 - p / 0.38
        return 0.3 + 0.7 * (x < 0.5 ? 2 * x * x : 1 - pow(-2 * x + 2, 2) / 2)
    }
}

struct Composer: View {
    @Environment(Shell.self) private var shell
    @Environment(\.scenePhase) private var phase
    @Environment(\.twoPane) private var twoPane
    let server: JoinedServer
    let connection: ServerConnection
    let channel: Channel
    var threadId: String?
    @State private var draft = ""
    @State private var staged: [StagedFile] = []
    @State private var uploading = false
    @State private var problem: String?
    @State private var choosingPhotos = false
    @State private var choosingCamera = false
    @State private var choosingFiles = false
    @State private var polling = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var typedAt: Date?
    @State private var focused = false
    @State private var selection = NSRange(location: 0, length: 0)

    var body: some View {
        VStack(spacing: 8) {
            if focused { ComposerTools(text: $draft, selection: $selection, connection: connection, conversationId: channel.id) }
            if let editing {
                ComposerContext(icon: .pencilSimpleFill, label: "Editing message", quote: editing.quote, cancelLabel: "Stop editing", cancel: stopEditing)
            } else if let parent = connection.replying[key] {
                ReplyBar(parent: parent) { connection.replying[key] = nil }
            }
            VStack(spacing: 0) {
                if !staged.isEmpty {
                    StagedStrip(files: staged, busy: uploading) { gone in
                        if staged.count == 1 { problem = nil }
                        staged.removeAll { $0.id == gone.id }
                    }
                    Theme.border.frame(height: 1)
                }
                if let problem {
                    Text(verbatim: problem).font(Theme.font(12.5)).foregroundStyle(Theme.danger)
                        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 16).padding(.top, 8)
                }
                HStack(alignment: .bottom, spacing: 4) {
                    if editing == nil { add }
                    ComposerField(text: $draft, selection: $selection, focused: $focused, label: placeholder)
                        .overlay(alignment: .leading) {
                            if draft.isEmpty { Text(placeholder).font(Theme.font(16)).foregroundStyle(Theme.muted).allowsHitTesting(false).accessibilityHidden(true) }
                        }
                        .padding(.horizontal, 8).padding(.vertical, 8)
                    if !trimmed(draft).isEmpty || !staged.isEmpty {
                        Button(action: send) {
                            Group {
                                if editing != nil { IconView(.checkBold, size: 20, color: Theme.onAccent) } else if uploading { ProgressView().tint(Theme.onAccent) } else { IconView(.arrowUpBold, size: 18, color: Theme.onAccent) }
                            }
                            .frame(width: 32, height: 32)
                            .background(Theme.accent, in: Circle())
                        }
                        .buttonStyle(PressScale())
                        .padding(.bottom, 2)
                        .accessibilityLabel(editing != nil ? "Save" : uploading ? "Sending" : "Send")
                    }
                }
                .padding(6)
            }
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: staged.isEmpty ? 28 : 20))
            .overlay(RoundedRectangle(cornerRadius: staged.isEmpty ? 28 : 20).strokeBorder(Theme.border))
            .clipShape(RoundedRectangle(cornerRadius: staged.isEmpty ? 28 : 20))
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8 + (twoPane && !focused ? TabBar.space : 0))
        .disabled(uploading)
        .onChange(of: draftKey, initial: true) { _, _ in
            uploading = draftKey != nil && connection.pendingDrafts[channel.id] == draftKey
            if editing == nil { restoreDraft() }
        }
        .onChange(of: editing != nil) { _, active in
            if active { staged = [] }
        }
        .onChange(of: staged.map(\.id)) { _, _ in keepDraft() }
        .onChange(of: draft) { _, text in
            keepDraft()
            if !focused || trimmed(text).isEmpty { return stopTyping() }
            if typedAt.map({ Date().timeIntervalSince($0) >= 3 }) ?? true {
                typedAt = Date()
                connection.ask(.typing(conversationId: channel.id, threadId: threadId, typing: true))
            }
        }
        .onChange(of: focused) { _, on in if !on { stopTyping() } }
        .onChange(of: phase) { _, now in if now != .active { stopTyping() } }
        .onDisappear(perform: stopTyping)
        .onChange(of: connection.returned[key], initial: true) { _, text in
            if let text { (draft, connection.returned[key]) = (text, nil) }
        }
        .onChange(of: connection.shared[key], initial: true) { _, incoming in
            guard let incoming else { return }
            connection.shared[key] = nil
            if trimmed(draft).isEmpty, let text = incoming.text { draft = text }
            let picked = incoming.files.compactMap(stagedShared)
            if picked.count < incoming.files.count { problem = "Couldn’t read that file." }
            staged = Array((staged + picked).prefix(maxAttachments))
        }
        .onChange(of: connection.filesSent[channel.id]) { _, done in
            guard let done, uploading else { return }
            uploading = false
            if let error = done.error {
                problem = error
            } else {
                (draft, staged, connection.replying[key]) = ("", [], nil)
                keepDraft()
            }
        }
        .onChange(of: connection.replying[key]?.messageId) { _, id in
            if id != nil { focused = true }
        }
        .onChange(of: editing?.messageId, initial: true) { _, id in
            if id != nil, let editing {
                (draft, focused) = (editing.draft ?? editing.text, true)
                selection = NSRange(location: draft.utf16.count, length: 0)
            }
        }
        .photosPicker(isPresented: $choosingPhotos, selection: $photos, maxSelectionCount: room, matching: .any(of: [.images, .videos]), preferredItemEncoding: .compatible)
        .onChange(of: photos) { _, items in
            guard !items.isEmpty else { return }
            photos = []
            Task { await stage(items) }
        }
        .fullScreenCover(isPresented: $choosingCamera) {
            CameraPicker { image in
                choosingCamera = false
                guard let image else { return }
                if let shot = stagedShot(image) { staged = Array((staged + [shot]).prefix(maxAttachments)) } else { problem = "Couldn’t read that picture." }
            }
            .ignoresSafeArea()
        }
        .sheet(isPresented: $polling) { PollSheet(roles: connection.pollRoles ?? [], post: { connection.ask($0) }, conversationId: channel.id) }
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            let urls = (try? result.get()) ?? []
            staged = Array((staged + urls.prefix(room).compactMap { stagedFile($0) }).prefix(maxAttachments))
        }
    }

    private func openCamera() {
        guard UIImagePickerController.isSourceTypeAvailable(.camera) else { return problem = "There’s no camera on this device." }
        if [.denied, .restricted].contains(AVCaptureDevice.authorizationStatus(for: .video)) {
            return problem = "Camera access is off for Gryt. Turn it on in Settings."
        }
        choosingCamera = true
    }

    private var room: Int { max(maxAttachments - staged.count, 0) }

    @ViewBuilder private var add: some View {
        let label = IconView(.plusBold, size: 18, color: Theme.text).frame(width: 36, height: 36).background(Theme.surfaceRaised, in: Circle())
        if room == 0 || uploading {
            Button { shell.show(uploading ? "Still sending the last files" : "You can send up to \(maxAttachments) files at once") } label: { label }
                .accessibilityLabel("Add a picture or a file")
        } else {
            Menu {
                Button("Camera") { problem = nil; openCamera() }
                Button("Photos") { problem = nil; choosingPhotos = true }
                Button("Files") { problem = nil; choosingFiles = true }
                if threadId == nil, connection.pollRoles != nil, connection.may(channel.id, "send_messages") {
                    Button("Poll") { problem = nil; polling = true }
                }
            } label: { label }
            .accessibilityLabel("Add a picture or a file")
        }
    }

    private func stage(_ items: [PhotosPickerItem]) async {
        var picked: [StagedFile] = []
        for item in items { if let file = await stagedPhoto(item) { picked.append(file) } else { problem = "Couldn’t read that file." } }
        staged = Array((staged + picked).prefix(maxAttachments))
    }

    private func trimmed(_ text: String) -> String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var editing: Message? { connection.editing[key] }
    private var key: String { threadId.map { "\(channel.id)/\($0)" } ?? channel.id }
    private var placeholder: String { editing != nil ? "Edit your message" : threadId != nil ? "Reply in thread" : "Message #\(channel.name)" }

    private var draftKey: String? {
        guard let me = connection.me else { return nil }
        let parts = [server.host, me, channel.id, threadId ?? ""]
        return "gryt.draft." + parts.map { "\($0.utf8.count):\($0)" }.joined()
    }

    private func restoreDraft() {
        guard let draftKey else { (draft, staged) = ("", []); return }
        let saved = ChannelDraft.read(draftKey)
        draft = saved?.text ?? ""
        staged = saved?.files.compactMap { $0.restore() } ?? []
        if staged.count < (saved?.files.count ?? 0) { problem = "Some draft attachments are no longer available." }
    }

    private func keepDraft() {
        guard editing == nil, let draftKey else { return }
        ChannelDraft(text: draft, files: staged.map { ChannelDraft.File($0.file) }).save(draftKey)
    }

    private func stopEditing() {
        connection.editing[key] = nil
        restoreDraft()
    }

    private func stopTyping() {
        guard typedAt != nil else { return }
        typedAt = nil
        connection.ask(.typing(conversationId: channel.id, threadId: threadId, typing: false))
    }

    private func send() {
        guard !uploading else { return }
        stopTyping()
        guard connection.status == .ready, connection.online else {
            return shell.show("\(server.name) isn’t connected", "Your message is still in the box. Send it again once the server is back.")
        }
        if let editing {
            connection.edit(editing, trimmed(draft))
            return stopEditing()
        }
        let replyTo = connection.replying[key]?.messageId
        if staged.isEmpty {
            connection.send(trimmed(draft), to: channel.id, replyTo: replyTo, threadId: threadId)
            (draft, connection.replying[key]) = ("", nil)
            keepDraft()
        } else {
            guard let draftKey, connection.pendingDrafts[channel.id] == nil else {
                return shell.show("Still sending files", "Wait for the previous upload to finish.")
            }
            keepDraft()
            connection.pendingDrafts[channel.id] = draftKey
            (uploading, problem) = (true, nil)
            connection.send(trimmed(draft), to: channel.id, files: staged.map(\.file), replyTo: replyTo, threadId: threadId)
        }
    }
}

extension String {
    var withoutMentionMarkup: String { replacingOccurrences(of: #"\[([^\]]+)\]\(mention:[^)]*\)"#, with: "$1", options: .regularExpression) }
}

// TS NEAR_BOTTOM, FAR_SCREENS and the top trigger: follow new messages, offer Jump to latest, load older.
private struct ScrollDistance: ViewModifier {
    @Binding var top: Bool
    @Binding var near: Bool
    @Binding var far: Bool
    @Binding var moving: Bool

    func body(content: Content) -> some View {
        if #available(iOS 18, *) {
            // scrollTo is dropped while the list still flings or bounces, so the older-page jump waits for idle.
            content.onScrollPhaseChange { _, phase in moving = phase != .idle }
            .onScrollGeometryChange(for: [Bool].self) { g in
                let below = g.contentSize.height + g.contentInsets.bottom - g.contentOffset.y - g.containerSize.height
                return [below < 120, below > g.containerSize.height * 2, g.contentOffset.y + g.contentInsets.top < g.containerSize.height]
            } action: { _, now in
                (near, far, top) = (now[0], now[1], now[2])
            }
        } else {
            content
        }
    }
}

// iOS 17 has no onScrollGeometryChange, so the list measures itself against the scroll view instead.
private struct ListFrame: ViewModifier {
    static let space = "channel-list"
    @Binding var top: Bool
    @Binding var near: Bool
    @Binding var far: Bool

    func body(content: Content) -> some View {
        if #available(iOS 18, *) {
            content
        } else {
            content.onGeometryChange(for: [Bool].self) { g in
                let frame = g.frame(in: .named(Self.space)), height = g.bounds(of: .named(Self.space))?.height ?? 0
                return [frame.maxY - height < 120, frame.maxY - height > height * 2, frame.minY > -height]
            } action: { now in
                (near, far, top) = (now[0], now[1], now[2])
            }
        }
    }
}
