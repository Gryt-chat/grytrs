import Foundation
import GrytFFI
import os

public struct Language: Decodable, Sendable, Equatable {
    public let code: String
    public let name: String

    public init(code: String, name: String) {
        (self.code, self.name) = (code, name)
    }
}

public struct LanguageOffer: Decodable, Sendable, Equatable {
    public enum State: String, Decodable, Sendable { case away, getting, failed, here, wanted }
    public let code: String
    public let name: String
    public let english: String
    public let hello: String
    public let done: Int
    public let size: String
    public let state: State
    public let percent: Int?
}

// What the app and its extensions share.
public enum AppGroup {
    private static var id: String? { Bundle.main.object(forInfoDictionaryKey: "GrytAppGroup") as? String }
    public static var defaults: UserDefaults? { id.flatMap(UserDefaults.init(suiteName:)) }
    public static var themes: URL {
        let shared = id.flatMap { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: $0) }?.appending(path: "Library/Caches")
        return (shared ?? .cachesDirectory).appending(path: "themes")
    }
}

public enum Lang {
    private struct Answer: Decodable, Sendable {
        var code = "en"
        var spoken = "en"
        var settling = false
        var languages: [Language] = []
        var lines: [String: [String]] = [:]
        var offers: [LanguageOffer] = []
        var locale = Locale.current
        enum CodingKeys: CodingKey { case code, spoken, settling, languages, offers, lines }
    }

    private static let current = OSAllocatedUnfairLock(initialState: Answer())

    // "system" or a code, from the next tr on. Whatever is on screen has to be drawn again.
    // True when the texts are other ones than before.
    @discardableResult public static func set(_ choice: String, unfinished: Bool = false) -> Bool {
        let ask: [String: Any] = ["choice": choice, "system": Locale.preferredLanguages, "unfinished": unfinished, "dir": AppGroup.themes.path]
        guard let json = try? JSONSerialization.data(withJSONObject: ask), let raw = gryt_lang(String(decoding: json, as: UTF8.self)) else { return false }
        defer { gryt_string_free(raw) }
        guard var answer = try? JSONDecoder().decode(Answer.self, from: Data(String(cString: raw).utf8)) else { return false }
        var parts = Locale.Components(locale: .current)
        parts.languageComponents = Locale.Language.Components(identifier: answer.code == "en-XA" ? "en" : answer.code)
        answer.locale = Locale(components: parts)
        return current.withLock { [answer] in
            defer { $0 = answer }
            return $0.lines != answer.lines
        }
    }

    public static var code: String { current.withLock { $0.code } }
    // The phone's own language, or the nearest there is.
    public static var spoken: String { current.withLock { $0.spoken } }
    // The phone's own language may still arrive.
    public static var settling: Bool { current.withLock { $0.settling } }
    // The ones that are here.
    public static var languages: [Language] { current.withLock { $0.languages } }
    public static var offers: [LanguageOffer] { current.withLock { $0.offers } }

    // set tells what's left.
    public static func remove(_ code: String) {
        guard let json = try? JSONEncoder().encode(["remove": code, "dir": AppGroup.themes.path]), let raw = gryt_lang(String(decoding: json, as: UTF8.self)) else { return }
        gryt_string_free(raw)
    }

    // The language on screen with the phone's own region and 12 or 24 hours, for dates and numbers.
    public static var locale: Locale { current.withLock { $0.locale } }

    fileprivate static func forms(_ context: String, _ english: String) -> [String]? {
        current.withLock { $0.lines[context.isEmpty ? english : "\(context)\u{4}\(english)"] }
    }
}

// Marks an English text that sits in a constant or a table. Where it's shown it goes through tr.
public func msg(_ english: String) -> String { english }

public func tr(_ english: String) -> String { trc("", english) }

public func trc(_ context: String, _ english: String) -> String { Lang.forms(context, english)?.first ?? english }

public func trf(_ english: String, _ gaps: [String: Any]) -> String { fill(tr(english), gaps) }

// {count} is the number itself unless you pass your own.
public func trn(_ n: Int, _ one: String, _ other: String, _ gaps: [String: Any] = [:]) -> String {
    let form = Int(gryt_lang_form(UInt64(n.magnitude)))
    let text = Lang.forms("", one).flatMap { $0.indices.contains(form) ? $0[form] : nil } ?? (n == 1 ? one : other)
    return fill(text, gaps.merging(["count": n]) { mine, _ in mine })
}

// Left to right in one go, so a name with {count} in it stays as it is.
private func fill(_ text: String, _ gaps: [String: Any]) -> String {
    var out = ""
    var rest = Substring(text)
    while let open = rest.firstIndex(of: "{") {
        out += rest[..<open]
        rest = rest[open...]
        guard let close = rest.firstIndex(of: "}") else { break }
        let value = gaps[String(rest[rest.index(after: open)..<close])]
        out += value.map { "\($0)" } ?? String(rest[...close])
        rest = rest[rest.index(after: close)...]
    }
    return out + rest
}
