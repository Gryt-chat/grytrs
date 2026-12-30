import AVFAudio
import CallKit
import Foundation

@MainActor
final class SystemCalls: NSObject, @preconcurrency CXProviderDelegate {
    struct Entry: Equatable {
        var host: String
        var conversationId: String
        var incoming: Bool
        var connected = false
    }

    weak var shell: Shell?
    private let provider: CXProvider
    private let controller = CXCallController()
    private(set) var entries: [UUID: Entry] = [:]
    private var waitingForAudio: Set<UUID> = []

    override init() {
        let config = CXProviderConfiguration()
        config.supportsVideo = false
        config.maximumCallGroups = 1
        config.maximumCallsPerCallGroup = 1
        config.supportedHandleTypes = [.generic]
        config.includesCallsInRecents = false
        provider = CXProvider(configuration: config)
        super.init()
        provider.setDelegate(self, queue: .main)
    }

    // Only one provider at a time gets the system's calls.
    func close() { provider.invalidate() }

    func uuid(host: String, conversationId: String) -> UUID? {
        entries.first { $0.value.host == host && $0.value.conversationId == conversationId }?.key
    }

    func reportIncoming(host: String, conversationId: String, title: String, expiresAt: Date) {
        guard uuid(host: host, conversationId: conversationId) == nil else { return }
        let id = UUID()
        entries[id] = Entry(host: host, conversationId: conversationId, incoming: true)
        let update = CXCallUpdate()
        update.remoteHandle = CXHandle(type: .generic, value: conversationId)
        update.localizedCallerName = title
        (update.hasVideo, update.supportsHolding, update.supportsGrouping, update.supportsUngrouping, update.supportsDTMF) = (false, false, false, false, false)
        provider.reportNewIncomingCall(with: id, update: update) { error in
            if error != nil { Task { @MainActor [weak self] in self?.entries[id] = nil } }
        }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(max(0, expiresAt.timeIntervalSinceNow)))
            if self?.entries[id]?.incoming == true { self?.end(id, .unanswered) }
        }
    }

    func startOutgoing(host: String, conversationId: String, title: String, failed: @escaping @MainActor () -> Void) {
        guard uuid(host: host, conversationId: conversationId) == nil else { return }
        let id = UUID()
        entries[id] = Entry(host: host, conversationId: conversationId, incoming: false)
        let start = CXStartCallAction(call: id, handle: CXHandle(type: .generic, value: conversationId))
        start.contactIdentifier = title
        controller.request(CXTransaction(action: start)) { error in
            guard error != nil else { return }
            Task { @MainActor [weak self] in
                self?.entries[id] = nil
                failed()
            }
        }
    }

    func answer(host: String, conversationId: String) -> Bool {
        guard let id = uuid(host: host, conversationId: conversationId), entries[id]?.incoming == true else { return false }
        controller.request(CXTransaction(action: CXAnswerCallAction(call: id))) { _ in }
        return true
    }

    func connected(host: String, conversationId: String) {
        guard let id = uuid(host: host, conversationId: conversationId), let entry = entries[id], !entry.incoming, !entry.connected else { return }
        entries[id]?.connected = true
        provider.reportOutgoingCall(with: id, connectedAt: nil)
    }

    func ended(host: String, conversationId: String, reason: CXCallEndedReason) {
        if let id = uuid(host: host, conversationId: conversationId) { end(id, reason) }
    }

    func endCalls(host: String) {
        for (id, entry) in entries where entry.host == host { end(id, .remoteEnded) }
    }

    private func end(_ id: UUID, _ reason: CXCallEndedReason) {
        entries[id] = nil
        waitingForAudio.remove(id)
        provider.reportCall(with: id, endedAt: nil, reason: reason)
    }

    func setMuted(host: String, conversationId: String, muted: Bool) {
        guard let id = uuid(host: host, conversationId: conversationId) else { return }
        controller.request(CXTransaction(action: CXSetMutedCallAction(call: id, muted: muted))) { _ in }
    }

    private func prepareAudio() {
        try? AVAudioSession.sharedInstance().setCategory(.playAndRecord, mode: .voiceChat, options: [.allowBluetoothHFP])
    }

    func providerDidReset(_ provider: CXProvider) {
        entries = [:]
        waitingForAudio = []
    }

    func provider(_ provider: CXProvider, perform action: CXStartCallAction) {
        prepareAudio()
        waitingForAudio.insert(action.callUUID)
        provider.reportOutgoingCall(with: action.callUUID, startedConnectingAt: nil)
        action.fulfill()
    }

    func provider(_ provider: CXProvider, perform action: CXAnswerCallAction) {
        guard let entry = entries[action.callUUID] else { return action.fail() }
        entries[action.callUUID]?.incoming = false
        prepareAudio()
        waitingForAudio.insert(action.callUUID)
        shell?.answered(host: entry.host, conversationId: entry.conversationId)
        action.fulfill()
    }

    func provider(_ provider: CXProvider, didActivate audioSession: AVAudioSession) {
        for id in waitingForAudio {
            if let entry = entries[id] { shell?.callAudioReady(host: entry.host, conversationId: entry.conversationId) }
        }
        waitingForAudio = []
    }

    func provider(_ provider: CXProvider, didDeactivate audioSession: AVAudioSession) {
        for (id, entry) in entries where !entry.incoming && !waitingForAudio.contains(id) {
            entries[id] = nil
            shell?.hangUp(host: entry.host, conversationId: entry.conversationId, ringing: false)
        }
    }

    func provider(_ provider: CXProvider, perform action: CXEndCallAction) {
        waitingForAudio.remove(action.callUUID)
        if let entry = entries.removeValue(forKey: action.callUUID) {
            shell?.hangUp(host: entry.host, conversationId: entry.conversationId, ringing: entry.incoming)
        }
        action.fulfill()
    }

    func provider(_ provider: CXProvider, perform action: CXSetMutedCallAction) {
        if let entry = entries[action.callUUID] { shell?.setMuted(host: entry.host, conversationId: entry.conversationId, muted: action.isMuted) }
        action.fulfill()
    }
}
