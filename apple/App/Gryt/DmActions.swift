import Gryt
import SwiftUI

// Drag a bubble towards the middle to reply. It follows the finger as far as it goes; the icon stops where it's shown.
struct DmPull: Equatable {
    static let replyAt: CGFloat = 64
    static let pan = "reply"
    var distance: CGFloat = 0

    var armed: Bool { distance >= Self.replyAt }
    var shown: CGFloat { min(distance / Self.replyAt, 1) }

    // The left edge belongs to going back, and anything steeper than sideways to scrolling.
    static func starts(from x: CGFloat, moving: CGPoint, left: Bool) -> Bool {
        (left ? moving.x < 0 : moving.x > 0 && x >= 56) && abs(moving.x) > abs(moving.y) * 1.5
    }
}

// UIKit's pan, because a SwiftUI drag on a row keeps the chat from scrolling now and then.
@available(iOS 18, *)
struct DmPan: UIGestureRecognizerRepresentable {
    let left: Bool
    let enabled: Bool
    let moved: (CGFloat) -> Void
    let ended: (Bool) -> Void

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var left = false
        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard let pan = recognizer as? UIPanGestureRecognizer else { return false }
            return DmPull.starts(from: pan.location(in: nil).x, moving: pan.velocity(in: nil), left: left)
        }
    }

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        let pan = UIPanGestureRecognizer()
        pan.maximumNumberOfTouches = 1
        pan.name = DmPull.pan
        pan.delegate = context.coordinator
        context.coordinator.left = left
        pan.isEnabled = enabled
        return pan
    }

    func updateUIGestureRecognizer(_ pan: UIPanGestureRecognizer, context: Context) {
        context.coordinator.left = left
        if pan.isEnabled != enabled { pan.isEnabled = enabled }
    }

    func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
        switch pan.state {
        case .began, .changed: moved(max(0, pan.translation(in: nil).x * (left ? -1 : 1)))
        case .ended: ended(true)
        case .cancelled, .failed: ended(false)
        default: break
        }
    }
}

extension View {
    @ViewBuilder func dmPan(left: Bool, enabled: Bool, moved: @escaping (CGFloat) -> Void, ended: @escaping (Bool) -> Void) -> some View {
        if #available(iOS 18, *) {
            gesture(DmPan(left: left, enabled: enabled, moved: moved, ended: ended))
        } else {
            simultaneousGesture(DragGesture(minimumDistance: 20).onChanged { drag in
                guard DmPull.starts(from: drag.startLocation.x, moving: CGPoint(x: drag.translation.width, y: drag.translation.height), left: left) else { return }
                moved(abs(drag.translation.width))
            }.onEnded { _ in ended(true) }, isEnabled: enabled)
        }
    }
}

// UIKit's hold: it fires with the finger still down, and once it has, nothing under it is tapped or scrolled.
@available(iOS 18, *)
private struct HoldPress: UIGestureRecognizerRepresentable {
    let after: Double
    let enabled: Bool
    let hold: () -> Void

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        // A button under the finger waits for the hold to give up; otherwise it keeps the touch and the hold never comes.
        func gestureRecognizer(_ press: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool { !(other is UIPanGestureRecognizer || other is UILongPressGestureRecognizer) }
    }

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    func makeUIGestureRecognizer(context: Context) -> UILongPressGestureRecognizer {
        let press = UILongPressGestureRecognizer()
        press.delegate = context.coordinator
        return press
    }

    func updateUIGestureRecognizer(_ press: UILongPressGestureRecognizer, context: Context) { (press.minimumPressDuration, press.isEnabled) = (after, enabled) }
    func handleUIGestureRecognizerAction(_ press: UILongPressGestureRecognizer, context: Context) { if press.state == .began { hold() } }
}

extension View {
    // Every hold in the app.
    @ViewBuilder func holds(after: Double = 0.35, enabled: Bool = true, _ hold: @escaping () -> Void) -> some View {
        let run = {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            hold()
        }
        if #available(iOS 18, *) {
            gesture(HoldPress(after: after, enabled: enabled, hold: run))
        } else {
            highPriorityGesture(LongPressGesture(minimumDuration: after).onEnded { _ in run() }, isEnabled: enabled)
        }
    }
}

// A swipe or a hold that starts on a normal button also presses it.
struct TapOnly: PrimitiveButtonStyle {
    func makeBody(configuration: Configuration) -> some View { configuration.label.contentShape(Rectangle()).onTapGesture { configuration.trigger() } }
}

struct DmReplyIcon: View {
    let pull: DmPull
    let right: Bool

