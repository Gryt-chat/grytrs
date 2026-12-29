import Foundation
import Gryt

struct ComposerEdit: Equatable {
    var text: String
    var selection: NSRange

    var query: (trigger: Character, term: String, range: NSRange)? {
        guard selection.length == 0, let caret = Range(selection, in: text)?.lowerBound else { return nil }
        let before = text[..<caret]
        guard let start = before.lastIndex(where: { "@#: \n".contains($0) }),
              "@#".contains(text[start]),
              start == text.startIndex || text[text.index(before: start)].isWhitespace || text[text.index(before: start)] == "(" else { return nil }
        return (text[start], String(text[text.index(after: start)..<caret]), NSRange(start..<caret, in: text))
    }

    // What follows a : that isn't closed yet, from two letters.
    var emojiQuery: (term: String, range: NSRange)? {
        guard selection.length == 0, let caret = Range(selection, in: text)?.lowerBound else { return nil }
        let start = text[..<caret].lastIndex(where: \.isWhitespace).map { text.index(after: $0) } ?? text.startIndex
        let term = text[start ..< caret].dropFirst()
        guard text[start ..< caret].first == ":", term.count >= 2, !term.contains(":") else { return nil }
        return (String(term), NSRange(start ..< caret, in: text))
    }

    mutating func replace(_ range: NSRange, with body: String) {
        guard let span = Range(range, in: text) else { return }
        text.replaceSubrange(span, with: body)
        selection = NSRange(location: range.location + body.utf16.count, length: 0)
    }

    @MainActor mutating func format(_ format: String) {
        if let next = Tour.format(text, selection, format) { (text, selection) = next }
    }
}
