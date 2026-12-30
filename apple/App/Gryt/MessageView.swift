import Gryt
import SwiftUI

enum ChatLayout {
    // A pause this long gets its own time in the middle of the chat.
    static let pause: TimeInterval = 60 * 60

    struct Place: Equatable {
        // The day a message starts, and the time Bubbles shows above it when a new day or a long pause starts.
        var day: String?
        var time: String?
        let first: Bool
        let last: Bool

        static let alone = Place(first: true, last: true)
    }

    // Where each message sits in a run from one person.
    static func places(_ list: [Message], now: Date = .now) -> [Place] {
        let dates = list.map { MessageTimes.date($0.createdAt) }
        let fresh = list.indices.map { $0 == 0 || !Calendar.current.isDate(dates[$0 - 1], inSameDayAs: dates[$0]) }
        let starts = list.indices.map { fresh[$0] || list[$0 - 1].senderId != list[$0].senderId || dates[$0].timeIntervalSince(dates[$0 - 1]) > MessageTimes.groupWindow }
        return list.indices.map { i in
            let day = fresh[i] || dates[i].timeIntervalSince(dates[i - 1]) > pause ? MessageTimes.dayLabel(dates[i], now: now) : nil
            return Place(day: fresh[i] ? day : nil, time: day.map { "\($0) \(MessageTimes.time(dates[i]))" }, first: starts[i], last: i == list.count - 1 || starts[i + 1])
        }
    }
}

// One message in any chat, in the layout picked in Settings, with the day or time above it.
struct MessageView: View {
    @Environment(Shell.self) private var shell
    let message: Message
    let place: ChatLayout.Place
    let connection: ServerConnection
    var parent: Message?
    var named = true
    var pinned = false
    var threads = true
    var answer = false
    var lit = false
    var themes: (() -> Void)?
    var jump: (() -> Void)?
    var reply: (() -> Void)?
    let hold: (HeldMessage) -> Void

    var body: some View {
        let bubbles = shell.messageLayout == "bubbles"
        let mine = message.senderId == connection.me
        let picture = connection.picture(of: message.senderId) ?? message.senderPicture.flatMap(URL.init(string:))
        let discord = message.importedFrom != nil
        let state = connection.dmStates[message.messageId]
        VStack(alignment: .leading, spacing: 0) {
            if bubbles { if let time = place.time { DmTime(label: discord ? trf("{time} · Discord", ["time": time]) : time) } }
            else if let day = place.day { DayDivider(label: day, discord: discord) }
            Group {
                if message.senderId == "system" {
                    DmLine(message: message, me: connection.me) { themes?() }
                } else if bubbles {
                    BubbleRow(message: message, place: place, mine: mine, named: named, picture: picture, connection: connection, parent: parent, pinned: pinned, answer: answer, thread: thread, jump: jump, reply: reply) {
                        hold(HeldMessage(message: message, place: place, frame: $0))
                    }
                } else {
                    MessageRow(message: message, showHeader: place.first, picture: picture, mine: mine, connection: connection, parent: parent, pinned: pinned, thread: thread, answer: answer, jump: jump)
                        .modifier(SwipeToReply(enabled: reply != nil) { reply?() })
                }
            }
            .background { Theme.accent.opacity(lit ? 0.35 : 0).animation(lit ? .easeOut(duration: 0.2) : .easeOut(duration: 0.8), value: lit) }
            .contentShape(Rectangle())
            // A bubble is held by itself, so the space around it stays free for the chat's own hold.
            .modifier(HoldRow(enabled: !bubbles, hold: held))
            .accessibilityAction(named: tr("Actions"), held)
        }
        .opacity(state == .sending || state == .waiting ? 0.5 : 1)
        if case let .failed(code) = state {
            HStack(spacing: 8) {
                Text(sendFailure(code)).foregroundStyle(Theme.danger)
                Button(tr("Try again")) { connection.retrySend(message) }.font(Theme.font(13, 700)).foregroundStyle(Theme.text)
                Button(tr("Discard")) { connection.discardSend(message.messageId, in: message.conversationId) }.foregroundStyle(Theme.muted)
            }
            .font(Theme.font(13)).buttonStyle(.plain).onPill().padding(.leading, bubbles ? 16 : 68).padding(.trailing, bubbles ? 8 : 16).padding(.top, 4)
            .frame(maxWidth: .infinity, alignment: bubbles && shell.ownSide == "right" ? .trailing : .leading)
        }
    }

    private var thread: ThreadSummary? { threads && message.threadId == nil ? connection.threads[message.messageId].flatMap { $0.replies > 0 ? $0 : nil } : nil }
    private func held() { hold(HeldMessage(message: message, place: place)) }
}

// Its actions only ever act on what's compared here, so a new message somewhere else leaves the row alone. The system's lines open the theme as it is now.
extension MessageView: @MainActor Equatable {
    static func == (a: MessageView, b: MessageView) -> Bool {
        a.message.senderId != "system" && a.message == b.message && a.place == b.place && a.parent == b.parent && a.connection === b.connection
            && (a.named, a.pinned, a.threads, a.answer, a.lit, a.reply == nil) == (b.named, b.pinned, b.threads, b.answer, b.lit, b.reply == nil)
    }
}

