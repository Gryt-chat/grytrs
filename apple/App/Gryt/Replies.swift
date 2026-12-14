import Gryt
import SwiftUI

private let replyAt: CGFloat = 64
private let maxPull: CGFloat = 96

extension Message {
    var canReply: Bool { senderId != "system" }
    var author: String { senderId == "system" ? "System" : nickname ?? senderId ?? "Someone" }
    func replying(_ to: String?, _ quote: String?) -> Message {
        var m = self
        (m.replyTo, m.quote) = (to, quote)
        return m
    }
    func marked(edited: Bool?, sealed: String? = nil, draft: String? = nil, imported: String? = nil) -> Message {
        var m = self
        (m.edited, m.sealed, m.draft, m.importedFrom) = (edited, sealed, draft, imported)
        return m
    }
    func named(_ name: String?) -> Message {
        Message(conversationId: conversationId, messageId: messageId, senderId: senderId, nickname: name, text: text, createdAt: createdAt).replying(replyTo, quote)
    }
}

struct ReplyPull {
    var accepted: Bool?
    var distance: CGFloat = 0

    mutating func update(start: CGFloat, translation: CGSize) {
        if accepted == nil {
            if start < 56 || abs(translation.height) > 12 || translation.width < -14 {
                accepted = false
            } else if translation.width > 14 {
                accepted = true
            }
        }
        if accepted == true { distance = min(max(translation.width, 0), maxPull) }
    }
}

// Drag a message right to reply, the quick version of hold, then Reply.
// Simultaneous so the list still scrolls; a drag that starts mostly vertical never moves the row.
struct SwipeToReply: ViewModifier {
    let enabled: Bool
    let onReply: () -> Void
    @GestureState(resetTransaction: Transaction(animation: .spring(response: 0.35, dampingFraction: 0.6)))
    private var pull = ReplyPull()

    private var dx: CGFloat { pull.distance }

    @ViewBuilder func body(content: Content) -> some View {
        if !enabled {
            content
        } else {
            content
                .offset(x: dx)
                .background(alignment: .leading) {
                    IconView(.arrowBendUpLeftBold, size: 18, color: Theme.text)
                        .frame(width: 32, height: 32)
                        .background(Theme.surfaceRaised, in: Circle())
                        .scaleEffect(dx >= replyAt ? 1 : 0.8)
                        .opacity(min(max((dx - 12) / (replyAt - 12), 0), 1))
                        .padding(.leading, 12)
                        .accessibilityHidden(true)
                }
                .simultaneousGesture(
                    DragGesture(minimumDistance: 12)
                        .updating($pull) { drag, state, _ in
                            state.update(start: drag.startLocation.x, translation: drag.translation)
                        }
                        .onEnded { drag in
                            if pull.accepted == true && drag.translation.width >= replyAt { onReply() }
                        }
                )
        }
    }
}

// What a message answers. One line, always; the parent may not be loaded, and then it says "a message".
struct ReplyStub: View {
    let parent: Message?
    var jump: (() -> Void)?

    var body: some View {
        let author = parent?.author ?? "Someone"
        let quote = parent?.quote.flatMap { $0.isEmpty ? nil : $0 } ?? "a message"
        HStack(spacing: 6) {
            IconView(.arrowBendUpLeftBold, size: 12, color: Theme.muted)
            Text(verbatim: author).font(Theme.font(12.5, 600)).foregroundStyle(Theme.text).lineLimit(1).layoutPriority(1)
            Text(verbatim: quote).font(Theme.font(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
        }
        .padding(.bottom, 2)
        .contentShape(Rectangle())
        .onTapGesture { jump?() }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Replying to \(author): \(quote)")
    }
}

struct ReplyBar: View {
    let parent: Message
    let cancel: () -> Void

    var body: some View {
        ComposerContext(icon: .arrowBendUpLeftBold, label: "Replying to \(parent.author)", quote: parent.quote, cancelLabel: "Cancel reply", cancel: cancel)
    }
}

struct ComposerContext: View {
    let icon: Icon
    let label: String
    let quote: String?
    let cancelLabel: String
    let cancel: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            IconView(icon, size: 15, color: Theme.accent)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: label).font(Theme.font(13, 600)).foregroundStyle(Theme.accent).lineLimit(1)
                if let quote, !quote.isEmpty {
                    Text(verbatim: quote).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
                }
            }
            Spacer(minLength: 0)
            Button(action: cancel) {
                IconView(.xBold, size: 15, color: Theme.muted).frame(width: 28, height: 28).contentShape(Circle())
            }
            .accessibilityLabel(cancelLabel)
        }
        .padding(.leading, 12)
        .padding(.trailing, 6)
        .padding(.vertical, 6)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(Theme.border))
    }
}
