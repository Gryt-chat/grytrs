import UIKit

// An emoji drawn in the message box. The message keeps what was typed for it, a character or a server's :name:.
final class EmojiAttachment: NSTextAttachment {
    let source: String

    init(_ source: String, _ picture: CGImage, font: UIFont) {
        self.source = source
        super.init(data: nil, ofType: nil)
        image = UIImage(cgImage: picture)
        let side = font.pointSize * 1.25
        let k = side / CGFloat(max(picture.width, picture.height, 1))
        bounds = CGRect(x: 0, y: font.descender - (side - font.lineHeight) / 2, width: CGFloat(picture.width) * k, height: CGFloat(picture.height) * k)
        accessibilityLabel = source
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }
}

extension NSAttributedString {
    var typed: String { typed(in: NSRange(location: 0, length: length)) }

    func typed(in range: NSRange) -> String {
        var out = ""
        enumerateAttribute(.attachment, in: range) { value, part, _ in
            out += (value as? EmojiAttachment)?.source ?? (string as NSString).substring(with: part)
        }
        return out
    }

    // Between a place in what's shown, where an emoji is one character, and in what was typed.
    func typedOffset(_ shown: Int) -> Int { typed(in: NSRange(location: 0, length: min(shown, length))).utf16.count }

    func shownOffset(_ typed: Int) -> Int { places(typed) }

    // The same for many places at once, looking for the emoji only one time.
    var places: (Int) -> Int {
        var emoji: [(typed: Int, size: Int, shown: Int)] = []
        var extra = 0
        enumerateAttribute(.attachment, in: NSRange(location: 0, length: length)) { value, part, _ in
            guard let size = (value as? EmojiAttachment)?.source.utf16.count else { return }
            emoji.append((part.location + extra, size, part.location))
            extra += size - 1
        }
        return { [length] typed in
            guard let last = emoji.last(where: { $0.typed <= typed }) else { return min(typed, length) }
            return min(typed < last.typed + last.size ? last.shown + (typed == last.typed ? 0 : 1) : last.shown + 1 + typed - last.typed - last.size, length)
        }
    }

    // Two of the same emoji in a row are separate attachments, so each one is found by its own picture.
    static func drawn(_ text: String, _ attributes: [NSAttributedString.Key: Any], font: UIFont, picture: (String) -> CGImage?) -> NSAttributedString {
        let out = NSMutableAttributedString()
        var (from, i) = (text.startIndex, text.startIndex)
        while i < text.endIndex {
            var end = text.index(after: i)
            if text[i] == ":", let close = text[end...].firstIndex(where: { !($0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_")) }), text[close] == ":", close > end { end = text.index(after: close) }
            let source = String(text[i ..< end])
            if let image = picture(source) {
                out.append(NSAttributedString(string: String(text[from ..< i]), attributes: attributes))
                let one = NSMutableAttributedString(attachment: EmojiAttachment(source, image, font: font))
                one.addAttributes(attributes, range: NSRange(location: 0, length: one.length))
                out.append(one)
                from = end
            } else { end = text.index(after: i) }
            i = end
        }
        out.append(NSAttributedString(string: String(text[from...]), attributes: attributes))
        return out
    }
}

// Copies the characters, not the pictures.
final class EmojiTextView: UITextView {
    override func copy(_ sender: Any?) { UIPasteboard.general.string = attributedText.typed(in: selectedRange) }

    override func cut(_ sender: Any?) {
        copy(sender)
        if let range = selectedTextRange { replace(range, withText: "") }
    }
}
