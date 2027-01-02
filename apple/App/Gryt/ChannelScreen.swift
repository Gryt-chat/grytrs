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
    @State private var held: HeldMessage?
    @State private var jump: String?
    @State private var deleting: Message?
    @State private var info = false
    @State private var searching = false
    @State private var top = false
    @State private var near = true
    @State private var far = false
    @State private var glide = Glide()
    @State private var posterGone = true

    private func may(_ permission: String) -> Bool { connection.may(channel.id, permission) }
    private func pinned(_ id: String) -> Bool { connection.pins[channel.id]?.contains { $0.messageId == id } == true }

    var body: some View {
        ZStack {
            if channel.readme == true {
                ReadmeScreen(server: server, connection: connection, channel: channel)
            } else if channel.forum == true {
                forumView
            } else {
                channelView
            }
        }
        .modifier(ThreadPages(server: server, connection: connection, channel: channel, pinned: pinned, can: allowed))
        .sheet(isPresented: Binding { connection.picking != nil } set: { if !$0 { connection.picking = nil } }) {
            EmojiPicker(connection: connection, quick: connection.quickReactions) { src in if let m = connection.picking { connection.react(m, src, record: true) } }
        }
        .task(id: channel.id) { connection.open(channel.id) }
        .onDisappear { connection.close(channel.id) }
    }

    private var forumView: some View {
        @Bindable var connection = connection
        return VStack(spacing: 0) {
            ChannelHeader(server: server, channel: channel, newTopic: may("send_messages") ? { shell.whenTermsAgreed { connection.composingTopic = true } } : nil) { pinsOpen = true }
            ConnectionNotice(connection: connection)
            ForumTopics(connection: connection, channel: channel)
            if let gate = connection.rights?.agreeFirst { AgreeFirstLine(connection: connection, gate: gate) } else if !may("send_messages") { ReadOnlyLine() }
        }
        .background(Theme.bg.ignoresSafeArea())
        .overlay { PinsSheet(pins: connection.pins[channel.id], open: $pinsOpen) { _ in } }
        .sheet(isPresented: $connection.composingTopic) { NewTopicSheet(connection: connection, palette: channel.tags ?? []) }
    }

    private var channelView: some View {
        VStack(spacing: 0) {
            ChannelHeader(server: server, channel: channel, poster: posterGone ? connection.poster(channel) : nil, openInfo: { info = true }) { pinsOpen = true }
                .modifier(AskPoster(channel: channel, server: server, connection: connection))
                .background(Theme.bg.ignoresSafeArea(edges: .top))
            ConnectionNotice(connection: connection)
            messages.frame(maxWidth: .infinity, maxHeight: .infinity).safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 0) {
                    TypingLine(label: connection.typing?.conversationId == channel.id ? connection.typing?.label : nil)
                    if let gate = connection.rights?.agreeFirst { AgreeFirstLine(connection: connection, gate: gate) } else if connection.canWrite(channel, key: channel.id) { Composer(server: server, connection: connection, channel: channel) } else { ReadOnlyLine() }
                }
            }
        }
        .chatGround()
        .overlay { PinsSheet(pins: connection.pins[channel.id], open: $pinsOpen) { id in connection.jumpTo(channel.id, id) { jump = $0 } } }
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
            case "missing": shell.show(tr("That message isn’t there any more"))
            default: shell.show(tr("That message is further back than what’s loaded"))
            }
        }
        .modifier(HoldMenu(held: $held, connection: connection, pinned: pinned) { allowed($0) })
        .alert(tr("Delete message?"), isPresented: Binding { deleting != nil } set: { if !$0 { deleting = nil } }, presenting: deleting) { m in
            Button(tr("Delete"), role: .destructive) { connection.delete(m) }
            Button(tr("Cancel"), role: .cancel) {}
        } message: { m in
            Text(trn(connection.threads[m.messageId]?.replies ?? 0, "This deletes the message and the {count} reply in its thread. You can’t undo it.", "This deletes the message and the {count} replies in its thread. You can’t undo it."))
        }
        .onChange(of: pinsOpen) { _, covered in
            if covered { UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) }
        }
    }

    private func allowed(_ m: Message, _ key: String? = nil) -> MessageCan {
        var can = connection.can(m, in: channel.id, key: key)
        let ours = m.canReply && connection.acknowledged(m.messageId)
        can.thread = connection.threadItem(m) ?? (ours && connection.chain == nil && may("send_messages") ? (tr("Start thread"), { connection.startThread(on: m) }) : nil)
        if ours, may("manage_messages") { can.pin = { connection.setPinned(m, $0) } }
        if let delete = can.delete { can.delete = { if (connection.threads[m.messageId]?.replies ?? 0) > 0 { deleting = m } else { delete() } } }
        return can
    }

    @ViewBuilder private var poster: some View {
        if let poster = connection.poster(channel) {
            PosterView(channel: channel, poster: poster, connection: connection).onAppear { posterGone = false }.onDisappear { posterGone = true }
        }
    }

    @ViewBuilder private var messages: some View {
        let list = connection.unblocked(connection.messages[channel.id] ?? [])
        let detached = connection.detached.contains(channel.id)
        if !connection.loaded.contains(channel.id) {
            ProgressView().tint(Theme.muted).frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if list.isEmpty {
            VStack(spacing: 0) {
                poster
                Text(may("send_messages") ? tr("No messages yet. Say something.") : tr("No messages yet."))
                    .font(Theme.font(15)).lineSpacing(6).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                    .onPill().padding(32).frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .padding(.top, 12)
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    let places = ChatLayout.places(list)
                    let byId = Dictionary(list.map { ($0.messageId, $0) }) { first, _ in first }
                    LazyVStack(alignment: .leading, spacing: 0) {
                        if !connection.hasOlder.contains(channel.id) { poster }
                        ForEach(Array(list.enumerated()), id: \.element.messageId) { index, message in
                            MessageView(message: message, place: places[index], connection: connection, parent: message.replyTo.flatMap { byId[$0] }, pinned: pinned(message.messageId), lit: jump == message.messageId,
                                    jump: { if let id = message.replyTo { connection.jumpTo(channel.id, id) { jump = $0 } } },
                                    reply: message.canReply && may("send_messages") ? { connection.replying[channel.id] = message } : nil) { held = $0 }.equatable()
                                .id(message.messageId)
                        }
                        Color.clear.frame(height: 12).id(ScrollViewProxy.end)
                    }
                    .padding(.top, 12)
                    .modifier(ListFrame(top: $top, near: $near, far: $far))
                    .background { GlideFinder(glide: glide) }
                }
                .coordinateSpace(.named(ListFrame.space))
                .defaultScrollAnchor(.bottom)
                .scrollDismissesKeyboard(.interactively)
                .modifier(ScrollDistance(top: $top, near: $near, far: $far))
                .modifier(KeepsEnd(atEnd: near) { proxy.scrollTo(ScrollViewProxy.end, anchor: .bottom) })
                // Asked again after each page, since a short one can leave the top still in reach.
                .onChange(of: top ? list.first?.messageId : nil) { _, first in
                    if first != nil, connection.hasOlder.contains(channel.id) { connection.ask(.history(.older, conversationId: channel.id)) }
                }
                .onChange(of: list.last?.messageId) { old, last in
                    guard last != nil else { return }
                    let mine = list.last?.senderId == connection.me
                    if detached, let old { return proxy.scrollTo(old, anchor: .bottom) }
                    if mine { glide.stop() }
                    if near || mine { return proxy.toEnd(glide: glide) }
                    connection.newBelow[channel.id, default: 0] += 1
                }
                .modifier(NeverBlank(glide: glide, proxy: proxy, elsewhere: detached || jump != nil || shell.jumpTo != nil))
                .task(id: "\(list.first?.messageId ?? "") \(list.last?.messageId ?? "")") { shell.fetchCards(connection, list) }
                .modifier(KeepsPlace(first: list.first?.messageId, has: { id in list.contains { $0.messageId == id } }, proxy: proxy))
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
                            glide.stop()
                            proxy.toEnd(animated: false, glide: glide)
                        } label: {
                            HStack(spacing: 8) {
                                IconView(.arrowDownBold, size: 16, color: Theme.text)
                                Text(tr("Jump to latest")).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                                if fresh > 0 { UnreadPill(count: fresh, mentions: 0) }
                            }
                            .padding(.horizontal, 16).frame(height: 40)
                            .background(Theme.surfaceRaised, in: Capsule()).overlay(Capsule().strokeBorder(Theme.border))
                            .shadow(color: .black.opacity(0.4), radius: 12, y: 8)
                        }
                        .buttonStyle(PressScale()).padding(.bottom, 8)
                        .accessibilityLabel(fresh > 0 ? trf("{count} new. Jump to latest", ["count": fresh]) : tr("Jump to latest"))
                    }
                }
                .modifier(Jumps(jump: $jump, proxy: proxy))
                .task(id: shell.jumpTo) {
                    guard let to = shell.jumpTo, to.conversation == channel.id else { return }
                    // Opening the chat scrolls to its end first.
                    try? await Task.sleep(for: .milliseconds(400))
                    guard shell.jumpTo == to else { return }
                    if let id = to.thread {
                        // Kept for the thread, which jumps to it once its replies are in.
                        guard let thread = connection.threads.values.first(where: { $0.threadId == id }) else { return shell.jumpTo = nil }
                        return connection.openThread(thread)
                    }
                    (shell.jumpTo, connection.thread, connection.chain) = (nil, nil, nil)
                    connection.jumpTo(channel.id, to.message) { jump = $0 }
                }
            }
        }
    }
}

