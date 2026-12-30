import AVFoundation
import Gryt

// Your camera encoded to H.264 for the call, and shown on your own tile; the simulator has no camera, so it draws a moving test picture.
nonisolated final class CameraSender: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate, @unchecked Sendable {
    private let queue = DispatchQueue(label: tr("camera"))
    private var capture: AVCaptureSession?
    private let encoder: H264Sender
    private var stopped = false
    private var timer: DispatchSourceTimer?

    init(session: GrytSession, me: String) {
        encoder = H264Sender(session: session, me: me, track: 0, kbps: 1500, queue: queue)
    }

    func start(front: Bool, failed: @escaping @MainActor (String) -> Void) {
        #if targetEnvironment(simulator)
        queue.async { self.drawTestPicture() }
        #else
        AVCaptureDevice.requestAccess(for: .video) { granted in
            guard granted else {
                Task { @MainActor in failed(tr("Gryt can't use the camera. Allow it in Settings.")) }
                return
            }
            self.queue.async {
                guard !self.stopped else { return }
                if !self.open(front: front) { Task { @MainActor in failed(tr("The camera didn't start.")) } }
            }
        }
        #endif
    }

    func stop() {
        queue.async {
            self.stopped = true
            self.capture?.stopRunning()
            self.timer?.cancel()
            self.encoder.stop()
            (self.capture, self.timer) = (nil, nil)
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
        if let pixels = CMSampleBufferGetImageBuffer(sample) { encoder.encode(pixels) }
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
            self.encoder.encode(pixels)
        }
        timer.resume()
        self.timer = timer
    }
}
