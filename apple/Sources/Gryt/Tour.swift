import CoreGraphics
import Foundation
import GrytFFI

public struct TourStep: Decodable, Sendable, Equatable {
    public let id: String
    public let target: String
    public let title: String
    public let body: String
    public let mood: String
    public let point: Bool
    public let enter: String?
}

public struct TourScript: Decodable, Sendable {
    public let steps: [TourStep]
    public let hello: String
    public let bye: String
    public let ownerSteps: [TourStep]
    public let ownerHello: String
    public let ownerBye: String
    public let halo: Double
    public let settleMs: Int
    public let pollMs: Int
    public let targetWaitMs: Int
    public let promptGraceMs: Int
    public let helloMs: Int
    public let byeMs: Int
    public let flyMs: Int
    public let forceMs: Int
    public let size: Double
    public let viewbox: Double
    public let owl: [String: [[OwlNumber]]]

    private enum CodingKeys: String, CodingKey {
        case steps, hello, bye, halo, size, viewbox, owl
        case ownerSteps = "owner_steps", ownerHello = "owner_hello", ownerBye = "owner_bye", settleMs = "settle_ms", pollMs = "poll_ms"
        case targetWaitMs = "target_wait_ms", promptGraceMs = "prompt_grace_ms", helloMs = "hello_ms", byeMs = "bye_ms", flyMs = "fly_ms", forceMs = "force_ms"
    }
}

public enum OwlNumber: Decodable, Sendable, Equatable {
    case op(String)
    case n(Double)
    public init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let s = try? c.decode(String.self) { self = .op(s) } else { self = .n(try c.decode(Double.self)) }
    }
}

public struct TourPlace: Decodable, Sendable, Equatable {
    public let x: Double
    public let y: Double
    public let mirrored: Bool
    public let stack: String?
    public let columnLeft: Double
    public let columnWidth: Double
    public let above: Bool

    private enum CodingKeys: String, CodingKey {
        case x, y, mirrored, stack, above
        case columnLeft = "column_left", columnWidth = "column_width"
    }
}

public struct OwlPose: Encodable, Sendable {
    public var lookX = 0.0, lookY = 0.0, rise = 0.0, arm = 0.0, aim = 0.0, shift = 0.0, paws = 0.0, now = 0.0
    public var left = false, talking = false, still = false
    public var mood = "open"
    public init() {}

    private enum CodingKeys: String, CodingKey {
        case rise, arm, aim, shift, paws, now, left, talking, still, mood
        case lookX = "look_x", lookY = "look_y"
    }
}

public struct OwlShape: Decodable, Sendable {
    public enum Path: Decodable, Sendable {
        case named(String)
        case inline([[OwlNumber]])
        public init(from decoder: Decoder) throws {
            let c = try decoder.singleValueContainer()
            if let s = try? c.decode(String.self) { self = .named(s) } else { self = .inline(try c.decode([[OwlNumber]].self)) }
        }
    }
    public let path: Path
    public let fill: String?
    public let stroke: String?
    public let width: Double?
    public let opacity: Double
    public let t: [Double]
    public let clip: Bool
}

private struct Placed: Decodable { let place: TourPlace }
private struct Drawn: Decodable { let shapes: [OwlShape] }

// Answered at once by a bare session with no server: the tour asks once per frame.
@MainActor public enum Tour {
    private static let handle: OpaquePointer? = gryt_session_new("{}", nil)

    private static func ask<T: Decodable>(_ command: [String: Any], _: T.Type) -> T? {
        guard let handle, let data = try? JSONSerialization.data(withJSONObject: command),
              gryt_session_send_json(handle, String(decoding: data, as: UTF8.self)) == 0,
              let json = gryt_session_poll_event_json(handle) else { return nil }
        defer { gryt_string_free(json) }
        return try? JSONDecoder().decode(T.self, from: Data(String(cString: json).utf8))
    }

    public static func script() -> TourScript? { ask(["type": "tour_script"], TourScript.self) }

    public static func place(target: CGRect?, size: CGSize, columnHeight: Double) -> TourPlace? {
        var command: [String: Any] = ["type": "tour_place", "width": size.width, "height": size.height, "column_height": columnHeight]
        if let t = target { command["target"] = ["x": t.minX, "y": t.minY, "width": t.width, "height": t.height] }
        return ask(command, Placed.self)?.place
    }

    public static func owl(_ pose: OwlPose) -> [OwlShape] {
        guard let data = try? JSONEncoder().encode(pose), let p = try? JSONSerialization.jsonObject(with: data) else { return [] }
        return ask(["type": "guide_owl", "pose": p], Drawn.self)?.shapes ?? []
    }
}