struct ChannelHeader: View {
    @Environment(Shell.self) private var shell
    @Environment(\.twoPane) private var twoPane
    let server: JoinedServer
    let channel: Channel
    var poster: ChannelPoster? = nil
    var newTopic: (() -> Void)? = nil
    var openInfo: (() -> Void)? = nil
    var readme: ReadmeTools? = nil
    var openPins: (() -> Void)? = nil

    var body: some View {
        let strip = poster?.layout == "quiet" ? nil : poster
        let about = channel.description?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        HStack(spacing: 8) {
            if !twoPane {
                Button { shell.closeChannel() } label: {
                    IconView(.caretLeftBold, size: 20)
                        .frame(width: 40, height: 40).glass(in: Circle())
                }
                .buttonStyle(PressScale())
                .accessibilityLabel(tr("Back"))
            }
            HStack(spacing: 10) {
                ServerIcon(server: server, size: 32)
                VStack(alignment: .leading, spacing: 0) {
                    EmojiText(channel.name, size: 17).font(Theme.font(17, 700)).foregroundStyle(Theme.text).lineLimit(1)
                    if !about.isEmpty { EmojiText(about, size: 12.5).font(Theme.font(12.5)).foregroundStyle(strip == nil ? Theme.muted : Theme.text).lineLimit(1) }
                }
                Spacer(minLength: 0)
            }
            .modifier(PosterPlate(on: strip != nil))
            .contentShape(Rectangle())
            .onTapGesture { openInfo?() }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(openInfo == nil ? [] : .isButton)
            if let newTopic { NewTopicButton(action: newTopic) }
            readme
            if let openPins {
                Button(action: openPins) {
                    PinnedMessagesIcon(color: strip == nil ? Theme.muted : Theme.text).frame(width: 40, height: 40)
                        .background(Theme.surfaceRaised.opacity(strip == nil ? 0 : 0.88), in: Circle()).contentShape(Circle())
                }
                .buttonStyle(PressScale())
                .accessibilityLabel(tr("Pinned messages"))
            }
        }
        .modifier(PosterStrip(poster: strip))
        .animation(.easeOut(duration: 0.2), value: strip == nil)
        .padding(.top, 4)
        .padding(.bottom, 8)
        .padding(.leading, 8)
        .padding(.trailing, strip == nil ? 16 : 8)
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
        case .refused: (tr("This is not the same server"), true, false)
        case let .error(_, message): (message, true, false)
        case .ready where !connection.online: (tr("Reconnecting…"), false, true)
        default: nil
        }
    }
}

