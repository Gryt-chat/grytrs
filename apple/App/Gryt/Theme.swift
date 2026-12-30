import CoreText
import Gryt
import SwiftUI
import UIKit

@MainActor @Observable
final class Palette {
    static let shared = Palette()
    var dark: [String: UIColor] = [:]
    var light: [String: UIColor] = [:]

    // The open DM's colours, laid over the app's theme while it's open.
    var worn: DmTheme?
    // What the app's own theme puts behind every chat without a theme of its own.
    var chat: DmTheme?

    func apply(dark: [String: String], light: [String: String], chat: DmTheme?) {
        (self.dark, self.light) = (dark.compactMapValues(UIColor.init(hex:)), light.compactMapValues(UIColor.init(hex:)))
        self.chat = chat
    }
}

@MainActor
enum Theme {
    static var bg: Color { token("bg", 0x111318, 0xf1f2f7) }
    static var surface: Color { token("surface", 0x1a1d24, 0xffffff) }
    static var surfaceRaised: Color { token("surfaceRaised", 0x1e2028, 0xf7f8fb) }
    static var surfaceHover: Color { token("surfaceHover", 0x363c4a, 0xedeff4) }
    static var border: Color { token("border", 0x2b303d, 0xdadde6) }
    static var text: Color { token("text", 0xe0e0e6, 0x1f2129) }
    static var muted: Color { token("muted", 0x888888, 0x5b5d65) }
    static var accent: Color { token("accent", 0x968ff8) }
    // The accent for words: the plain one is too pale to read on a light surface.
    static var accentText: Color { token("accentText", 0xc3c1ff, 0x5246a7) }
    static var onAccent: Color { token("onAccent", 0x0c0a20) }
    static var danger: Color { token("danger", 0xf87171) }
    // Red for words: the plain one is too pale to read on a light surface.
    static var dangerText: Color { token("dangerText", 0xf87171, 0xb91c1c) }
    static var onDanger: Color { token("onDanger", 0x2a0c0a) }
    static var warning: Color { token("warning", 0xfbbf24) }
    static var success: Color { token("success", 0x4ade80) }
    static var unread: Color { token("unread", 0xed756e) }
    static var onUnread: Color { token("onUnread", 0x2a0c0a) }
    static let glassRing = dynamic(UIColor(white: 1, alpha: 0.9), UIColor(white: 0, alpha: 0.15))
    static let glassCapsule = dynamic(UIColor(white: 1, alpha: 0.14), UIColor(white: 0, alpha: 0.08))
    static let scrim = Color.black.opacity(0.6)

    static let radiusMd: CGFloat = 12
    static let radiusLg: CGFloat = 20

    static func space(_ steps: CGFloat) -> CGFloat { steps * 4 }

    static func font(_ size: CGFloat, _ weight: Int = 400, italic: Bool = false) -> Font {
        if italic { return .custom(weight >= 700 ? "AtkinsonHyperlegibleNext-BoldItalic" : "AtkinsonHyperlegibleNext-Italic", fixedSize: size) }
        let face = switch weight {
        case 800...: "ExtraBold"
        case 700...: tr("Bold")
        case 600...: "SemiBold"
        case 500...: tr("Medium")
        default: tr("Regular")
        }
        return .custom("AtkinsonHyperlegibleNext-\(face)", fixedSize: size)
    }

    static func registerFonts() {
        for url in Bundle.main.urls(forResourcesWithExtension: "ttf", subdirectory: nil) ?? [] {
            CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
        }
    }

    // The app's own colours, for showing what a chat looks like without its theme.
    static func unworn(_ color: () -> Color) -> Color {
        plain = true
        defer { plain = false }
        return color()
    }

    private static var plain = false

    private static func token(_ key: String, _ dark: UInt32, _ light: UInt32? = nil) -> Color {
        let p = Palette.shared
        let over = { (l: DmLook?) in plain ? nil : l?.tokens[key].flatMap(UIColor.init(hex:)) }
        return dynamic(over(p.worn?.dark) ?? p.dark[key] ?? ui(dark), over(p.worn?.light) ?? p.light[key] ?? ui(light ?? dark))
    }

    nonisolated static func dynamic(_ dark: UIColor, _ light: UIColor) -> Color {
        Color(UIColor { $0.userInterfaceStyle == .light ? light : dark })
    }

    nonisolated private static func ui(_ v: UInt32) -> UIColor {
        UIColor(red: CGFloat(v >> 16 & 0xff) / 255, green: CGFloat(v >> 8 & 0xff) / 255, blue: CGFloat(v & 0xff) / 255, alpha: 1)
    }
}

extension UIColor {
    convenience init?(hex: String) {
        guard hex.count == 7, hex.hasPrefix("#"), let v = UInt32(hex.dropFirst(), radix: 16) else { return nil }
        self.init(red: CGFloat(v >> 16 & 0xff) / 255, green: CGFloat(v >> 8 & 0xff) / 255, blue: CGFloat(v & 0xff) / 255, alpha: 1)
    }
}
