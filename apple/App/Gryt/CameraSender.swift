import AVFoundation
import Gryt
import VideoToolbox

// Your camera encoded to H.264 for the call, and shown on your own tile; the simulator has no camera, so it draws a moving test picture.
nonisolated final class CameraSender: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate, @unchecked Sendable {
    private let session: GrytSession
    private let me: String
    private let queue = DispatchQueue(label: "camera")
    private var capture: AVCaptureSession?
    private var encoder: VTCompressionSession?
    private var keyframe = true
    private var stopped = false
    private var timer: DispatchSourceTimer?

    init(session: GrytSession, me: String) {
        (self.session, self.me) = (session, me)
    }

    func start(front: Bool, failed: @escaping @MainActor (String) -> Void) {
        #if targetEnvironment(simulator)
        queue.async { self.drawTestPicture() }
        #else
        AVCaptureDevice.requestAccess(for: .video) { granted in
            guard granted else {
                Task { @MainActor in failed("Gryt can't use the camera. Allow it in Settings.") }
                return
            }
            self.queue.async {
                guard !self.stopped else { return }
                if !self.open(front: front) { Task { @MainActor in failed("The camera didn't start.") } }
            }
        }
        #endif
    }

    func stop() {
        queue.async {
            self.stopped = true
            self.capture?.stopRunning()
            self.timer?.cancel()
            if let encoder = self.encoder { VTCompressionSessionInvalidate(encoder) }
            (self.capture, self.timer, self.encoder) = (nil, nil, nil)
        }
    }

    private func open(front: Bool) -> Bool {
        guard let device = AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: front ? .front : .back),
              let input = try? AVCaptureDeviceInput(device: device) else { return false }
        let capture = AVCaptureSession()
        capture.sessionPreset = .hd1280x720
        let output = AVCaptureVideoDataOutput()
        output.alwaysDiscardsLateVideoFrames = true
        output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarFullRange]
        output.setSampleBufferDelegate(self, queue: queue)
        guard capture.canAddInput(input), capture.canAddOutput(output) else { return false }
        capture.addInput(input)
        capture.addOutput(output)
        if let link = output.connection(with: .video), link.isVideoRotationAngleSupported(90) { link.videoRotationAngle = 90 }
        capture.startRunning()
        self.capture = capture
        return true
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection) {
        if let pixels = CMSampleBufferGetImageBuffer(sample) { encode(pixels) }
    }

    private func drawTestPicture() {
        let (width, height) = (1280, 720)
        var n = 0
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now(), repeating: .milliseconds(33))
        timer.setEventHandler { [weak self] in
            var made: CVPixelBuffer?
            CVPixelBufferCreate(nil, width, height, kCVPixelFormatType_32BGRA, nil, &made)
            guard let self, let pixels = made else { return }
            CVPixelBufferLockBaseAddress(pixels, [])
            let context = CGContext(data: CVPixelBufferGetBaseAddress(pixels), width: width, height: height, bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(pixels), space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
            context?.setFillColor(CGColor(red: 0.2, green: 0.25, blue: 0.6, alpha: 1))
            context?.fill(CGRect(x: 0, y: 0, width: width, height: height))
            context?.setFillColor(CGColor(red: 1, green: 0.8, blue: 0.3, alpha: 1))
            context?.fill(CGRect(x: n * 8 % width, y: 0, width: 32, height: height))
            CVPixelBufferUnlockBaseAddress(pixels, [])
            n += 1
            self.encode(pixels)
        }
        timer.resume()
        self.timer = timer
    }

    private func encode(_ pixels: CVPixelBuffer) {
        guard !stopped else { return }
        if encoder == nil { encoder = makeEncoder(width: CVPixelBufferGetWidth(pixels), height: CVPixelBufferGetHeight(pixels)) }
        guard let encoder else { return }
        let options = keyframe ? [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary : nil
        keyframe = false
        VTCompressionSessionEncodeFrame(encoder, imageBuffer: pixels, presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()), duration: .invalid, frameProperties: options, infoFlagsOut: nil) { [weak self] status, _, sample in
            guard status == noErr, let sample, let self else { return }
            self.queue.async { self.send(sample) }
        }
    }

    private func makeEncoder(width: Int, height: Int) -> VTCompressionSession? {
        var made: VTCompressionSession?
        guard VTCompressionSessionCreate(allocator: nil, width: Int32(width), height: Int32(height), codecType: kCMVideoCodecType_H264, encoderSpecification: nil, imageBufferAttributes: nil, compressedDataAllocator: nil, outputCallback: nil, refcon: nil, compressionSessionOut: &made) == noErr, let made else { return nil }
        let settings: [CFString: Any] = [
            kVTCompressionPropertyKey_RealTime: true,
            kVTCompressionPropertyKey_AllowFrameReordering: false,
            kVTCompressionPropertyKey_ProfileLevel: kVTProfileLevel_H264_Main_AutoLevel,
            kVTCompressionPropertyKey_AverageBitRate: 1_500_000,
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
        if frame.withUnsafeBytes({ session.sendVideo(track: 0, keyframe: key, data: $0) }) == true { keyframe = true }
        frame.withUnsafeBufferPointer { VideoFeed.shared.frame(user: me, track: 0, codec: 1, data: $0) }
    }
}