struct MessageRow: View {
    @Environment(Shell.self) private var shell
    @Environment(\.colorScheme) private var scheme
    let message: Message
    let showHeader: Bool
    let picture: URL?
    let mine: Bool
    let connection: ServerConnection
    var parent: Message?
    var pinned = false
    var thread: ThreadSummary?
    var answer = false
    var jump: (() -> Void)?

    var body: some View {
        let compact = shell.messageLayout == "compact"
        let right = mine && shell.ownSide == "right"
        let face = !compact
        HStack(alignment: .top, spacing: compact ? 0 : 12) {
            if face && !right { avatar }
            VStack(alignment: right ? .trailing : .leading, spacing: compact ? 2 : 0) {
                if answer { AnswerMark() }
                if message.replyTo != nil { ReplyStub(parent: parent, jump: jump) }
                if showHeader {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(compact ? name.uppercased() : name)
                            .font(Theme.font(compact ? 12.5 : 16, 700))
                            .tracking(compact ? 0.7 : 0)
                            .foregroundStyle(connection.nameColor(message.senderId, scheme) ?? Theme.text).lineLimit(1)
                            .onTapGesture(perform: openCard)
                        if message.bot == true { BotTag() }
                        if let time { Text(time).font(compact ? .system(size: 11, design: .monospaced) : Theme.font(13)).foregroundStyle(Theme.muted) }
                    }
                }
                let body = MessageText(message: message, host: connection.server.host, size: compact ? 16.5 : 16, lineSpacing: compact ? 8 : 6)
                let filesOnly = message.cardOnly || message.text.isEmpty && (message.files?.isEmpty == false || message.poll != nil || message.cards != nil)
                if !filesOnly {
                    body.multilineTextAlignment(right ? .trailing : .leading)
                }
                if let poll = message.poll {
                    PollCard(poll: poll) { connection.ask(.pollVote(conversationId: message.conversationId, messageId: message.messageId, choices: $0)) }
                }
                if let files = message.files, !files.isEmpty { Attachments(files: files, report: connection.can(message, in: message.conversationId).report) }
                if message.cards != nil { WebhookCards(message: message, connection: connection) }
                if let links = message.links, !links.isEmpty {
                    LinkCards(urls: links, message: message, mine: mine, connection: connection)
                }
                let marks = [pinned ? tr("pinned") : nil, message.edited == true ? tr("edited") : nil, message.sharedBy.map { _ in trf("shared by {name}", ["name": message.sharedName ?? tr("them")]) }].compactMap { $0 }
                if !marks.isEmpty { Text(verbatim: marks.joined(separator: " · ")).font(Theme.font(12)).foregroundStyle(Theme.muted).onPill() }
                if let r = message.reactions, !r.isEmpty {
                    let can = connection.may(message.conversationId, "add_reactions")
                    ReactionChips(reactions: r, toggle: can ? { connection.react(message, $0) } : nil, add: can ? { connection.pickEmoji(for: message) } : nil, emoji: connection.emojiPicture) { connection.picture(of: $0) }
                }
                if let thread { RepliesLine(thread: thread, connection: connection) }
            }
            .frame(maxWidth: .infinity, alignment: right ? .trailing : .leading)
            if face && right { avatar }
        }
        .padding(.horizontal, 16)
        .padding(.top, showHeader ? (compact ? 12 : 8) : 0)
        .padding(.bottom, 2)
        .accessibilityElement(children: .combine)
        .accessibilityAction(named: tr("Show card"), openCard)
    }

    @ViewBuilder private var avatar: some View {
        if showHeader { Avatar(size: 40, picture: picture, initial: message.initial).onTapGesture(perform: openCard) } else { Color.clear.frame(width: 40, height: 1) }
    }

    private func openCard() { shell.openCard(message.senderId, connection) }

    private var name: String { message.nickname ?? message.senderId ?? "" }
    private var time: String? { message.createdAt.map { MessageTimes.time(MessageTimes.date($0)) } }
}