    var body: some View {
        IconView(.arrowBendUpLeftBold, size: 18, color: Theme.text).frame(width: 32, height: 32)
            .background(Theme.surfaceRaised, in: Circle())
            .scaleEffect(pull.armed ? 1 : 0.85).animation(.spring(response: 0.25, dampingFraction: 0.6), value: pull.armed)
            .offset(x: (1 - pull.shown) * (right ? 40 : -40))
            .opacity(pull.shown)
            .padding(right ? .trailing : .leading, right ? 18 : 62)
            .allowsHitTesting(false).accessibilityHidden(true)
    }
}

// Sits on the bubble's lower edge. A tap shows who reacted.
struct DmReactions: View {
    static let drop: CGFloat = 16
    let message: Message
    let connection: ServerConnection
    @State private var open = false

    var body: some View {
        let list = message.reactions ?? []
        let count = list.map(\.count).reduce(0, +)
        HStack(spacing: 3) {
            ForEach(list.prefix(4)) { EmojiGlyph(src: $0.src, size: 14, picture: connection.emojiPicture($0.src)) }
            if count > 1 { Text(verbatim: "\(count)").font(Theme.font(12, 600)).foregroundStyle(Theme.text) }
        }
        .padding(.horizontal, 6).frame(minWidth: 28, minHeight: 24)
        .background(Theme.surfaceRaised, in: Capsule()).overlay(Capsule().strokeBorder(Theme.border))
        // Not a button: a swipe that starts here would press it.
        .padding(8).contentShape(Rectangle()).onTapGesture { open = true }.padding(-8)
        .accessibilityElement(children: .ignore).accessibilityAddTraits(.isButton)
        .accessibilityLabel(trf("Reactions: {reactions}", ["reactions": list.map(\.label).joined(separator: ", ")]))
        .sheet(isPresented: Binding { open && !(message.reactions ?? []).isEmpty } set: { open = $0 }) {
            DmReactionSheet(message: message, connection: connection)
        }
    }
}

private struct DmReactionSheet: View {
    let message: Message
    let connection: ServerConnection

    var body: some View {
        let can = connection.may(message.conversationId, "add_reactions")
        VStack(spacing: 0) {
            Text(tr("Reactions")).font(Theme.font(17, 700)).foregroundStyle(Theme.text).padding(.top, 28).padding(.bottom, 12).accessibilityAddTraits(.isHeader)
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(message.reactions ?? []) { r in
                        ForEach(r.people, id: \.id) { p in
                            let mine = can && p.id == connection.me
                            Button { connection.react(message, r.src) } label: {
                                HStack(spacing: 12) {
                                    Avatar(size: 44, picture: connection.picture(of: p.id))
                                    VStack(alignment: .leading, spacing: 1) {
                                        EmojiText(p.name, size: 16).font(Theme.font(16, 600)).foregroundStyle(Theme.text).lineLimit(1)
                                        if mine { Text(tr("Tap to remove")).font(Theme.font(13)).foregroundStyle(Theme.muted) }
                                    }
                                    Spacer(minLength: 0)
                                    EmojiGlyph(src: r.src, size: 28, picture: connection.emojiPicture(r.src))
                                }
                                .padding(.horizontal, 16).frame(minHeight: 60).contentShape(Rectangle())
                            }
                            .buttonStyle(RowPress()).allowsHitTesting(mine)
                            .accessibilityElement(children: .combine)
                        }
                        let unnamed = r.count - r.people.count
                        if unnamed > 0 {
                            HStack {
                                Text(verbatim: r.people.isEmpty ? trn(unnamed, "{count} person", "{count} people") : trf("and {count} more", ["count": unnamed])).font(Theme.font(15)).foregroundStyle(Theme.muted)
                                Spacer(minLength: 0)
                                EmojiGlyph(src: r.src, size: 28, picture: connection.emojiPicture(r.src))
                            }
                            .padding(.horizontal, 16).frame(minHeight: 48)
                        }
                    }
                }
            }
        }
        .sheetLook([.medium, .large])
    }
}

// What a message answers, faded above it with a line down the side.
struct DmQuote: View {
    let message: Message
    let parent: Message?
    let me: String?
    let group: Bool
    let right: Bool
    var jump: (() -> Void)?

    static func label(_ sender: String?, _ name: String?, _ parent: Message?, me: String?, group: Bool) -> String {
        let mine = sender == me
        let name = name ?? tr("Someone")
        guard let parent else { return mine ? tr("You replied to a message") : group ? trf("{name} replied to a message", ["name": name]) : tr("Replied to a message") }
        if parent.senderId == sender { return mine ? tr("You replied to yourself") : group ? trf("{name} replied to themself", ["name": name]) : tr("Replied to themself") }
        if parent.senderId == me { return group ? trf("{name} replied to you", ["name": name]) : tr("Replied to you") }
        if !group { return mine ? tr("You replied") : tr("Replied") }
        return mine ? trf("You replied to {author}", ["author": parent.author]) : trf("{name} replied to {author}", ["name": name, "author": parent.author])
    }

