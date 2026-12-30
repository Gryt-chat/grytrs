import Gryt
import SwiftUI

// Gryt's own emoji, from the picture file the desktop app ships. One it lacks falls back to the system's.
@MainActor @Observable
final class GrytEmoji {
    static let shared = GrytEmoji()
    static let credit = msg("Emoji from Microsoft Fluent Emoji (MIT). Flags from Twemoji, © Twitter, Inc and other contributors, CC-BY 4.0.")
    var on = UserDefaults.standard.string(forKey: "gryt.emojiStyle") != "system" { didSet { UserDefaults.standard.set(on ? "gryt" : "system", forKey: "gryt.emojiStyle") } }
    @ObservationIgnored private let pack = EmojiPack(Bundle.main.url(forResource: "fluent-color", withExtension: "pack"))
    @ObservationIgnored private let drawn = NSCache<NSString, CGImage>()

    // All of them unpacked are over 200 MB, and what's kept here is kept twice: Core Animation has a copy of its own.
    private init() { drawn.totalCostLimit = 12 << 20 }

    func has(_ emoji: Character) -> Bool { pack?.entry(emoji) != nil }
    func draws(_ c: Character) -> Bool { EmojiPack.isPicture(c) && has(c) }

    func image(_ emoji: Character) -> CGImage? {
        if let image = ready(emoji) { return image }
        return pack?.picture(emoji).flatMap(EmojiPack.decode).map { keep($0, emoji) }
    }

    func ready(_ emoji: Character) -> CGImage? { drawn.object(forKey: EmojiPack.key(emoji) as NSString) }

    private func keep(_ image: CGImage, _ emoji: Character) -> CGImage {
        drawn.setObject(image, forKey: EmojiPack.key(emoji) as NSString, cost: image.width * image.height * 4)
        return image
    }

    @ObservationIgnored private var wanted: Set<Character> = []
    // Kept apart from the cache, since one message can hold more emoji than fit in it.
    @ObservationIgnored private var said: [String: CGImage] = [:]
    private static let gap = UIGraphicsImageRenderer(size: CGSize(width: 1, height: 1)).image { _ in }.cgImage!

    // In a message an emoji leaves its own space until it's unpacked, which takes longer than a frame.
    func inWords(_ emoji: Character) -> CGImage? {
        if let image = said[EmojiPack.key(emoji)] ?? ready(emoji) { return image }
        guard has(emoji) else { return nil }
        let _ = served
        if wanted.isEmpty {
            Task {
                while !wanted.isEmpty {
                    let now = wanted
                    for emoji in now { said[EmojiPack.key(emoji)] = await load(emoji) ?? Self.gap }
                    wanted.subtract(now)
                    served += 1
                }
            }
        }
        wanted.insert(emoji)
        return Self.gap
    }

    // A server's own emoji. The words show its :name: until the picture is in.
    private(set) var served = 0
    @ObservationIgnored private var asked: Set<URL> = []

    func served(_ url: URL, moves: Bool) -> CGImage? {
        if let image = ServerFiles.shared.ready(url, moves: moves, side: ServerFiles.emoji) { return image.cgImage }
        let _ = served
        if asked.insert(url).inserted {
            Task {
                if await ServerFiles.shared.load(url, side: ServerFiles.emoji) != nil { served += 1 }
                asked.remove(url)
            }
        }
        return nil
    }

    func load(_ emoji: Character) async -> CGImage? {
        if let image = ready(emoji) { return image }
        guard let data = pack?.picture(emoji) else { return nil }
        return await Task.detached { EmojiPack.decode(data) }.value.map { keep($0, emoji) }
    }
}

// crates/gryt-desktop/src/emoji_pack.rs: a table of emoji without U+FE0F, then an AVIF for each.
struct EmojiPack {
    private var entries: [String: (at: Int, length: Int)] = [:]
    private let data: Data
    var count: Int { entries.count }

    init?(_ url: URL?) {
        guard let url, let data = try? Data(contentsOf: url, options: .mappedIfSafe), data.count > 12, data.prefix(4) == Data("GEMJ".utf8), data[4] == 1 else { return nil }
        self.data = data
        func u32(_ i: Int) -> Int { (0 ..< 4).reduce(0) { $0 | Int(data[i + $1]) << (8 * $1) } }
        var at = 12
        for _ in 0 ..< u32(8) {
            let end = at + 1 + Int(data[at])
            entries[String(decoding: data[at + 1 ..< end], as: UTF8.self)] = (u32(end), u32(end + 4))
            at = end + 8
        }
        entries = entries.mapValues { ($0.at + at, $0.length) }
    }

    static func key(_ emoji: Character) -> String { String(String.UnicodeScalarView(emoji.unicodeScalars.filter { $0.value != 0xFE0F })) }

    // In a text, a lone ©, ™ or ↔ is a letter unless U+FE0F says it's an emoji.
    static func isPicture(_ c: Character) -> Bool {
        c.unicodeScalars.count > 1 || c.unicodeScalars.first?.properties.isEmojiPresentation == true
    }