private struct HoldRow: ViewModifier {
    let enabled: Bool
    let hold: () -> Void
    func body(content: Content) -> some View { if enabled { content.holds(hold) } else { content } }
}

struct AnswerMark: View {
    var body: some View {
        HStack(spacing: 4) {
            IconView(.checkBold, size: 12, color: Theme.success)
            Text(tr("The answer")).font(Theme.font(12, 700)).foregroundStyle(Theme.success)
        }
        .onPill()
    }
}

struct HeldMessage {
    let message: Message
    let place: ChatLayout.Place
    // Where the bubble was, for the menu that lifts it. Nil opens the plain menu.
    var frame: CGRect?
}

struct MessageCan {
    var reply, edit, report, delete: (() -> Void)?
    var thread: (label: String, run: () -> Void)?
    var pin: ((Bool) -> Void)?
    var react: ((String) -> Void)?
}

extension ServerConnection {
    // What you may do with a message anywhere. Each chat adds or takes away its own.
    func can(_ m: Message, in conversation: String, key: String? = nil) -> MessageCan {
        let key = key ?? conversation
        let mine = m.senderId == me
        var can = MessageCan()
        if m.canReply, may(conversation, "send_messages") { can.reply = { self.replying[key] = m } }
        guard m.canReply, acknowledged(m.messageId) else { return can }
        if mine, !m.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, m.sealed == nil, m.sealedNote == nil, may(conversation, "edit_own_messages") {
            can.edit = { (self.replying[key], self.editing[key]) = (nil, m) }
        }
        if !mine, may(conversation, "report_messages") { can.report = { self.report(m) } }
        if mine, may(conversation, "delete_own_messages") { can.delete = { self.delete(m) } }
        if may(conversation, "add_reactions") { can.react = { self.react(m, $0, record: true) } }
        return can
    }

    func nameColor(_ id: String?, _ scheme: ColorScheme) -> Color? {
        let member = id.flatMap { people[$0] }
        return (scheme == .dark ? member?.color : member?.colorLight).flatMap(UIColor.init(hex:)).map(Color.init(uiColor:))
    }
}

// The menu for a held message: lifted out of a blurred chat in Bubbles, a plain list in the other layouts.
struct HoldMenu: ViewModifier {
    @Environment(Shell.self) private var shell
    @Environment(\.colorScheme) private var scheme
    @Binding var held: HeldMessage?
    let connection: ServerConnection
    var pinned: (String) -> Bool = { _ in false }
    let can: (Message) -> MessageCan

    func body(content: Content) -> some View {
        content
            .overlay {
                if let held {
                    let m = held.message
                    let can = can(m)
                    let isPinned = pinned(m.messageId)
                    let close = { self.held = nil }
                    let pictures = (m.files ?? []).filter { $0.state == "image" }
                    let ofPictures = pictures.isEmpty ? [] : (pictures.count == 1 ? [DmAction(icon: .imageFill, label: tr("Copy image")) { shell.copyPicture(pictures[0]) }] : [])
                        + [DmAction(icon: .downloadSimpleFill, label: pictures.count == 1 ? tr("Save image") : trn(pictures.count, "Save {count} image", "Save {count} images")) { shell.savePictures(pictures) }]
                    if let frame = held.frame {
                        DmHoldMenu(held: DmHeld(message: m, place: held.place, frame: frame), connection: connection, actions: [
                            can.reply.map { DmAction(icon: .arrowBendUpLeftBold, label: tr("Reply"), run: $0) },
                            can.thread.map { DmAction(icon: .chatsTeardropFill, label: $0.label, run: $0.run) },
                            m.text.isEmpty ? nil : DmAction(icon: .copy, label: tr("Copy text")) { UIPasteboard.general.string = m.text },
                        ].compactMap { $0 } + ofPictures + [
                            can.pin.map { set in DmAction(icon: isPinned ? .pushPinSlashFill : .pushPinFill, label: isPinned ? tr("Unpin") : tr("Pin")) { set(!isPinned) } },
                            can.edit.map { DmAction(icon: .pencilSimpleFill, label: tr("Edit"), run: $0) },
                            can.report.map { DmAction(icon: .flagFill, label: tr("Report"), danger: true, run: $0) },
                            can.delete.map { DmAction(icon: .trashSimpleFill, label: tr("Delete"), danger: true, run: $0) },
                        ].compactMap { $0 }, react: can.react, more: { connection.pickEmoji(for: m) }, close: close)
                        .environment(\.dmLook, (shell.worn ?? Palette.shared.chat)?.look(scheme))
                        .transition(.opacity)
                        .id(m.messageId)
                    } else {
                        MessageActions(message: m, picture: connection.picture(of: m.senderId), pinned: isPinned,
                                       reply: can.reply, thread: can.thread, pictures: ofPictures, edit: can.edit, report: can.report, delete: can.delete, close: close, setPinned: can.pin,
                                       quick: connection.quickReactions, react: can.react, more: can.react == nil ? nil : { connection.pickEmoji(for: m) }, emoji: connection.emojiPicture)
                    }
                }
            }
            .animation(.easeOut(duration: 0.15), value: held?.message.messageId)
            .onChange(of: held != nil) { _, covered in
                if covered { UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) }
            }
    }
}