    var body: some View {
        VStack(alignment: right ? .trailing : .leading, spacing: 6) {
            Text(verbatim: Self.label(message.senderId, message.nickname, parent, me: me, group: group)).font(Theme.font(12.5)).foregroundStyle(Theme.text).onPill()
            if let parent {
                HStack(spacing: 12) {
                    if !right { line }
                    preview(parent)
                    if right { line }
                }
                .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.bottom, 6)
        .contentShape(Rectangle())
        .onTapGesture { jump?() }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(trf("Replying to {author}: {quote}", ["author": parent?.author ?? tr("Someone"), "quote": parent?.quote ?? tr("a message")]))
        .accessibilityAddTraits(.isButton)
    }

    private var line: some View { Capsule().fill(Theme.text.opacity(0.3)).frame(width: 4) }

    @ViewBuilder private func preview(_ parent: Message) -> some View {
        let file = parent.files?.first
        if let file, file.state == "image" {
            let ratio = CGFloat(max(file.height ?? 3, 1)) / CGFloat(max(file.width ?? 4, 1))
            Picture(file: file, size: CGSize(width: 86, height: min(max(86 * ratio, 48), 152))) { jump?() }.opacity(0.6)
        } else if parent.text.isEmpty, let file {
            card { HStack(spacing: 6) {
                IconView(file.voice != nil ? .microphoneFill : file.state == "video" ? .playFill : .fileFill, size: 16, color: Theme.muted)
                Text(verbatim: file.voice != nil ? tr("Voice message") : file.state == "video" ? tr("Video") : file.name).lineLimit(1)
            } }
        } else {
            card { EmojiText(parent.text.isEmpty ? tr("Encrypted message") : parent.text.withoutMentionMarkup, size: 15).lineLimit(3) }
        }
    }

    private func card(_ content: () -> some View) -> some View {
        content().font(Theme.font(15)).foregroundStyle(Theme.muted).padding(.horizontal, 12).padding(.vertical, 8)
            .background(Theme.surfaceRaised.opacity(0.85), in: RoundedRectangle(cornerRadius: 18))
    }
}

struct DmHeld {
    let message: Message
    let place: ChatLayout.Place
    let frame: CGRect
}

struct DmAction: Identifiable {
    let icon: Icon
    let label: String
    var danger = false
    let run: () -> Void
    var id: String { label }
}

// The held message stays where it was, with emoji over it and what you can do under it, over a blurred chat.
struct DmHoldMenu: View {
    @Environment(Shell.self) private var shell
    @Environment(\.accessibilityReduceMotion) private var still
    let held: DmHeld
    let connection: ServerConnection
    let actions: [DmAction]
    let react: ((String) -> Void)?
    let more: () -> Void
    let close: () -> Void
    @State private var up = false

    static let bar: CGFloat = 62, row: CGFloat = 50, head: CGFloat = 40, gap: CGFloat = 12

    struct Spot: Equatable { let top: CGFloat; let scale: CGFloat }

    // Where the emoji row starts so everything fits, and how much a tall message has to shrink.
    static func spot(message: CGRect, bar: CGFloat, menu: CGFloat, inside: ClosedRange<CGFloat>) -> Spot {
        let room = inside.upperBound - inside.lowerBound - bar - menu - gap
        let scale = min(1, max(room, 80) / max(message.height, 1))
        let total = bar + message.height * scale + gap + menu
        return Spot(top: max(inside.lowerBound, min(message.minY - bar, inside.upperBound - total)), scale: scale)
    }

    var body: some View {
        let mine = held.message.senderId == connection.me
        let right = mine && shell.ownSide == "right"
        let side: Alignment = right ? .trailing : .leading
        GeometryReader { geo in
            let origin = geo.frame(in: .global).minY
            let bar = react == nil ? 0 : Self.bar + Self.gap
            let drop = held.message.reactions?.isEmpty == false ? DmReactions.drop : 0
            let menu = drop + Self.head + CGFloat(actions.count) * Self.row + 8
            let place = held.frame.offsetBy(dx: 0, dy: -origin)
            let spot = Self.spot(message: place, bar: bar, menu: menu, inside: 8 ... max(geo.size.height - 8, 9))
            ZStack(alignment: .topLeading) {
                HoldCover(close: close)
                VStack(alignment: right ? .trailing : .leading, spacing: Self.gap) {
                    if let react {
                        emoji(react).scaleEffect(up || still ? 1 : 0.7, anchor: right ? .bottomTrailing : .bottomLeading)
                    }
                    DmBody(message: held.message, place: held.place, right: right, mine: mine, connection: connection)
                        .frame(width: held.frame.width, height: held.frame.height)
                        .scaleEffect(spot.scale, anchor: right ? .topTrailing : .topLeading)
                        .frame(width: held.frame.width * spot.scale, height: held.frame.height * spot.scale, alignment: right ? .topTrailing : .topLeading)
                        .padding(.bottom, drop).allowsHitTesting(false)
                    list.scaleEffect(up || still ? 1 : 0.7, anchor: right ? .topTrailing : .topLeading)
                }
                .frame(maxWidth: .infinity, alignment: side)
                .padding(.horizontal, 10)
                .offset(y: spot.top)
            }
        }
        .opacity(up ? 1 : 0)
        .onAppear { withAnimation(.spring(response: 0.3, dampingFraction: 0.78)) { up = true } }
        .accessibilityAddTraits(.isModal)
    }