// TS TypingLine: grows in over 160ms, three dots breathing on a 1240ms cycle.
struct TypingLine: View {
    let label: String?

    var body: some View {
        VStack(spacing: 0) {
            if let label {
                HStack(spacing: 8) {
                    TypingDots(color: UIColor(Theme.muted)).frame(width: 18, height: 4)
                    Text(verbatim: label).font(Theme.font(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                .padding(.horizontal, 10).padding(.vertical, 2).background(Theme.surface.opacity(0.94), in: Capsule()).frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16).padding(.bottom, 4)
                .transition(.opacity)
                .accessibilityElement(children: .ignore).accessibilityLabel(label)
            }
        }
        .clipped()
        .animation(.easeInOut(duration: 0.16), value: label == nil)
        .onChange(of: label) { _, now in if let now { AccessibilityNotification.Announcement(now).post() } }
    }
}

// Core Animation runs these by itself, where a TimelineView draws the line again every frame.
private struct TypingDots: UIViewRepresentable {
    let color: UIColor

    final class Dots: UIView {
        let dots = (0 ..< 3).map { i in UIView(frame: CGRect(x: 7 * i, y: 0, width: 4, height: 4)) }

        // Leaving the screen takes its animations away.
        override func didMoveToWindow() {
            guard window != nil else { return }
            for (i, dot) in dots.enumerated() {
                let from = Double(i) * 0.16, breath = CAKeyframeAnimation(keyPath: "opacity")
                breath.values = [0.3, 0.3, 1, 0.3, 0.3]
                breath.keyTimes = [0, from, from + 0.38, from + 0.76, 1.24].map { NSNumber(value: $0 / 1.24) }
                breath.timingFunctions = Array(repeating: CAMediaTimingFunction(controlPoints: 0.45, 0, 0.55, 1), count: 4)
                (breath.duration, breath.repeatCount, breath.isRemovedOnCompletion) = (1.24, .infinity, false)
                dot.layer.add(breath, forKey: "breath")
            }
        }
    }

    func makeUIView(context: Context) -> Dots {
        let view = Dots()
        for dot in view.dots {
            dot.layer.cornerRadius = 2
            view.addSubview(dot)
        }
        return view
    }

    func updateUIView(_ view: Dots, context: Context) { view.dots.forEach { $0.backgroundColor = color } }
}

struct Composer: View {
    @Environment(Shell.self) private var shell
    @Environment(\.scenePhase) private var phase
    @Environment(\.twoPane) private var twoPane
    let server: JoinedServer
    let connection: ServerConnection
    let channel: Channel
    var threadId: String?
    var chain: ChainBox?
    @State private var draft = ""
    @State private var staged: [StagedFile] = []
    @State private var uploading = false
    @State private var problem: String?
    @State private var choosingPhotos = false
    @State private var choosingCamera = false
    @State private var choosingFiles = false
    @State private var polling = false
    @State private var choosingEmoji = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var typedAt: Date?
    @State private var focused = false
    @State private var selection = NSRange(location: 0, length: 0)

    var body: some View {
        VStack(spacing: 8) {
            if focused { ComposerTools(text: $draft, selection: $selection, connection: connection, conversationId: channel.id).background(Theme.surface, in: RoundedRectangle(cornerRadius: 14)) }
            if let editing {
                ComposerContext(label: tr("Editing message"), quote: editing.quote, cancelLabel: tr("Stop editing"), cancel: stopEditing)
            } else if let parent = connection.replying[key] {
                ReplyBar(parent: parent, mine: parent.senderId == connection.me) { connection.replying[key] = nil }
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
                    ComposerField(text: $draft, selection: $selection, focused: $focused, label: placeholder, connection: connection)
                        .overlay(alignment: .leading) {
                            if draft.isEmpty { Text(placeholder).font(Theme.font(16)).foregroundStyle(Theme.muted).allowsHitTesting(false).accessibilityHidden(true) }
                        }
                        .padding(.horizontal, 8).padding(.vertical, 8)
                    Button { connection.ask(.emojiPicker); choosingEmoji = true } label: { IconView(.smileyFill, size: 24).frame(width: 36, height: 36).contentShape(Rectangle()) }
                        .buttonStyle(PressScale()).accessibilityLabel(tr("Emoji"))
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
                        .accessibilityLabel(editing != nil ? tr("Save") : uploading ? tr("Sending") : tr("Send"))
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
        .composerGround(editing != nil || connection.replying[key] != nil, middle: 8 + (twoPane && !focused ? TabBar.space : 0) + 24)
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
            if picked.count < incoming.files.count { problem = tr("Couldn’t read that file.") }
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
                if let shot = stagedShot(image) { staged = Array((staged + [shot]).prefix(maxAttachments)) } else { problem = tr("Couldn’t read that picture.") }
            }
            .ignoresSafeArea()
        }
        .sheet(isPresented: $choosingEmoji) {
            EmojiPicker(connection: connection, title: msg("Emoji")) { emoji in
                var next = ComposerEdit(text: draft, selection: selection)
                next.replace(selection, with: emoji)
                (draft, selection, focused) = (next.text, next.selection, true)
            }
        }
        .sheet(isPresented: $polling) { PollSheet(roles: connection.pollRoles ?? [], post: { connection.ask($0) }, conversationId: channel.id) }
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            let urls = (try? result.get()) ?? []
            staged = Array((staged + urls.prefix(room).compactMap { stagedFile($0) }).prefix(maxAttachments))
        }
    }

    private func openCamera() {
        guard UIImagePickerController.isSourceTypeAvailable(.camera) else { return problem = tr("There’s no camera on this device.") }
        if [.denied, .restricted].contains(AVCaptureDevice.authorizationStatus(for: .video)) {
            return problem = tr("Camera access is off for Gryt. Turn it on in Settings.")
        }
        choosingCamera = true
    }

    private var room: Int { max(maxAttachments - staged.count, 0) }

    @ViewBuilder private var add: some View {
        let label = IconView(.plusBold, size: 18, color: Theme.text).frame(width: 36, height: 36).background(Theme.surfaceRaised, in: Circle())
        if room == 0 || uploading {
            Button { shell.show(uploading ? tr("Still sending the last files") : trf("You can send up to {count} files at once", ["count": maxAttachments])) } label: { label }
                .accessibilityLabel(tr("Add a picture or a file"))
        } else {
            Menu {
                Button(tr("Camera")) { problem = nil; openCamera() }
                Button(tr("Photos")) { problem = nil; choosingPhotos = true }
                Button(tr("Files")) { problem = nil; choosingFiles = true }
                if threadId == nil, chain == nil, connection.pollRoles != nil, connection.may(channel.id, "send_messages") {
                    Button(tr("Poll")) { problem = nil; shell.whenTermsAgreed { polling = true } }
                }
            } label: { label }
            .accessibilityLabel(tr("Add a picture or a file"))
        }
    }

    private func stage(_ items: [PhotosPickerItem]) async {
        var picked: [StagedFile] = []
        for item in items { if let file = await stagedPhoto(item) { picked.append(file) } else { problem = tr("Couldn’t read that file.") } }
        staged = Array((staged + picked).prefix(maxAttachments))
    }

    private func trimmed(_ text: String) -> String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var editing: Message? { connection.editing[key] }
    private var key: String { chain?.key ?? threadId.map { "\(channel.id)/\($0)" } ?? channel.id }
    private var placeholder: String { editing != nil ? tr("Edit your message") : key != channel.id ? tr("Reply in thread") : trf("Message #{channel}", ["channel": channel.name.replacing(/:[A-Za-z0-9_]+:\s*/, with: "")]) }

    private var draftKey: String? {
        guard let me = connection.me else { return nil }
        let parts = [server.host, me, channel.id, threadId ?? chain?.key ?? ""]
        return "gryt.draft." + parts.map { "\($0.utf8.count):\($0)" }.joined()
    }

    private func restoreDraft() {
        guard let draftKey else { (draft, staged) = ("", []); return }
        let saved = ChannelDraft.read(draftKey)
        draft = saved?.text ?? ""
        staged = saved?.files.compactMap { $0.restore() } ?? []
        if staged.count < (saved?.files.count ?? 0) { problem = tr("Some draft attachments are no longer available.") }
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
            return shell.show(trf("{name} isn’t connected", ["name": server.name]), tr("Your message is still in the box. Send it again once the server is back."))
        }
        if let editing {
            connection.edit(editing, trimmed(draft))
            return stopEditing()
        }
        shell.whenTermsAgreed(post)
    }

