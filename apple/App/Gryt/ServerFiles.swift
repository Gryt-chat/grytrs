import Gryt
import SwiftUI

// Pictures from a server. Its links lapse after a few minutes, so a load that fails asks for a new one and tries again.
@MainActor final class ServerFiles {
    static let shared = ServerFiles()
    nonisolated static let whole: CGFloat = 900
    // An emoji's frames at full size are about 20 MB, and a picker shows dozens.
    nonisolated static let emoji: CGFloat = 160
    // A face in a list, 56 points at three pixels each.
    nonisolated static let face: CGFloat = 168
    var ask: (URL) -> Bool = { _ in false }
    private let held = NSCache<NSString, Entry>()

    final class Entry {
        let still: UIImage
        let moving: MovingPicture?
        init(still: UIImage, moving: MovingPicture?) { (self.still, self.moving) = (still, moving) }
        @MainActor func now(_ moves: Bool) -> UIImage { moves ? moving?.current() ?? still : still }
    }
    private var waiting: [String: [CheckedContinuation<URL?, Never>]] = [:]

    private init() { held.totalCostLimit = 128 << 20 }

    // Without what signs a link, which changes, but with the version of a picture that keeps its address.
    func key(_ url: URL, _ side: CGFloat = whole) -> String {
        let version = url.query?.split(separator: "&").first { $0.hasPrefix("v=") } ?? ""
        return "\(url.host() ?? "")\(url.path)\(version)\(url.query?.contains("thumb=1") == true ? "#t" : "")#\(Int(side))"
    }
    func entry(_ url: URL?, _ side: CGFloat = whole) -> Entry? { url.flatMap { held.object(forKey: key($0, side) as NSString) } }

    // The picture now: a moving one's current frame, and reading it here keeps it going.
    func ready(_ url: URL?, moves: Bool = false, side: CGFloat = whole) -> UIImage? { entry(url, side)?.now(moves) }

    func load(_ url: URL, side: CGFloat = whole) async -> Entry? {
        if let entry = entry(url, side) { return entry }
        guard let data = await bytes(url) else { return nil }
        let (image, frames, first) = await Task.detached { () -> (UIImage?, Frames?, UIImage?) in
            // Faces in a list stand still, so their frames are never read.
            if side == Self.face { return (UIImage.still(data, within: side), nil, nil) }
            let frames = Frames(data, within: side)
            return (UIImage(data: data)?.preparingForDisplay(), frames, frames?.image(0))
        }.value
        guard let image else { return nil }
        let moving = MovingPicture(frames, first)
        let entry = Entry(still: image, moving: moving)
        held.setObject(entry, forKey: key(url, side) as NSString, cost: Int(image.size.width * image.scale * image.size.height * image.scale) * 4 + (moving?.cost ?? 0))
        return entry
    }

    func fresh(_ url: URL) async -> URL? {
        guard url.scheme?.hasPrefix("http") == true else { return nil }
        let name = url.absoluteString
        return await withCheckedContinuation { then in
            let first = waiting[name] == nil
            waiting[name, default: []].append(then)
            guard first else { return }
            if !ask(url) { return answer(name, nil) }
            Task {
                try? await Task.sleep(for: .seconds(4))
                answer(name, nil)
            }
        }
    }

    func answer(_ name: String, _ fresh: URL?) { (waiting.removeValue(forKey: name) ?? []).forEach { $0.resume(returning: fresh) } }

    private func bytes(_ url: URL) async -> Data? {
        if ["gryt-owl", "gryt-scene", "gryt-swatch"].contains(url.scheme) { return await OwlArt.shared.png(url) }
        if let data = await get(url) { return data }
        guard !Task.isCancelled, let again = await fresh(url) else { return nil }
        return await get(again)
    }

    private func get(_ url: URL) async -> Data? {
        guard let (data, response) = try? await URLSession.shared.data(from: url) else { return nil }
        return url.isFileURL || (response as? HTTPURLResponse)?.statusCode == 200 ? data : nil
    }
}

// The colours of a picture that's on its way, softly pulsing in its place, as on desktop.
struct Blur: View {
    @Environment(\.accessibilityReduceMotion) private var still
    let png: String?
    @State private var low = false
    private static let made = NSCache<NSString, UIImage>()

    private var image: UIImage? {
        guard let png else { return nil }
        if let done = Self.made.object(forKey: png as NSString) { return done }
        guard let image = Data(base64Encoded: png).flatMap(UIImage.init(data:)) else { return nil }
        Self.made.setObject(image, forKey: png as NSString)
        return image
    }

    var body: some View {
        Group {
            if let image { Image(uiImage: image).resizable().interpolation(.high) } else { Theme.surfaceRaised }
        }
        .opacity(low ? 0.6 : 1)
        .onAppear { if !still { withAnimation(.easeInOut(duration: 0.9).repeatForever()) { low = true } } }
        .accessibilityHidden(true)
    }
}

extension UIImage {
    // Unpacked no bigger than it's drawn.
    static func still(_ data: Data, within side: CGFloat) -> UIImage? {
        let options = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceShouldCacheImmediately: true, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: side] as CFDictionary
        guard let source = CGImageSourceCreateWithData(data as CFData, nil), let made = CGImageSourceCreateThumbnailAtIndex(source, 0, options) else { return UIImage(data: data)?.preparingForDisplay() }
        return UIImage(cgImage: made)
    }
}

struct ServerImage<Shown: View, Waiting: View>: View {
    let url: URL?
    var moves = false
    var side = ServerFiles.whole
    var fades = false
    @ViewBuilder let shown: (Image) -> Shown
    @ViewBuilder let waiting: (_ failed: Bool) -> Waiting
    // Held here too, so a full cache can't take away a picture that's on screen.
    @State private var mine: (key: String, entry: ServerFiles.Entry)?
    @State private var failed = false

    var body: some View {
        let entry = ServerFiles.shared.entry(url, side) ?? url.flatMap { mine?.key == ServerFiles.shared.key($0, side) ? mine?.entry : nil }
        Group {
            if let image = entry?.now(moves) { shown(Image(uiImage: image)) } else { waiting(failed) }
        }
        .task(id: url) {
            guard let url else { return }
            let key = ServerFiles.shared.key(url, side)
            if mine?.key == key { return }
            failed = false
            if let entry = await ServerFiles.shared.load(url, side: side) { withAnimation(fades ? .easeOut(duration: 0.2) : nil) { mine = (key, entry) } } else if !Task.isCancelled { failed = true }
        }
    }
}
