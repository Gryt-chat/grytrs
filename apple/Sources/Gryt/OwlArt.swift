import Foundation
import GrytFFI

// Draws the owls behind gryt-owl: pictures, away from the main thread.
public actor OwlArt {
    public static let shared = OwlArt()
    public static func url(_ nickname: String) -> URL? { nickname.addingPercentEncoding(withAllowedCharacters: .alphanumerics).flatMap { URL(string: "gryt-owl:/\($0)") } }

    private let handle: OpaquePointer? = gryt_session_new("{}", nil)

    public func png(_ url: URL) -> Data? {
        guard let handle, let command = try? JSONSerialization.data(withJSONObject: ["type": "owl_png", "url": url.absoluteString]),
              gryt_session_send_json(handle, String(decoding: command, as: UTF8.self)) == 0,
              let json = gryt_session_poll_event_json(handle) else { return nil }
        defer { gryt_string_free(json) }
        struct Drawn: Decodable { let png: Data? }
        let decoder = JSONDecoder()
        decoder.dataDecodingStrategy = .base64
        return try? decoder.decode(Drawn.self, from: Data(String(cString: json).utf8)).png
    }
}
