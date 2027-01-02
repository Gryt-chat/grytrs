import Gryt
import SwiftUI

private let replyAt = DmPull.replyAt
private let maxPull: CGFloat = 96

extension Message {
    var canReply: Bool { senderId != "system" }
    var author: String { senderId == "system" ? tr("System") : nickname ?? senderId ?? tr("Someone") }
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
    func shared(by id: String?, as name: String? = nil) -> Message {
        var m = self
        (m.sharedBy, m.sharedName) = (id, name)
        return m
    }
    func named(_ name: String?) -> Message {
        Message(conversationId: conversationId, messageId: messageId, senderId: senderId, nickname: name, text: text, createdAt: createdAt).replying(replyTo, quote)
    }
}

// Drag a message right to reply, the quick version of hold, then Reply.
struct SwipeToReply: ViewModifier {
    let enabled: Bool
    let onReply: () -> Void
    @State private var dx: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .offset(x: dx)
            .background(alignment: .leading) {
                if dx > 0 {
                    IconView(.arrowBendUpLeftBold, size: 18, color: Theme.text)
                        .frame(width: 32, height: 32)
                        .background(Theme.surfaceRaised, in: Circle())
                        .scaleEffect(dx >= replyAt ? 1 : 0.8)
                        .opacity(min(max((dx - 12) / (replyAt - 12), 0), 1))
                        .padding(.leading, 12)
                        .accessibilityHidden(true)
                }
            }
            .dmPan(left: false, enabled: enabled) { dx = min($0, maxPull) } ended: { done in
                if done, dx >= replyAt { onReply() }
                withAnimation(.spring(response: 0.35, dampingFraction: 0.6)) { dx = 0 }
            }
    }
}

// What a message answers. One line, always; the parent may not be loaded, and then it says "a message".
struct ReplyStub: View {
    let parent: Message?
    var jump: (() -> Void)?

    var body: some View {
        let author = parent?.author ?? tr("Someone")
        let quote = parent?.quote.flatMap { $0.isEmpty ? nil : $0 } ?? tr("a message")
        HStack(spacing: 6) {
            IconView(.arrowBendUpLeftBold, size: 12, color: Theme.muted)
            EmojiText(author, size: 12.5).font(Theme.font(12.5, 600)).foregroundStyle(Theme.text).lineLimit(1).layoutPriority(1)
            EmojiText(quote, size: 12.5).font(Theme.font(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
        }
        .padding(.bottom, 2)
        .contentShape(Rectangle())
        .onTapGesture { jump?() }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(trf("Replying to {author}: {quote}", ["author": author, "quote": quote]))
    }
}

struct ReplyBar: View {
    let parent: Message
    let mine: Bool
    let cancel: () -> Void

    var body: some View {
        ComposerContext(label: mine ? tr("Replying to yourself") : trf("Replying to {author}", ["author": parent.author]), quote: parent.quote, picture: parent.files?.first { $0.state == "image" }?.url.flatMap(URL.init(string:)), cancelLabel: tr("Cancel reply"), cancel: cancel)
    }
}

struct ComposerContext: View {
    let label: String
    let quote: String?
    var picture: URL?
    let cancelLabel: String
    let cancel: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                EmojiText(label, size: 14).font(Theme.font(14)).foregroundStyle(Theme.text).lineLimit(1)
                if let quote, !quote.isEmpty { EmojiText(quote, size: 14).font(Theme.font(14)).foregroundStyle(Theme.text).lineLimit(1) }
            }
            Spacer(minLength: 0)
            if let picture {
                ServerImage(url: picture) { $0.resizable().scaledToFill() } waiting: { _ in Theme.surfaceHover }
                    .frame(width: 38, height: 38).clipShape(RoundedRectangle(cornerRadius: 8)).accessibilityHidden(true)
            }
            Button(action: cancel) {
                IconView(.xBold, size: 18, color: Theme.text).frame(width: 40, height: 40).contentShape(Rectangle())
            }
            .accessibilityLabel(cancelLabel)
        }
        .padding(.leading, 8)
        .frame(minHeight: 44)
    }
}

extension View {
    // Solid from the middle of the box down, so messages show in the curve above it. While replying or editing it covers the line above too.
    func composerGround(_ on: Bool, middle: CGFloat) -> some View { modifier(ComposerGround(on: on, middle: middle)) }
}

private struct ComposerGround: ViewModifier {
    @Environment(\.dmLook) private var look
    let on: Bool
    let middle: CGFloat

    func body(content: Content) -> some View {
        // A painted theme's surface is the colour at the bottom of its picture.
        let ground = look?.art == true ? Theme.surface : Theme.bg
        content.padding(.top, on ? 8 : 0).background(alignment: .bottom) {
            if on {
                ground.overlay(alignment: .top) { Theme.border.frame(height: 1) }.ignoresSafeArea(edges: .bottom)
            } else {
                ground.ignoresSafeArea(edges: .bottom).frame(height: middle)
            }
        }
    }
}