    private func post() {
        let replyTo = connection.replying[key]?.messageId ?? chain?.newest
        if staged.isEmpty {
            connection.send(trimmed(draft), to: channel.id, replyTo: replyTo, threadId: threadId)
            (draft, connection.replying[key]) = ("", nil)
            keepDraft()
        } else {
            guard let draftKey, connection.pendingDrafts[channel.id] == nil else {
                return shell.show(tr("Still sending files"), tr("Wait for the previous upload to finish."))
            }
            keepDraft()
            connection.pendingDrafts[channel.id] = draftKey
            (uploading, problem) = (true, nil)
            connection.send(trimmed(draft), to: channel.id, files: staged.map(\.file), replyTo: replyTo, threadId: threadId)
        }
    }
}

extension Message {
    // A webhook with no picture shows its first letter, since it's nobody with an owl.
    var initial: String? { bot == true ? nickname?.first.map { $0.uppercased() } : nil }
}

extension String {
    var withoutMentionMarkup: String { replacingOccurrences(of: #"\[([^\]]+)\]\(mention:[^)]*\)"#, with: "$1", options: .regularExpression) }
}

@available(iOS 18, *)
private extension ScrollGeometry {
    // How much of the list is out of sight under the message box. The container is already without what the box and keyboard cover.
    var below: CGFloat { contentSize.height - contentOffset.y - contentInsets.top - containerSize.height }
}

// TS NEAR_BOTTOM, FAR_SCREENS and the top trigger: follow new messages, offer Jump to latest, load older.
private struct ScrollDistance: ViewModifier {
    @Binding var top: Bool
    @Binding var near: Bool
    @Binding var far: Bool

    func body(content: Content) -> some View {
        if #available(iOS 18, *) {
            content.onScrollGeometryChange(for: [Bool].self) { g in
                return [g.below < 120, g.below > g.containerSize.height * 2, g.contentOffset.y + g.contentInsets.top < g.containerSize.height]
            } action: { _, now in
                (near, far, top) = (now[0], now[1], now[2])
            }
        } else {
            content
        }
    }
}

// Older messages land above the one that was on top, which stays where it was. From iOS 18 the list does that itself.
struct KeepsPlace: ViewModifier {
    let first: String?
    let has: (String) -> Bool
    let proxy: ScrollViewProxy

