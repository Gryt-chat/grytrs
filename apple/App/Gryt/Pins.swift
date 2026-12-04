import Gryt
import SwiftUI
import UIKit

struct PinsDrawer: View {
    let pins: [Message]?
    @Binding var open: Bool
    let pick: (String) -> Void

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .bottom) {
                if open {
                    Theme.scrim.ignoresSafeArea()
                        .onTapGesture { open = false }
                        .transition(.opacity)
                        .accessibilityLabel("Close")
                    VStack(alignment: .leading, spacing: 0) {
                        Capsule().fill(Theme.border).frame(width: 36, height: 5).frame(maxWidth: .infinity).padding(.top, 8)
                        Text("Pinned messages").font(Theme.font(16, 700)).foregroundStyle(Theme.text)
                            .padding(.horizontal, 16).padding(.vertical, 8)
                        ScrollView {
                            LazyVStack(alignment: .leading, spacing: 0) {
                                if pins?.isEmpty != false {
                                    Text(pins == nil ? "Loading…" : "Nothing pinned yet. Hold a message and pick Pin.")
                                        .font(Theme.font(15)).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                                        .frame(maxWidth: .infinity).padding(.top, 24)
                                }
                                ForEach(pins ?? [], id: \.messageId) { row($0) }
                            }
                            .padding(.horizontal, 8)
                            .padding(.bottom, 24)
                        }
                    }
                    .frame(height: geo.size.height * 0.6 + geo.safeAreaInsets.bottom, alignment: .top)
                    .background(Theme.surface, in: UnevenRoundedRectangle(topLeadingRadius: Theme.radiusLg, topTrailingRadius: Theme.radiusLg))
                    .transition(.move(edge: .bottom))
                    .gesture(DragGesture().onEnded { if $0.translation.height > 60 { open = false } })
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
            .ignoresSafeArea(edges: .bottom)
            .animation(.easeOut(duration: 0.25), value: open)
        }
    }

    private func row(_ message: Message) -> some View {
        Button {
            open = false
            pick(message.messageId)
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text(message.nickname ?? message.senderId ?? "").font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                Text(verbatim: message.text.isEmpty ? (message.sealed != nil ? "Encrypted message" : message.files?.isEmpty == false ? "Attachment" : "") : message.text)
                    .font(Theme.font(15)).foregroundStyle(Theme.text).lineLimit(3)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(8)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
    }
}

struct MessageActions: View {
    let message: Message
    var picture: URL?
    var pinned = false
    var reply: (() -> Void)?
    var thread: (label: String, run: () -> Void)?
    var edit: (() -> Void)?
    var report: (() -> Void)?
    var delete: (() -> Void)?
    let close: () -> Void
    var setPinned: ((Bool) -> Void)?
    var quick: [String] = []
    var react: ((String) -> Void)?
    var more: (() -> Void)?
    var emoji: (String) -> URL? = { _ in nil }

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .top) {
                Color(red: 5 / 255, green: 6 / 255, blue: 10 / 255).opacity(0.62).ignoresSafeArea()
                    .onTapGesture(perform: close)
                    .accessibilityLabel("Close")
                VStack(spacing: 10) {
                    if let react, !quick.isEmpty { QuickReactions(list: quick, pick: { close(); react($0) }, more: more.map { m in { close(); m() } }, emoji: emoji) }
                    HStack(alignment: .top, spacing: 12) {
                        Avatar(size: 36, picture: picture)
                        VStack(alignment: .leading, spacing: 0) {
                            Text(message.nickname ?? message.senderId ?? "").font(Theme.font(15, 700)).foregroundStyle(Theme.text)
                            Text(verbatim: message.text.withoutMentionMarkup).font(Theme.font(15)).lineSpacing(6).foregroundStyle(Theme.text).lineLimit(4)
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(12)
                    .background(Theme.surface, in: RoundedRectangle(cornerRadius: 18))
                    .overlay(RoundedRectangle(cornerRadius: 18).strokeBorder(Theme.border))
                    .allowsHitTesting(false)
                    VStack(spacing: 0) {
                        if let reply { action(.arrowBendUpLeftBold, "Reply", first: true, run: reply) }
                        if let thread { action(.chatsTeardropFill, thread.label, first: reply == nil, run: thread.run) }
                        action(.copy, "Copy text", first: reply == nil && thread == nil) { UIPasteboard.general.string = message.text }
                        if let setPinned { action(pinned ? .pushPinSlash : .pushPin, pinned ? "Unpin" : "Pin") { setPinned(!pinned) } }
                        if let edit { action(.pencilSimpleFill, "Edit", run: edit) }
                        if let report { action(.flagFill, "Report", danger: true, run: report) }
                        if let delete { action(.trashSimpleFill, "Delete", danger: true, run: delete) }
                    }
                    .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
                    .clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg))
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
                }
                .padding(.horizontal, 16)
                .padding(.top, geo.size.height / 3 - 90)
            }
        }
        .transition(.opacity)
    }

    private func action(_ icon: Icon, _ label: String, first: Bool = false, danger: Bool = false, run: @escaping () -> Void) -> some View {
        Button {
            close()
            run()
        } label: {
            HStack(spacing: 12) {
                IconView(icon, size: 19, color: danger ? Theme.danger : Theme.muted)
                Text(label).font(Theme.font(16)).foregroundStyle(danger ? Theme.danger : Theme.text)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 16)
            .frame(minHeight: 50)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .overlay(alignment: .top) { if !first { Rectangle().fill(Theme.border).frame(height: 1) } }
    }
}

struct PinnedMessagesIcon: View {
    var size: CGFloat = 20
    var color: Color

    var body: some View {
        ZStack(alignment: .topLeading) {
            IconShape(data: Icon.chatTeardropText.rawValue).fill(color)
                .mask {
                    Rectangle().overlay {
                        Circle().frame(width: size * 160 / 256, height: size * 160 / 256)
                            .position(x: size * 200 / 256, y: size * 58 / 256)
                            .blendMode(.destinationOut)
                    }
                    .compositingGroup()
                }
            IconShape(data: Icon.pushPinFill.rawValue).fill(color)
                .frame(width: size * 0.47, height: size * 0.47)
                .offset(x: size * 140 / 256, y: -size * 2 / 256)
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}
