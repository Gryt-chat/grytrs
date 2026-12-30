import CoreImage
import Gryt
import GrytScreen
import ReplayKit

// The phone's screen for the call. iOS captures it in the broadcast extension, which hands the frames over here.
nonisolated final class ScreenSender: @unchecked Sendable {
    // Long enough to read the system's sheet and sit out its countdown.
    private static let patience = 30.0
    private let queue = DispatchQueue(label: tr("screen"))
    // On the CPU: iOS allows no GPU work while another app is in front, which is most of a share.
    private let context = CIContext(options: [.useSoftwareRenderer: true])
    private let encoder: H264Sender
    private var inbox: ScreenShareInbox?
    private var live = false

    init(session: GrytSession, me: String) {
        encoder = H264Sender(session: session, me: me, track: 1, kbps: 2000, queue: queue)
    }

    // Listens before the sheet opens, since the extension connects the moment it starts.
    @MainActor
    func start(live: @escaping @MainActor () -> Void, ended: @escaping @MainActor (String?) -> Void) {
        let path = Self.socket
        let inbox = path.flatMap { path in
            ScreenShareInbox(path: path, onFrame: { [weak self] frame in
                guard let self else { return }
                self.queue.async {
                    if !self.live {
                        self.live = true
                        Task { @MainActor in live() }
                    }
                    self.send(frame)
                }
            }, onEnd: { Task { @MainActor in ended(nil) } })
        }
        guard let inbox, Self.ask(path) else {
            inbox?.stop()
            return ended(tr("Couldn't start screen sharing."))
        }
        self.inbox = inbox
        queue.asyncAfter(deadline: .now() + Self.patience) { [weak self] in
            if let self, !self.live { Task { @MainActor in ended(nil) } }
        }
    }

    // Closing the socket is also what ends the broadcast.
    func stop() {
        inbox?.stop()
        inbox = nil
        queue.async { self.encoder.stop() }
    }

    private func send(_ frame: ScreenFrame) {
        let turned = CIImage(cgImage: frame.image).oriented(CGImagePropertyOrientation(rawValue: frame.orientation) ?? .up)
        // H.264 takes even sizes only.
        let (width, height) = (Int(turned.extent.width) & ~1, Int(turned.extent.height) & ~1)
        var made: CVPixelBuffer?
        CVPixelBufferCreate(nil, width, height, kCVPixelFormatType_32BGRA, nil, &made)
        guard let pixels = made else { return }
        context.render(turned, to: pixels)
        encoder.encode(pixels)
    }

    #if targetEnvironment(simulator)
    // The simulator can't broadcast, and its container's path is too long for a socket; a drawn picture stands in.
    private static let socket: String? = "/tmp/gryt-screen-\(getpid())"

    @MainActor
    private static func ask(_ path: String?) -> Bool {
        guard let path, let connection = SocketConnection(path: path), connection.open() else { return false }
        let uploader = SampleUploader(connection: connection)
        var (n, timer) = (0, nil as Timer?)
        connection.didClose = { _ in DispatchQueue.main.async { timer?.invalidate() } }
        timer = .scheduledTimer(withTimeInterval: 0.05, repeats: true) { _ in
            n += 1
            let stripe = CIImage(color: .yellow).cropped(to: CGRect(x: n * 9 % 900, y: 0, width: 60, height: 1956))
            uploader.send(picture: stripe.composited(over: CIImage(color: .blue).cropped(to: CGRect(x: 0, y: 0, width: 900, height: 1956))), orientation: 1)
        }
        return true
    }
    #else
    private static var socket: String? {
        (Bundle.main.object(forInfoDictionaryKey: "GrytAppGroup") as? String)
            .flatMap { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: $0) }?
            .appending(path: ScreenShareInbox.socketName).path
    }

    // Only the system's own button starts a broadcast, so it is put in the window unseen and pressed.
    @MainActor
    private static func ask(_: String?) -> Bool {
        let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
        guard let window = windows.first(where: \.isKeyWindow), let id = Bundle.main.bundleIdentifier else { return false }
        let picker = RPSystemBroadcastPickerView(frame: CGRect(x: 0, y: 0, width: 44, height: 44))
        picker.preferredExtension = "\(id).broadcast"
        // The call already carries the voice.
        picker.showsMicrophoneButton = false
        picker.alpha = 0
        picker.isUserInteractionEnabled = false
        window.addSubview(picker)
        let button = picker.subviews.compactMap { $0 as? UIButton }.first
        button?.sendActions(for: .touchUpInside)
        // Taken away in the same turn of the run loop, the press is lost.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { picker.removeFromSuperview() }
        return button != nil
    }
    #endif
}
