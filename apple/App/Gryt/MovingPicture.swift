import ImageIO
import SwiftUI

// A GIF, WebP or other picture with frames. It runs only while a view keeps reading it, and every copy stays in step.
@MainActor @Observable final class MovingPicture {
    private(set) var frame: UIImage
    @ObservationIgnored private let frames: Frames
    @ObservationIgnored private var read = Date.distantPast
    @ObservationIgnored private var running: Task<Void, Never>?

    init?(_ frames: Frames?, _ first: UIImage?) {
        guard let frames, let first else { return nil }
        (self.frames, frame) = (frames, first)
    }

    var cost: Int { frames.keeps ? frames.bytes : frames.bytes / max(frames.delays.count, 1) }

    func current() -> UIImage {
        read = .now
        if running == nil, !UIAccessibility.isReduceMotionEnabled { running = Task { [weak self] in await self?.run() } }
        return frame
    }

    private func run() async {
        while !Task.isCancelled, read.timeIntervalSinceNow > -1.5 {
            guard UIApplication.shared.applicationState == .active else {
                read = .now
                try? await Task.sleep(for: .milliseconds(500))
                continue
            }
            let (at, left) = Frames.place(frames.delays, Int(Date.now.timeIntervalSince1970 * 1000))
            let frames = frames
            if let next = await Task.detached(operation: { frames.image(at) }).value, next !== frame { frame = next }
            try? await Task.sleep(for: .milliseconds(max(left, 16)))
        }
        running = nil
    }
}

final class Frames: @unchecked Sendable {
    let delays: [Int]
    let bytes: Int
    let keeps: Bool
    private let source: CGImageSource
    private let side: CGFloat
    private let lock = NSLock()
    private var kept: [Int: UIImage] = [:]

    init?(_ data: Data, within: CGFloat = ServerFiles.whole) {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil), CGImageSourceGetCount(source) > 1,
              let first = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let w = first[kCGImagePropertyPixelWidth] as? CGFloat, let h = first[kCGImagePropertyPixelHeight] as? CGFloat, w > 0, h > 0 else { return nil }
        let count = CGImageSourceGetCount(source)
        side = min(max(w, h), within)
        let scale = side / max(w, h)
        bytes = Int(w * scale * h * scale) * 4 * count
        // Small ones stay decoded; a big one is read frame by frame.
        keeps = bytes < 24 << 20
        delays = (0 ..< count).map { Self.delay(source, $0) }
        self.source = source
    }

    func image(_ at: Int) -> UIImage? {
        lock.lock()
        defer { lock.unlock() }
        if let image = kept[at] { return image }
        let options = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceShouldCacheImmediately: true, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: side] as CFDictionary
        guard let made = CGImageSourceCreateThumbnailAtIndex(source, at, options) else { return nil }
        let image = UIImage(cgImage: made)
        if keeps { kept[at] = image }
        return image
    }

    // Each format has its own dictionary with the same two keys. No time, or next to none, is a browser's 100 ms.
    private static func delay(_ source: CGImageSource, _ at: Int) -> Int {
        let all = CGImageSourceCopyPropertiesAtIndex(source, at, nil) as? [String: Any] ?? [:]
        let times = all.values.compactMap { $0 as? [String: Any] }.compactMap { d in [d["UnclampedDelayTime"], d["DelayTime"]].compactMap { ($0 as? NSNumber)?.doubleValue }.first { $0 > 0 } }
        let ms = Int(((times.first ?? 0) * 1000).rounded())
        return ms <= 10 ? 100 : ms
    }

    static func place(_ delays: [Int], _ now: Int) -> (at: Int, left: Int) {
        var left = now % max(delays.reduce(0, +), 1)
        for (i, d) in delays.enumerated() {
            if left < d { return (i, d - left) }
            left -= d
        }
        return (0, 1)
    }
}
