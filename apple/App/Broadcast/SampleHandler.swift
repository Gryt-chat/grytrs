import Gryt
import GrytScreen
import ReplayKit

final class SampleHandler: RPBroadcastSampleHandler {
    private var connection: SocketConnection?
    private var uploader: SampleUploader?

    override func broadcastStarted(withSetupInfo setupInfo: [String: NSObject]?) {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "GrytAppGroup") as? String,
              let container = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else {
            return finish(msg("Gryt could not open its shared container. Try reinstalling the app."))
        }
        guard let socket = SocketConnection(path: container.appending(path: ScreenShareInbox.socketName).path) else {
            return finish(msg("Gryt could not reach the app."))
        }
        socket.didClose = { [weak self] error in
            self?.finish(error == nil ? msg("Gryt stopped sharing.") : msg("Gryt lost its connection to the app."))
        }
        guard socket.open() else { return finish(msg("Start the screen share from inside Gryt, in a voice channel.")) }
        connection = socket
        uploader = SampleUploader(connection: socket)
    }

    override func processSampleBuffer(_ sampleBuffer: CMSampleBuffer, with sampleBufferType: RPSampleBufferType) {
        guard sampleBufferType == .video else { return }
        uploader?.send(sample: sampleBuffer)
    }

    override func broadcastFinished() {
        connection?.close(error: nil)
        (connection, uploader) = (nil, nil)
    }

    private func finish(_ reason: String) {
        Lang.set((Bundle.main.object(forInfoDictionaryKey: "GrytAppGroup") as? String).flatMap(UserDefaults.init(suiteName:))?.string(forKey: "gryt.language") ?? "system")
        finishBroadcastWithError(NSError(domain: Bundle.main.bundleIdentifier ?? "chat.gryt.app.broadcast", code: 0, userInfo: [NSLocalizedDescriptionKey: tr(reason)]))
    }
}