    private func emoji(_ react: @escaping (String) -> Void) -> some View {
        HStack(spacing: 0) {
            ForEach(connection.quickReactions, id: \.self) { src in
                let on = held.message.reactions?.contains { $0.src == src && $0.mine } == true
                Button { close(); react(src) } label: {
                    EmojiGlyph(src: src, size: 30, picture: connection.emojiPicture(src)).frame(maxWidth: .infinity).frame(height: Self.bar)
                        .overlay(alignment: .bottom) { if on { Circle().fill(Theme.muted).frame(width: 4, height: 4).padding(.bottom, 5) } }
                        .contentShape(Rectangle())
                }
                .accessibilityLabel(on ? trf("Remove {emoji}", ["emoji": src]) : trf("React with {emoji}", ["emoji": src]))
            }
            Button { close(); more() } label: { IconView(.plusBold, size: 20, color: Theme.muted).frame(maxWidth: .infinity).frame(height: Self.bar).contentShape(Rectangle()) }
                .accessibilityLabel(tr("More emoji"))
        }
        .buttonStyle(PressScale())
        .padding(.horizontal, 14)
        .glass(in: Capsule(), interactive: false)
    }

    private var list: some View {
        let date = MessageTimes.date(held.message.createdAt)
        return HoldList(title: "\(MessageTimes.dayLabel(date)) \(MessageTimes.time(date))", actions: actions, close: close)
    }
}

// What you hold lifts out of a blurred screen, with what you can do under it.
struct HoldLift<Held: View>: View {
    @Environment(\.accessibilityReduceMotion) private var still
    let frame: CGRect
    let actions: [DmAction]
    let close: () -> Void
    @ViewBuilder let held: Held
    @State private var up = false

    var body: some View {
        GeometryReader { geo in
            let place = frame.offsetBy(dx: 0, dy: -geo.frame(in: .global).minY)
            let spot = DmHoldMenu.spot(message: place, bar: 0, menu: CGFloat(actions.count) * DmHoldMenu.row + 16, inside: 8 ... max(geo.size.height - 8, 9))
            ZStack(alignment: .topLeading) {
                HoldCover(close: close)
                held.frame(width: frame.width, height: frame.height).allowsHitTesting(false)
                    .offset(x: place.minX, y: spot.top)
                HoldList(width: 240, actions: actions, close: close)
                    .scaleEffect(up || still ? 1 : 0.7, anchor: .topLeading)
                    .offset(x: max(place.minX, 14), y: spot.top + frame.height + DmHoldMenu.gap)
            }
        }
        .opacity(up ? 1 : 0)
        .onAppear { withAnimation(.spring(response: 0.3, dampingFraction: 0.78)) { up = true } }
        .accessibilityAddTraits(.isModal)
    }
}

private struct HoldCover: View {
    @Environment(\.colorScheme) private var scheme
    let close: () -> Void

    var body: some View {
        Rectangle().fill(.regularMaterial).overlay(scheme == .dark ? Color.black.opacity(0.45) : .clear).ignoresSafeArea().onTapGesture(perform: close).accessibilityLabel(tr("Close")).accessibilityAddTraits(.isButton)
    }
}

struct HoldList: View {
    var title: String?
    var width: CGFloat = 190
    let actions: [DmAction]
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let title {
                Text(verbatim: title).font(Theme.font(13)).foregroundStyle(Theme.muted)
                    .padding(.horizontal, 18).frame(height: DmHoldMenu.head, alignment: .center)
            }
            ForEach(actions) { a in
                Button { close(); a.run() } label: {
                    HStack(spacing: 14) {
                        IconView(a.icon, size: 21, color: a.danger ? Theme.dangerText : Theme.text)
                        Text(a.label).font(Theme.font(17)).foregroundStyle(a.danger ? Theme.dangerText : Theme.text)
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 18).frame(height: DmHoldMenu.row).contentShape(Rectangle())
                }
                .buttonStyle(RowPress())
            }
        }
        .padding(.top, title == nil ? 8 : 0).padding(.bottom, 8)
        .frame(width: width)
        .clipShape(RoundedRectangle(cornerRadius: 26))
        .glass(in: RoundedRectangle(cornerRadius: 26), interactive: false)
    }
}
