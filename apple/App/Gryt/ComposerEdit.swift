import Foundation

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

    mutating func replace(_ range: NSRange, with body: String) {
        guard let span = Range(range, in: text) else { return }
        text.replaceSubrange(span, with: body)
        selection = NSRange(location: range.location + body.utf16.count, length: 0)
    }

    mutating func format(_ mark: String) {
        guard let span = Range(selection, in: text) else { return }
        let before = text[..<span.lowerBound]
        let after = text[span.upperBound...]
        let selected = text[span]
        if mark.hasSuffix(" ") {
            let from = before.lastIndex(of: "\n").map { text.index(after: $0) } ?? text.startIndex
            let to = after.firstIndex(of: "\n") ?? text.endIndex
            let lines = text[from..<to].components(separatedBy: "\n")
            let filled = lines.filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
            let remove = !filled.isEmpty && filled.allSatisfy { $0.hasPrefix(mark) }
            let result = lines.map { line in
                if line.trimmingCharacters(in: .whitespaces).isEmpty { return line }
                if remove { return String(line.dropFirst(mark.count)) }
                return mark + (mark.hasPrefix("#") ? line.replacingOccurrences(of: "^#{1,3} ", with: "", options: .regularExpression) : line)
            }.joined(separator: "\n")
            selection = NSRange(location: before[..<from].utf16.count, length: result.utf16.count)
            text.replaceSubrange(from..<to, with: result)
        } else if mark == "[]" {
            if before.hasSuffix("["), after.hasPrefix("]("), let end = after.firstIndex(of: ")") {
                text = "\(before.dropLast())\(selected)\(after[after.index(after: end)...])"
                selection.location -= 1
            } else {
                text = "\(before)[\(selected)]()\(after)"
                selection = NSRange(location: NSMaxRange(selection) + 3, length: 0)
            }
        } else {
            let stars = min(before.reversed().prefix { $0 == "*" }.count, after.prefix { $0 == "*" }.count)
            let remove = mark == "*" ? stars % 2 == 1 : before.hasSuffix(mark) && after.hasPrefix(mark)
            if remove {
                text = "\(before.dropLast(mark.count))\(selected)\(after.dropFirst(mark.count))"
                selection.location -= mark.utf16.count
            } else {
                text = "\(before)\(mark)\(selected)\(mark)\(after)"
                selection.location += mark.utf16.count
            }
        }
    }
}
