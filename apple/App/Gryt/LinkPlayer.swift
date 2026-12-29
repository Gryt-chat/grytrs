import Gryt
import SwiftUI
import WebKit

// A site's own player, loaded only once somebody taps play. It keeps no cookies, and links in it open in the browser.
struct LinkPlayer: UIViewRepresentable {
    let src: String
    var width: Int?
    var tall: (CGFloat) -> Void = { _ in }

    func makeCoordinator() -> Coordinator { Coordinator(tall) }

    func makeUIView(context: Context) -> WKWebView {
        let setup = WKWebViewConfiguration()
        setup.allowsInlineMediaPlayback = true
        setup.mediaTypesRequiringUserActionForPlayback = []
        setup.websiteDataStore = .nonPersistent()
        let post = Self.isPost(src)
        if post { setup.userContentController.add(context.coordinator, name: "tall") }
        let web = WKWebView(frame: .zero, configuration: setup)
        web.navigationDelegate = context.coordinator
        web.uiDelegate = context.coordinator
        web.isOpaque = false
        web.backgroundColor = post ? .clear : .black
        web.scrollView.isScrollEnabled = false
        web.loadHTMLString(Self.page(src, width), baseURL: URL(string: "http://localhost/"))
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {}

    static func dismantleUIView(_ web: WKWebView, coordinator: Coordinator) {
        web.configuration.userContentController.removeScriptMessageHandler(forName: "tall")
        web.loadHTMLString("", baseURL: nil)
    }

    // A post is as tall as it is, and says so once it has loaded. A video fills its box.
    static func isPost(_ src: String) -> Bool { src.hasPrefix("https://platform.twitter.com/") || src.hasPrefix("https://www.instagram.com/") }

    private static let height = "addEventListener('message',e=>{try{if(!/^https:\\/\\/(platform\\.twitter|www\\.instagram)\\.com$/.test(e.origin))return;const d=typeof e.data=='string'?JSON.parse(e.data):e.data,x=d['twttr.embed'],h=x?x.method=='twttr.private.resize'&&x.params[0].height:d.type=='MEASURE'&&d.details.height;if(h>0)webkit.messageHandlers.tall.postMessage(h)}catch{}})"

    static func page(_ src: String, _ width: Int?) -> String {
        let safe = src.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "\"", with: "&quot;").replacingOccurrences(of: "<", with: "&lt;")
        return """
        <!doctype html><meta name="viewport" content="\(width.map { "width=\($0)" } ?? "width=device-width,initial-scale=1")"><meta name="referrer" content="strict-origin-when-cross-origin">
        <style>html,body,iframe{margin:0;width:100%;height:100%;border:0;background:\(isPost(src) ? "transparent" : "#000");overflow:hidden}</style>
        \(isPost(src) ? "<script>\(height)</script>" : "")
        <iframe src="\(safe)" allow="autoplay; encrypted-media; fullscreen; picture-in-picture" allowfullscreen></iframe>
        """
    }

    final class Coordinator: NSObject, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler {
        let tall: (CGFloat) -> Void
        init(_ tall: @escaping (CGFloat) -> Void) { self.tall = tall }

        func userContentController(_ c: WKUserContentController, didReceive message: WKScriptMessage) {
            if let h = message.body as? Double { tall(min(h.rounded(.up), 1600)) }
        }

        func webView(_ web: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
            guard action.navigationType == .linkActivated, let url = action.request.url else { return .allow }
            out(url)
            return .cancel
        }

        func webView(_ web: WKWebView, createWebViewWith setup: WKWebViewConfiguration, for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
            if let url = action.request.url { out(url) }
            return nil
        }

        private func out(_ url: URL) { if url.scheme == "https" || url.scheme == "http" { UIApplication.shared.open(url) } }
    }
}