    func body(content: Content) -> some View {
        if #available(iOS 18, *) {
            content
        } else {
            content.onChange(of: first) { old, new in
                if let old, old != new, has(old) { proxy.scrollTo(old, anchor: .top) }
            }
        }
    }
}

// A lazy list can open, or be left by a row that shrank, past its last message, with nothing on screen until it's touched.
struct NeverBlank: ViewModifier {
    let glide: Glide
    let proxy: ScrollViewProxy
    let elsewhere: Bool

    func body(content: Content) -> some View {
        watched(content).task {
            for wait in [60, 250, 600] {
                try? await Task.sleep(for: .milliseconds(wait))
                if Task.isCancelled || elsewhere || glide.touched { return }
                proxy.scrollTo(ScrollViewProxy.end, anchor: .bottom)
                glide.nudge()
            }
        }
    }

    @ViewBuilder private func watched(_ content: Content) -> some View {
        if #available(iOS 18, *) {
            content.onScrollGeometryChange(for: Bool.self) { g in
                g.contentOffset.y > -g.contentInsets.top && g.below < -40
            } action: { _, past in
                guard past, !glide.moving else { return }
                Task {
                    try? await Task.sleep(for: .milliseconds(120))
                    if !glide.moving, glide.past { proxy.scrollTo(ScrollViewProxy.end, anchor: .bottom); glide.nudge() }
                }
            }
        } else { content }
    }
}

