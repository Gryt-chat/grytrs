import SwiftUI
import UIKit

// A drag from the left edge, or in a chat from anywhere on its background, slides the page off with the one it came from behind it.
struct SwipeBack: ViewModifier {
    var enabled = true
    var anywhere = false
    let back: () -> Void
    @Environment(\.twoPane) private var twoPane
    @State private var x: CGFloat = 0
    @State private var width: CGFloat = 1

    // Past the middle, or on its way there when the finger lets go.
    static func leaves(at x: CGFloat, speed: CGFloat, width: CGFloat) -> Bool { x + speed * 0.2 > width / 2 }

    func body(content: Content) -> some View {
        content
            // Messages load while the page slides in; without this they'd be drawn where the page will end up.
            .geometryGroup()
            .overlay(alignment: .leading) {
                LinearGradient(colors: [.clear, .black.opacity(0.18)], startPoint: .leading, endPoint: .trailing)
                    .frame(width: 16).offset(x: -16).ignoresSafeArea().allowsHitTesting(false).opacity(x > 0 ? 1 : 0)
            }
            .offset(x: x)
            // A page wider to the left, so its edge stays out of sight when it leaves with the page.
            .background { Color.black.opacity(x > 0 ? 0.2 * (1 - x / width) : 0).padding(.leading, twoPane ? 0 : -width).ignoresSafeArea().allowsHitTesting(false) }
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = max($0, 1) }
            .background { EdgePan(enabled: enabled, anywhere: anywhere) { x = min(max($0, 0), width) } ended: { speed in
                if Self.leaves(at: x, speed: speed, width: width) {
                    // Gone at once, so a tap on the same chat while it slides away opens it again.
                    withAnimation(.easeOut(duration: 0.25)) {
                        x = 0
                        back()
                    }
                } else {
                    withAnimation(.spring(response: 0.3, dampingFraction: 0.9)) { x = 0 }
                }
            } }
    }
}

// On its way out the page lets taps through to the one behind it.
private struct Aside: ViewModifier {
    let away: Bool
    func body(content: Content) -> some View { content.offset(x: away ? UIScreen.main.bounds.width : 0).allowsHitTesting(!away) }
}

extension AnyTransition {
    static var page: AnyTransition { .asymmetric(insertion: .move(edge: .trailing), removal: .modifier(active: Aside(away: true), identity: Aside(away: false))) }
}

// Stops the pages from being pulled past the first and the last one.
struct NoBounce: UIViewRepresentable {
    final class Finder: UIView {
        override func didMoveToWindow() {
            super.didMoveToWindow()
            var view = superview
            while let up = view {
                if let scroll = up as? UIScrollView, scroll.isPagingEnabled { return scroll.bounces = false }
                view = up.superview
            }
        }
    }

    func makeUIView(context: Context) -> Finder { Finder() }
    func updateUIView(_ view: Finder, context: Context) {}
}

extension View {
    func swipeBack(enabled: Bool = true, anywhere: Bool = false, _ back: @escaping () -> Void) -> some View { modifier(SwipeBack(enabled: enabled, anywhere: anywhere, back: back)) }
}

// Listens on the window: on the page itself its lists would take the drag first.
struct EdgePan: UIViewRepresentable {
    let enabled: Bool
    var anywhere = false
    // To the left instead, for putting a drawer back.
    var closing = false
    let moved: (CGFloat) -> Void
    let ended: (CGFloat) -> Void

    final class Listener: UIView, UIGestureRecognizerDelegate {
        // The page on top is the last one here, and the only one that slides.
        private static var pages: [Listener] = []
        private let pan = UIPanGestureRecognizer()
        var moved: (CGFloat) -> Void = { _ in }
        var ended: (CGFloat) -> Void = { _ in }
        var (enabled, anywhere, closing) = (true, false, false)

        override init(frame: CGRect) {
            super.init(frame: frame)
            isUserInteractionEnabled = false
            pan.maximumNumberOfTouches = 1
            pan.delegate = self
            pan.addTarget(self, action: #selector(drag))
        }

        @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            pan.view?.removeGestureRecognizer(pan)
            Self.pages.removeAll { $0 === self }
            guard let window else { return }
            window.addGestureRecognizer(pan)
            Self.pages.append(self)
        }

        // A sheet or a full screen cover on top has the edge to itself.
        override func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard recognizer === pan else { return super.gestureRecognizerShouldBegin(recognizer) }
            let (at, moved, speed) = (pan.location(in: nil), pan.translation(in: nil), pan.velocity(in: nil))
            guard Self.pages.last(where: { $0.enabled }) === self, window?.rootViewController?.presentedViewController == nil else { return false }
            if closing { return -speed.x > abs(speed.y) }
            let start = CGPoint(x: at.x - moved.x, y: at.y - moved.y)
            if start.x < 24 { return speed.x > abs(speed.y) }
            // Dragging in the message box moves the cursor, and on the tab bar the tab.
            return anywhere && start.y < (window?.bounds.height ?? 0) - TabBar.space - 40 && speed.x > abs(speed.y) * 1.5 && !(window?.hitTest(start, with: nil) is UITextView)
        }

        // Away from the edge, answering a message and anything that scrolls sideways come first. The tabs, which don't bounce, have nowhere to go.
        private func first(_ other: UIGestureRecognizer) -> Bool {
            guard pan.location(in: nil).x - pan.translation(in: nil).x >= 24 else { return false }
            return other.name == DmPull.pan || (other.view as? UIScrollView).map { $0.panGestureRecognizer === other && ($0.bounces || !$0.isPagingEnabled) && $0.contentSize.width > $0.bounds.width + 1 } ?? false
        }

        func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldRequireFailureOf other: UIGestureRecognizer) -> Bool { first(other) }
        func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool { other is UIPanGestureRecognizer && !first(other) }

        @objc private func drag() {
            switch pan.state {
            case .began:
                window?.endEditing(true)
                moved(pan.translation(in: nil).x)
            case .changed: moved(pan.translation(in: nil).x)
            case .ended: ended(pan.velocity(in: nil).x)
            case .cancelled, .failed: ended(-10_000)
            default: break
            }
        }
    }

    func makeUIView(context: Context) -> Listener { Listener() }
    func updateUIView(_ view: Listener, context: Context) { (view.enabled, view.anywhere, view.closing, view.moved, view.ended) = (enabled, anywhere, closing, moved, ended) }
}

// Hiding the navigation bar also turns the system's own swipe off.
extension UINavigationController: @retroactive UIGestureRecognizerDelegate {
    override open func viewDidLoad() {
        super.viewDidLoad()
        interactivePopGestureRecognizer?.delegate = self
    }

    public func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool { viewControllers.count > 1 }
    public func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool { recognizer == interactivePopGestureRecognizer && other is UIPanGestureRecognizer }
}
