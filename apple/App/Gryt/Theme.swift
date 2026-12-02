import CoreText
import SwiftUI
import UIKit

enum Theme {
    static let bg = pair(0x111318, 0xf1f2f7)
    static let surface = pair(0x1a1d24, 0xffffff)
    static let surfaceRaised = pair(0x1e2028, 0xf7f8fb)
    static let surfaceHover = pair(0x363c4a, 0xedeff4)
    static let border = pair(0x2b303d, 0xdadde6)
    static let text = pair(0xe0e0e6, 0x1f2129)
    static let muted = pair(0x888888, 0x5b5d65)
    static let accent = hex(0x968ff8)
    static let onAccent = hex(0x0c0a20)
    static let danger = hex(0xf87171)
    static let onDanger = hex(0x2a0c0a)
    static let warning = hex(0xfbbf24)
    static let success = hex(0x4ade80)
    static let unread = hex(0xed756e)
    static let onUnread = hex(0x2a0c0a)
    static let glassRing = dynamic(UIColor(white: 1, alpha: 0.9), UIColor(white: 0, alpha: 0.15))
    static let glassCapsule = dynamic(UIColor(white: 1, alpha: 0.14), UIColor(white: 0, alpha: 0.08))
    static let scrim = Color.black.opacity(0.6)

    static let radiusMd: CGFloat = 12
    static let radiusLg: CGFloat = 20

    static func space(_ steps: CGFloat) -> CGFloat { steps * 4 }

    static func font(_ size: CGFloat, _ weight: Int = 400) -> Font {
        let face = switch weight {
        case 800...: "ExtraBold"
        case 700...: "Bold"
        case 600...: "SemiBold"
        case 500...: "Medium"
        default: "Regular"
        }
        return .custom("AtkinsonHyperlegibleNext-\(face)", fixedSize: size)
    }

    static func registerFonts() {
        for url in Bundle.main.urls(forResourcesWithExtension: "ttf", subdirectory: nil) ?? [] {
            CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
        }
    }

    private static func pair(_ dark: UInt32, _ light: UInt32) -> Color { dynamic(ui(dark), ui(light)) }

    private static func dynamic(_ dark: UIColor, _ light: UIColor) -> Color {
        Color(UIColor { $0.userInterfaceStyle == .light ? light : dark })
    }

    private static func hex(_ value: UInt32) -> Color { Color(ui(value)) }

    private static func ui(_ v: UInt32) -> UIColor {
        UIColor(red: CGFloat(v >> 16 & 0xff) / 255, green: CGFloat(v >> 8 & 0xff) / 255, blue: CGFloat(v & 0xff) / 255, alpha: 1)
    }
}
