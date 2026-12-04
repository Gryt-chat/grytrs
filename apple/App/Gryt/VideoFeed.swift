import AVFoundation
import Gryt
import SwiftUI

// Frames from the call, handed to whichever tile shows that person's camera or window.
nonisolated final class VideoFeed: @unchecked Sendable {
    static let shared = VideoFeed()
    private let lock = NSLock()
    private var screens: [String: [VideoSink]] = [:]

    // Each new screen asks again, which brings a keyframe; the stream stops when the last one goes.
    @MainActor func add(_ sink: VideoSink, connection: ServerConnection, user: String, track: Int) {
        lock.withLock { screens["\(user)/\(track)", default: []].append(sink) }
        if user != connection.me { connection.watch(user: user, track: track, on: true) }
    }

    @MainActor func remove(_ sink: VideoSink, connection: ServerConnection, user: String, track: Int) {
        let left = lock.withLock {
            screens["\(user)/\(track)"]?.removeAll { $0 === sink }
            return screens["\(user)/\(track)"]?.count ?? 0
        }
        if left == 0, user != connection.me { connection.watch(user: user, track: track, on: false) }
    }

    func frame(user: String, track: UInt8, codec: UInt8, data: UnsafeBufferPointer<UInt8>) {
        guard codec == 1 else { return }
        let sinks = lock.withLock { screens["\(user)/\(track)"] ?? [] }
        for sink in sinks { sink.enqueue(annexB: data) }
    }
}

final class VideoScreen: UIView {
    override class var layerClass: AnyClass { AVSampleBufferDisplayLayer.self }
    lazy var sink = VideoSink((layer as! AVSampleBufferDisplayLayer).sampleBufferRenderer)
}

// H.264 in Annex B made into the length-prefixed samples AVSampleBufferDisplayLayer decodes; called on the call's thread.
nonisolated final class VideoSink: @unchecked Sendable {
    private let renderer: AVSampleBufferVideoRenderer
    private var format: CMVideoFormatDescription?
    var sized: (@MainActor (CGSize) -> Void)?

    init(_ renderer: AVSampleBufferVideoRenderer) { self.renderer = renderer }

    func enqueue(annexB data: UnsafeBufferPointer<UInt8>) {
        var (sps, pps, avcc) = ([UInt8](), [UInt8](), [UInt8]())
        for nal in VideoSink.units(data) {
            switch nal.first.map({ $0 & 0x1f }) {
            case 7: sps = Array(nal)
            case 8: pps = Array(nal)
            default:
                withUnsafeBytes(of: UInt32(nal.count).bigEndian) { avcc += $0 }
                avcc += nal
            }
        }
        if !sps.isEmpty, !pps.isEmpty, let next = VideoSink.format(sps: sps, pps: pps) {
            let (was, now) = (format.map(CMVideoFormatDescriptionGetDimensions), CMVideoFormatDescriptionGetDimensions(next))
            format = next
            if let sized, was?.width != now.width || was?.height != now.height {
                Task { @MainActor in sized(CGSize(width: Int(now.width), height: Int(now.height))) }
            }
        }
        guard let format, !avcc.isEmpty, let sample = VideoSink.sample(avcc, format: format) else { return }
        if renderer.status == .failed { renderer.flush() }
        renderer.enqueue(sample)
    }

    static func units(_ data: UnsafeBufferPointer<UInt8>) -> [ArraySlice<UInt8>] {
        let bytes = Array(data)
        var starts: [(at: Int, code: Int)] = []
        var i = 0
        while i + 3 <= bytes.count {
            if bytes[i] == 0, bytes[i + 1] == 0, bytes[i + 2] == 1 {
                starts.append((i + 3, i > 0 && bytes[i - 1] == 0 ? 4 : 3))
                i += 3
            } else {
                i += 1
            }
        }
        return starts.enumerated().map { n, s in
            let end = n + 1 < starts.count ? starts[n + 1].at - starts[n + 1].code : bytes.count
            return bytes[s.at..<max(s.at, end)]
        }.filter { !$0.isEmpty }
    }

    private static func format(sps: [UInt8], pps: [UInt8]) -> CMVideoFormatDescription? {
        var format: CMVideoFormatDescription?
        let status = sps.withUnsafeBufferPointer { s in
            pps.withUnsafeBufferPointer { p in
                let sets = [s.baseAddress!, p.baseAddress!]
                let sizes = [sps.count, pps.count]
                return CMVideoFormatDescriptionCreateFromH264ParameterSets(allocator: nil, parameterSetCount: 2, parameterSetPointers: sets, parameterSetSizes: sizes, nalUnitHeaderLength: 4, formatDescriptionOut: &format)
            }
        }
        return status == noErr ? format : nil
    }

    private static func sample(_ avcc: [UInt8], format: CMVideoFormatDescription) -> CMSampleBuffer? {
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: avcc.count, blockAllocator: nil, customBlockSource: nil, offsetToData: 0, dataLength: avcc.count, flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block) == noErr,
              let block, avcc.withUnsafeBytes({ CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: avcc.count) }) == noErr else { return nil }
        var sample: CMSampleBuffer?
        var size = avcc.count
        guard CMSampleBufferCreateReady(allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1, sampleTimingEntryCount: 0, sampleTimingArray: nil, sampleSizeEntryCount: 1, sampleSizeArray: &size, sampleBufferOut: &sample) == noErr, let sample else { return nil }
        if let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true), CFArrayGetCount(attachments) > 0 {
            let dict = unsafeBitCast(CFArrayGetValueAtIndex(attachments, 0), to: CFMutableDictionary.self)
            CFDictionarySetValue(dict, Unmanaged.passUnretained(kCMSampleAttachmentKey_DisplayImmediately).toOpaque(), Unmanaged.passUnretained(kCFBooleanTrue).toOpaque())
        }
        return sample
    }
}

// Asks the call for someone's camera (track 0) or window (1 and up) while it's on screen, and draws it.
struct VideoView: UIViewRepresentable {
    let connection: ServerConnection
    let user: String
    let track: Int
    var fill = false
    var sized: (@MainActor (CGSize) -> Void)?

    func makeUIView(context: Context) -> VideoScreen {
        let screen = VideoScreen()
        screen.backgroundColor = .black
        (screen.layer as! AVSampleBufferDisplayLayer).videoGravity = fill ? .resizeAspectFill : .resizeAspect
        screen.sink.sized = sized
        context.coordinator.sink = screen.sink
        VideoFeed.shared.add(screen.sink, connection: connection, user: user, track: track)
        return screen
    }

    func updateUIView(_ screen: VideoScreen, context: Context) {}

    static func dismantleUIView(_ screen: VideoScreen, coordinator: Coordinator) {
        coordinator.stop()
    }

    func makeCoordinator() -> Coordinator { Coordinator(connection: connection, user: user, track: track) }

    final class Coordinator {
        let connection: ServerConnection
        let user: String
        let track: Int
        var sink: VideoSink?
        init(connection: ServerConnection, user: String, track: Int) { (self.connection, self.user, self.track) = (connection, user, track) }
        @MainActor func stop() {
            if let sink { VideoFeed.shared.remove(sink, connection: connection, user: user, track: track) }
        }
    }
}
