import Gryt
import VideoToolbox

// Frames in, H.264 out to the call on one track. Everything runs on the queue it was made with.
nonisolated final class H264Sender: @unchecked Sendable {
    private let session: GrytSession
    private let me: String
    private let track: UInt8
    private let kbps: Int
    private let queue: DispatchQueue
    private var encoder: VTCompressionSession?
    private var size = (0, 0)
    private var keyframe = true
    private var stopped = false

    init(session: GrytSession, me: String, track: UInt8, kbps: Int, queue: DispatchQueue) {
        (self.session, self.me, self.track, self.kbps, self.queue) = (session, me, track, kbps, queue)
    }

    func stop() {
        stopped = true
        close()
    }

    private func close() {
        if let encoder { VTCompressionSessionInvalidate(encoder) }
        encoder = nil
    }

    func encode(_ pixels: CVPixelBuffer) {
        guard !stopped else { return }
        let now = (CVPixelBufferGetWidth(pixels), CVPixelBufferGetHeight(pixels))
        if encoder == nil || size != now {
            close()
            (encoder, size, keyframe) = (makeEncoder(width: now.0, height: now.1), now, true)
        }
        guard let encoder else { return }
        let options = keyframe ? [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary : nil
        keyframe = false
        let took = VTCompressionSessionEncodeFrame(encoder, imageBuffer: pixels, presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()), duration: .invalid, frameProperties: options, infoFlagsOut: nil) { [weak self] status, _, sample in
            guard status == noErr, let sample, let self else { return }
            self.queue.async { self.send(sample) }
        }
        // iOS can end the session while the app is in the background; the next frame makes a new one.
        if took != noErr { close() }
    }

    private func makeEncoder(width: Int, height: Int) -> VTCompressionSession? {
        var made: VTCompressionSession?
        guard VTCompressionSessionCreate(allocator: nil, width: Int32(width), height: Int32(height), codecType: kCMVideoCodecType_H264, encoderSpecification: nil, imageBufferAttributes: nil, compressedDataAllocator: nil, outputCallback: nil, refcon: nil, compressionSessionOut: &made) == noErr, let made else { return nil }
        let settings: [CFString: Any] = [
            kVTCompressionPropertyKey_RealTime: true,
            kVTCompressionPropertyKey_AllowFrameReordering: false,
            kVTCompressionPropertyKey_ProfileLevel: kVTProfileLevel_H264_Main_AutoLevel,
            kVTCompressionPropertyKey_AverageBitRate: kbps * 1000,
            kVTCompressionPropertyKey_ExpectedFrameRate: 30,
            kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration: 10,
        ]
        for (key, value) in settings { VTSessionSetProperty(made, key: key, value: value as CFTypeRef) }
        VTCompressionSessionPrepareToEncodeFrames(made)
        return made
    }

    private func send(_ sample: CMSampleBuffer) {
        guard !stopped, let block = CMSampleBufferGetDataBuffer(sample), let format = CMSampleBufferGetFormatDescription(sample) else { return }
        let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[CFString: Any]]
        let key = attachments?.first?[kCMSampleAttachmentKey_NotSync] as? Bool != true
        var frame = [UInt8]()
        let start: [UInt8] = [0, 0, 0, 1]
        if key {
            for i in 0..<2 {
                var set: UnsafePointer<UInt8>?
                var size = 0
                if CMVideoFormatDescriptionGetH264ParameterSetAtIndex(format, parameterSetIndex: i, parameterSetPointerOut: &set, parameterSetSizeOut: &size, parameterSetCountOut: nil, nalUnitHeaderLengthOut: nil) == noErr, let set {
                    frame += start + UnsafeBufferPointer(start: set, count: size)
                }
            }
        }
        var avcc = [UInt8](repeating: 0, count: CMBlockBufferGetDataLength(block))
        CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: avcc.count, destination: &avcc)
        var at = 0
        while at + 4 <= avcc.count {
            let length = avcc[at..<at + 4].reduce(0) { $0 << 8 | Int($1) }
            frame += start + avcc[at + 4..<min(at + 4 + length, avcc.count)]
            at += 4 + length
        }
        if frame.withUnsafeBytes({ session.sendVideo(track: track, keyframe: key, data: $0) }) == true { keyframe = true }
        frame.withUnsafeBufferPointer { VideoFeed.shared.frame(user: me, track: track, codec: 1, data: $0) }
    }
}