    func entry(_ emoji: Character) -> (at: Int, length: Int)? {
        // A bare digit is in the table's keycaps only together with its frame.
        emoji.isASCII ? nil : entries[Self.key(emoji)]
    }

    func picture(_ emoji: Character) -> Data? { entry(emoji).map { data.subdata(in: $0.at ..< $0.at + $0.length) } }

    static func decode(_ data: Data) -> CGImage? { UIImage(data: data)?.preparingForDisplay()?.cgImage }
}

extension Text {
    // The words with Gryt's and the server's own emoji drawn in them. Code stays as it's written.
    @MainActor static func emoji(_ words: AttributedString, size: CGFloat, server: ServerConnection? = nil, moves: Bool = false) -> Text {
        let set = GrytEmoji.shared
        let letters = words.characters
        let names = server?.customEmojis.isEmpty == false && letters.contains(":")
        guard names || set.on && letters.contains(where: set.draws) else { return pills(words) }
        var (out, from, i) = (Text(verbatim: ""), words.startIndex, words.startIndex)
        while i < words.endIndex {
            let c = letters[i]
            var (picture, end): (CGImage?, AttributedString.Index) = (nil, letters.index(after: i))
            if words[i ..< end].inlinePresentationIntent != .code {
                if names, c == ":", let close = letters[end...].firstIndex(of: ":"), let url = server?.emojiPicture(String(letters[i ... close])) {
                    (picture, end) = (set.served(url, moves: moves), letters.index(after: close))
                } else if set.on, set.draws(c) {
                    picture = set.inWords(c)
                }
            }
            if let picture {
                if from < i { out = out + pills(AttributedString(words[from ..< i])) }
                let scale = CGFloat(max(picture.width, picture.height)) / (size * 1.12)
                out = out + Text(Image(picture, scale: scale, label: Text(verbatim: String(letters[i ..< end])))).baselineOffset(-size * 0.22)
                from = end
            }
            i = end
        }
        return from < words.endIndex ? out + pills(AttributedString(words[from...])) : out
    }

    // iOS draws the colour behind words as a hard box. PillRenderer draws it round, from iOS 18.
    @MainActor private static func pills(_ words: AttributedString) -> Text {
        guard #available(iOS 18, *), words.runs.contains(where: { $0.backgroundColor != nil }) else { return Text(words) }
        return words.runs.reduce(Text(verbatim: "")) { out, run in
            var part = AttributedString(words[run.range])
            guard let color = run.backgroundColor else { return out + Text(part) }
            part.backgroundColor = nil
            // Thin spaces that don't break, so the pill has room next to the words around it.
            let gap = AttributedString("\u{202F}", attributes: AttributeContainer().font(Theme.font(12)))
            return out + Text(gap + part + gap).customAttribute(Pilled(color: color, code: run.inlinePresentationIntent == .code))
        }
    }

    @MainActor static func emoji(_ words: String, size: CGFloat, server: ServerConnection? = nil, moves: Bool = false) -> Text { emoji(AttributedString(words), size: size, server: server, moves: moves) }
}

@available(iOS 18, *)
private struct Pilled: TextAttribute {
    let color: Color
    let code: Bool
}

@available(iOS 18, *)
private struct PillRenderer: TextRenderer {
    var displayPadding: EdgeInsets { EdgeInsets(top: 2, leading: 4, bottom: 2, trailing: 4) }

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        for line in layout {
            var pills: [(Pilled, CGRect)] = []
            var joined = false
            for run in line {
                let pilled = run[Pilled.self]
                if let pilled {
                    let box = run.typographicBounds.rect
                    if joined, let last = pills.indices.last { pills[last].1 = pills[last].1.union(box) } else { pills.append((pilled, box)) }
                }
                joined = pilled != nil
            }
            for (pilled, box) in pills {
                let box = box.insetBy(dx: -2, dy: 0)
                context.fill(Path(roundedRect: box, cornerRadius: pilled.code ? 6 : box.height / 2), with: .color(pilled.color))
            }
            context.draw(line)
        }
    }
}

extension View {
    // For text that may have mentions or code in it. Without them it's drawn as usual.
    @ViewBuilder func roundPills(_ on: Bool) -> some View {
        if #available(iOS 18, *), on { textRenderer(PillRenderer()) } else { self }
    }
}

extension EnvironmentValues {
    // Whose own emoji the names in the text belong to.
    @Entry var emojiServer: ServerConnection?
}

// Words from people, with their server's own emoji and Gryt's drawn in.
struct EmojiText: View {
    @Environment(\.emojiServer) private var server
    let words: AttributedString
    let size: CGFloat

    init(_ words: String, size: CGFloat) { self.init(AttributedString(words), size: size) }
    init(_ words: AttributedString, size: CGFloat) { (self.words, self.size) = (words, size) }

    var body: some View { Text.emoji(words, size: size, server: server) }
}
