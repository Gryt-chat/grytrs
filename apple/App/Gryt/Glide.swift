import SwiftUI
import UIKit

// SwiftUI ignores a scrollTo while the list still glides from a flick, so a jump stops it first.
@MainActor final class Glide {
    fileprivate weak var list: UIScrollView? {
        didSet { if oldValue !== list { list?.panGestureRecognizer.addTarget(self, action: #selector(pulled)) } }
    }
    private(set) var touched = false
    @objc private func pulled() { touched = true }

    private var end: CGFloat { list.map { max(-$0.adjustedContentInset.top, $0.contentSize.height + $0.adjustedContentInset.bottom - $0.bounds.height) } ?? 0 }
    var past: Bool { list.map { $0.contentOffset.y > end + 40 } ?? false }

    // Makes a lazy list draw the rows where it stands.
    func nudge() {
        guard let list, !moving else { return }
        let y = min(list.contentOffset.y, end)
        list.setContentOffset(CGPoint(x: list.contentOffset.x, y: y - 1), animated: false)
        list.setContentOffset(CGPoint(x: list.contentOffset.x, y: y), animated: false)
    }

    var moving: Bool { list.map { $0.isTracking || $0.isDragging || $0.isDecelerating } ?? false }

    var place: CGFloat { list?.contentOffset.y ?? 0 }

    func go(to y: CGFloat) {
        guard let list, !moving else { return }
        list.setContentOffset(CGPoint(x: 0, y: min(y, max(0, list.contentSize.height - list.bounds.height))), animated: false)
    }

    func stop() {
        guard let list, moving else { return }
        list.setContentOffset(list.contentOffset, animated: false)
    }
}

struct GlideFinder: UIViewRepresentable {
    let glide: Glide

    final class Finder: UIView {
        var glide: Glide?
        override func didMoveToWindow() {
            super.didMoveToWindow()
            var above = superview
            while let view = above, !(view is UIScrollView) { above = view.superview }
            if let list = above as? UIScrollView { glide?.list = list }
        }
    }

    func makeUIView(context: Context) -> Finder {
        let view = Finder()
        view.isUserInteractionEnabled = false
        view.glide = glide
        return view
    }

    func updateUIView(_ view: Finder, context: Context) { view.glide = glide }
}
