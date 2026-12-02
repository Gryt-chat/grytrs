import Foundation
import ImageIO

public struct ScreenFrame: @unchecked Sendable {
    public let image: CGImage
    public let orientation: UInt32
}

public final class ScreenShareInbox: @unchecked Sendable {
    public static let socketName = "rtc_SSFD"
    private let listener: Int32
    private let queue = DispatchQueue(label: "chat.gryt.screen.inbox")
    private var accept: DispatchSourceRead?
    private var reader: DispatchSourceRead?
    private var client: Int32 = -1
    private var buffer = Data()
    private let onFrame: @Sendable (ScreenFrame) -> Void
    private let onEnd: @Sendable () -> Void

    public init?(path: String, onFrame: @escaping @Sendable (ScreenFrame) -> Void, onEnd: @escaping @Sendable () -> Void) {
        var address = sockaddr_un()
        guard path.utf8.count < MemoryLayout.size(ofValue: address.sun_path) else { return nil }
        address.sun_family = sa_family_t(AF_UNIX)
        withUnsafeMutableBytes(of: &address.sun_path) { raw in path.utf8CString.withUnsafeBytes { raw.copyMemory(from: $0) } }
        unlink(path)
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        let bound = withUnsafePointer(to: &address) { $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) } }
        guard fd != -1, bound == 0, listen(fd, 1) == 0 else {
            if fd != -1 { close(fd) }
            return nil
        }
        (listener, self.onFrame, self.onEnd) = (fd, onFrame, onEnd)
        let source = DispatchSource.makeReadSource(fileDescriptor: listener, queue: queue)
        source.setEventHandler { [weak self] in self?.take() }
        source.resume()
        accept = source
    }

    deinit { stop() }

    public func stop() {
        queue.sync {
            guard let accept else { return }
            drop()
            accept.cancel()
            self.accept = nil
            close(listener)
        }
    }

    private func take() {
        let fd = Darwin.accept(listener, nil, nil)
        guard fd != -1 else { return }
        drop()
        client = fd
        let source = DispatchSource.makeReadSource(fileDescriptor: fd, queue: queue)
        source.setEventHandler { [weak self] in self?.read() }
        source.resume()
        reader = source
    }

    private func drop() {
        reader?.cancel()
        reader = nil
        if client != -1 { close(client) }
        client = -1
        buffer.removeAll()
    }

    private func read() {
        var chunk = [UInt8](repeating: 0, count: 65536)
        let n = Darwin.read(client, &chunk, chunk.count)
        guard n > 0 else {
            drop()
            return onEnd()
        }
        buffer.append(contentsOf: chunk[..<n])
        while let frame = nextFrame() { onFrame(frame) }
    }

    private func nextFrame() -> ScreenFrame? {
        while let end = buffer.range(of: Data("\r\n\r\n".utf8)) {
            let head = String(decoding: buffer[buffer.startIndex..<end.lowerBound], as: UTF8.self)
            var fields: [String: String] = [:]
            for line in head.split(separator: "\r\n").dropFirst() {
                let pair = line.split(separator: ":", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
                if pair.count == 2 { fields[pair[0].lowercased()] = pair[1] }
            }
            guard let length = fields["content-length"].flatMap(Int.init), length >= 0 else {
                buffer.removeSubrange(buffer.startIndex..<end.upperBound)
                continue
            }
            guard buffer.distance(from: end.upperBound, to: buffer.endIndex) >= length else { return nil }
            let body = buffer[end.upperBound..<buffer.index(end.upperBound, offsetBy: length)]
            buffer = Data(buffer[buffer.index(end.upperBound, offsetBy: length)...])
            if let source = CGImageSourceCreateWithData(Data(body) as CFData, nil), let image = CGImageSourceCreateImageAtIndex(source, 0, nil) {
                return ScreenFrame(image: image, orientation: fields["buffer-orientation"].flatMap(UInt32.init) ?? 1)
            }
        }
        return nil
    }
}
