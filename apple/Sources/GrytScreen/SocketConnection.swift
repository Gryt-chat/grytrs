import Foundation

public final class SocketConnection: @unchecked Sendable {
    public var didClose: ((Error?) -> Void)?
    private var handle: Int32 = -1
    private var readSource: DispatchSourceRead?
    private var address = sockaddr_un()

    // trap: sun_path is 104 bytes on Darwin, and a longer path connects to a truncated one without saying so.
    public init?(path: String) {
        guard path.utf8.count < MemoryLayout.size(ofValue: address.sun_path) else { return nil }
        address.sun_family = sa_family_t(AF_UNIX)
        withUnsafeMutableBytes(of: &address.sun_path) { raw in
            path.utf8CString.withUnsafeBytes { raw.copyMemory(from: $0) }
        }
    }

    public func open() -> Bool {
        handle = socket(AF_UNIX, SOCK_STREAM, 0)
        guard handle != -1 else { return false }
        let connected = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(handle, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
        }
        guard connected != -1 else {
            close(error: nil)
            return false
        }
        _ = fcntl(handle, F_SETFL, fcntl(handle, F_GETFL, 0) | O_NONBLOCK)
        let read = DispatchSource.makeReadSource(fileDescriptor: handle)
        read.setEventHandler { [weak self] in if read.data == 0 { self?.close(error: nil) } }
        read.resume()
        readSource = read
        return true
    }

    public func close(error: Error?) {
        readSource?.cancel()
        readSource = nil
        if handle != -1 {
            Darwin.close(handle)
            handle = -1
        }
        didClose?(error)
        didClose = nil
    }

    func write(_ buffer: UnsafeRawPointer, _ length: Int) -> Int {
        guard handle != -1 else { return -1 }
        let sent = send(handle, buffer, length, 0)
        if sent >= 0 { return sent }
        if errno == EAGAIN || errno == EWOULDBLOCK { return 0 }
        close(error: NSError(domain: NSPOSIXErrorDomain, code: Int(errno)))
        return -1
    }
}
