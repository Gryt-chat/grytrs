import CoreImage
import CoreMedia
import Foundation
import ReplayKit

public final class SampleUploader: @unchecked Sendable {
    private static let context = CIContext(options: nil)
    private let connection: SocketConnection
    private let queue = DispatchQueue(label: "chat.gryt.broadcast.uploader")
    private let lock = NSLock()
    private var sending = false
    private var pending: Data?
    private var offset = 0

    public init(connection: SocketConnection) {
        self.connection = connection
    }

    @discardableResult
    public func send(sample: CMSampleBuffer) -> Bool { send { Self.frame(sample) } }

    @discardableResult
    public func send(picture: CIImage, orientation: UInt32) -> Bool { send { Self.frame(picture, orientation) } }

    private func send(_ make: () -> Data?) -> Bool {
        lock.lock()
        if sending {
            lock.unlock()
            return false
        }
        sending = true
        lock.unlock()
        guard let message = make() else {
            done()
            return false
        }
        queue.async { [self] in
            (pending, offset) = (message, 0)
            pump()
        }
        return true
    }

    private func done() {
        lock.lock()
        sending = false
        lock.unlock()
    }

    private func pump() {
        guard let data = pending else { return done() }
        while offset < data.count {
            let written = data.withUnsafeBytes { connection.write($0.baseAddress! + offset, data.count - offset) }
            if written < 0 {
                pending = nil
                return done()
            }
            if written == 0 {
                queue.asyncAfter(deadline: .now() + 0.01) { [self] in pump() }
                return
            }
            offset += written
        }
        pending = nil
        done()
    }

    static func frame(_ sample: CMSampleBuffer) -> Data? {
        guard let pixels = CMSampleBufferGetImageBuffer(sample) else { return nil }
        let orientation = (CMGetAttachment(sample, key: RPVideoSampleOrientationKey as CFString, attachmentModeOut: nil) as? NSNumber)?.uint32Value
            ?? CGImagePropertyOrientation.up.rawValue
        return frame(CIImage(cvPixelBuffer: pixels), orientation)
    }

    private static func frame(_ image: CIImage, _ orientation: UInt32) -> Data? {
        let scale = min(1, 960 / max(image.extent.width, image.extent.height))
        let scaled = scale < 1 ? image.transformed(by: CGAffineTransform(scaleX: scale, y: scale)) : image
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let jpeg = context.jpegRepresentation(of: scaled, colorSpace: space, options: [kCGImageDestinationLossyCompressionQuality as CIImageRepresentationOption: 0.6]) else { return nil }
        let head = "HTTP/1.1 200 OK\r\nContent-Length: \(jpeg.count)\r\nBuffer-Width: \(Int(scaled.extent.width))\r\nBuffer-Height: \(Int(scaled.extent.height))\r\nBuffer-Orientation: \(orientation)\r\n\r\n"
        return Data(head.utf8) + jpeg
    }
}