struct Spot: Equatable {
    let conversation, message: String
    var thread: String?
}

// Scrolls to a message and lights it up for a moment.
struct Jumps: ViewModifier {
    @Binding var jump: String?
    let proxy: ScrollViewProxy

    func body(content: Content) -> some View {
        content.task(id: jump) {
            guard let id = jump else { return }
            withAnimation { proxy.scrollTo(id, anchor: .center) }
            // Undrawn rows are estimated, so a second pass lands it.
            try? await Task.sleep(for: .milliseconds(400))
            guard !Task.isCancelled else { return }
            withAnimation { proxy.scrollTo(id, anchor: .center) }
            try? await Task.sleep(for: .seconds(1.6))
            if jump == id { jump = nil }
        }
    }
}

extension ScrollViewProxy {
    static let end = "end"

    // The new row has its height a frame later. Undrawn rows are estimated and can leave the list past its end, so a second pass lands it.
    @MainActor func toEnd(animated: Bool = true, glide: Glide? = nil) {
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(50))
            withAnimation(animated ? .easeOut(duration: 0.2) : nil) { scrollTo(Self.end, anchor: .bottom) }
            try? await Task.sleep(for: .milliseconds(300))
            if glide?.moving == true { return }
            scrollTo(Self.end, anchor: .bottom)
        }
    }
}

// The newest message stays in view when the keyboard or a taller message box covers more of the list.
struct KeepsEnd: ViewModifier {
    private struct Covered: Equatable { let room, below: CGFloat }
    let atEnd: Bool
    let scroll: () -> Void

    private func follow() {
        // The box has moved a frame later; scrolling before that stops short.
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(30))
            withAnimation(.easeOut(duration: 0.25), scroll)
        }
    }

    func body(content: Content) -> some View {
        if #available(iOS 18, *) {
            content.onScrollGeometryChange(for: Covered.self) { g in
                Covered(room: g.containerSize.height, below: g.below)
            } action: { old, now in
                if now.room < old.room, old.below < 120 { follow() }
            }
        } else {
            content.onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillShowNotification)) { _ in if atEnd { follow() } }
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
