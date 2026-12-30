import AVFoundation
import Gryt
import SwiftUI

// One recording waiting to be sent. It lives in the shell, so leaving the chat stops it without losing it.
@MainActor @Observable
final class VoiceRecorder {
    static let limit: Double = 600
    static let tick = 0.1
    private(set) var levels: [Double] = []
    private(set) var seconds: Double = 0
    private(set) var recording = false
    private let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString).appendingPathComponent("voice-message.m4a")
    private var recorder: AVAudioRecorder?
    private var ticking: Task<Void, Never>?
    private let pretend = ProcessInfo.processInfo.environment["GRYT_DEV_MIC"] != nil

    func start() throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        if !pretend {
            try AVAudioSession.sharedInstance().setCategory(.playAndRecord, mode: .default, options: [.allowBluetoothHFP, .defaultToSpeaker])
            try AVAudioSession.sharedInstance().setActive(true)
            let made = try AVAudioRecorder(url: url, settings: Self.format)
            made.isMeteringEnabled = true
            guard made.record(forDuration: Self.limit) else { throw CocoaError(.fileWriteUnknown) }
            recorder = made
        }
        recording = true
        ticking = Task { [weak self] in
            while let self, self.recording, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(Self.tick))
                self.listen()
            }
        }
    }

    private func listen() {
        guard recording else { return }
        if let recorder {
            // A phone call or another app taking the microphone stops the recorder by itself.
            guard recorder.isRecording else { return stop() }
            recorder.updateMeters()
            seconds = recorder.currentTime
            levels.append(max(0, min(1, (Double(recorder.averagePower(forChannel: 0)) + 48) / 42)))
        } else {
            seconds += Self.tick
            levels.append(abs(sin(seconds * 2.1)) > 0.45 ? abs(sin(seconds * 7.3)) : 0)
        }
        if seconds >= Self.limit { stop() }
    }

    func stop() {
        guard recording else { return }
        recording = false
        ticking?.cancel()
        recorder?.stop()
        if pretend { hum() } else { try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) }
    }

    func drop() {
        stop()
        try? FileManager.default.removeItem(at: url.deletingLastPathComponent())
    }

    func finish() -> OutgoingFile {
        stop()
        return OutgoingFile(path: url.path, name: url.lastPathComponent, mime: "audio/mp4", seconds: max(seconds, 1), levels: levels)
    }

    private static let format: [String: Any] = [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 44_100, AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 48_000]

    // GRYT_DEV_MIC: a tone shaped like the levels, so tests never touch a real microphone.
    private func hum() {
        guard let file = try? AVAudioFile(forWriting: url, settings: Self.format), let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(seconds * 44_100)), let out = buffer.floatChannelData?[0] else { return }
        buffer.frameLength = buffer.frameCapacity
        for i in 0 ..< Int(buffer.frameLength) {
            let level = levels[min(Int(Double(i) / 44_100 / Self.tick), levels.count - 1)]
            out[i] = Float(level * 0.2 * sin(Double(i) / 44_100 * 440 * 2 * .pi))
        }
        try? file.write(from: buffer)
    }
}

@MainActor @Observable
final class VoicePlayer: NSObject, AVAudioPlayerDelegate {
    private(set) var current: String?
    private(set) var times: [String: Double] = [:]
    private(set) var rate: Float = 1
    // The next voice message from the same person, if one follows straight after.
    @ObservationIgnored var next: (String) -> MessageFile? = { _ in nil }
    @ObservationIgnored var quiet: () -> Bool = { false }
    @ObservationIgnored private var player: AVAudioPlayer?
    @ObservationIgnored private var ticking: Task<Void, Never>?

    func toggle(_ file: MessageFile) -> Bool {
        if current == file.id { stop(); return true }
        stop()
        guard let url = file.url.flatMap(URL.init(string:)), let made = try? AVAudioPlayer(contentsOf: url) else { return false }
        // In a call the call owns the audio session.
        if !quiet() {
            try? AVAudioSession.sharedInstance().setCategory(.playback)
            try? AVAudioSession.sharedInstance().setActive(true)
        }
        made.delegate = self
        made.enableRate = true
        made.rate = rate
        made.currentTime = times[file.id] ?? 0
        guard made.play() else { return false }
        (player, current) = (made, file.id)
        ticking = Task { [weak self] in
            while let self, let player = self.player, !Task.isCancelled {
                self.times[file.id] = player.currentTime
                try? await Task.sleep(for: .milliseconds(60))
            }
        }
        return true
    }

    func seek(_ file: MessageFile, _ part: Double) {
        let at = max(0, min(0.99, part)) * Double(file.voice?.seconds ?? 0)
        times[file.id] = at
        if current == file.id { player?.currentTime = at }
    }

    func faster() {
        rate = rate == 1 ? 1.5 : rate == 1.5 ? 2 : 1
        player?.rate = rate
    }

    func stop() {
        // Giving back an audio session nobody took still takes 50 ms.
        guard let player else { return }
        ticking?.cancel()
        player.stop()
        (self.player, current) = (nil, nil)
        if !quiet() { try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) }
    }

    nonisolated func audioPlayerDidFinishPlaying(_: AVAudioPlayer, successfully _: Bool) {
        Task { @MainActor in
            guard let done = current else { return }
            stop()
            times[done] = 0
            if let after = next(done) { _ = toggle(after) }
        }
    }
}

func voiceTime(_ seconds: Double) -> String { String(format: "%d:%02d", Int(seconds) / 60, Int(seconds) % 60) }

// Silence is a dot, sound a bar.
struct VoiceWave: View {
    let levels: [Double]
    let ink: Color
    var step: CGFloat = 6
    var played: Double = 1
    // Still recording: the newest sound stays in view once the box is full.
    var tail = false

    var body: some View {
        Canvas { context, size in
            let room = Int(size.width / step)
            let shown = tail ? Array(levels.suffix(room)) : levels
            for (i, level) in shown.enumerated() {
                let height = max(3, level * size.height)
                let bar = Path(roundedRect: CGRect(x: CGFloat(i) * step, y: (size.height - height) / 2, width: 3, height: height), cornerRadius: 1.5)
                context.fill(bar, with: .color(ink.opacity(tail || Double(i) < played * Double(shown.count) ? 1 : 0.45)))
            }
        }
        .accessibilityHidden(true)
    }
}

// The message box while recording: the whole box is in your bubble's colour.
struct VoiceBar: View {
    let recorder: VoiceRecorder
    let sending: Bool
    let drop: () -> Void
    let send: () -> Void

    var body: some View {
        HStack(spacing: 0) {
            Button(action: drop) { IconView(.trashSimpleFill, size: 20, color: Theme.accent).frame(width: 34, height: 34).background(Theme.onAccent, in: Circle()) }
                .padding(.leading, 5)
                .accessibilityLabel(tr("Throw away"))
            VoiceWave(levels: recorder.levels, ink: Theme.onAccent, tail: true).frame(height: 34).padding(.leading, 9).padding(.trailing, 8)
            Text(voiceTime(recorder.seconds)).font(Theme.font(14, 600)).monospacedDigit().foregroundStyle(Theme.onAccent)
                .accessibilityLabel(recorder.recording ? trf("Recording, {time}", ["time": voiceTime(recorder.seconds)]) : trf("Recorded, {time}", ["time": voiceTime(recorder.seconds)]))
            Button(action: send) {
                Group { if sending { ProgressView().tint(Theme.accent) } else { IconView(.paperPlaneTiltFill, size: 19, color: Theme.accent) } }
                    .frame(width: 50, height: 34).background(Theme.onAccent, in: Capsule())
            }
            .padding(.leading, 9).padding(.trailing, 5)
            .accessibilityLabel(sending ? tr("Sending") : tr("Send voice message"))
        }
        .buttonStyle(PressScale())
        .frame(height: 43)
        .background(Theme.accent, in: Capsule())
    }
}

struct VoiceNoteView: View {
    @Environment(Shell.self) private var shell
    @Environment(\.bubbleInk) private var bubble
    let file: MessageFile
    let note: VoiceNote

    var body: some View {
        let ink = bubble ?? Theme.text
        let player = shell.voicePlayer
        let (on, at) = (player.current == file.id, player.times[file.id] ?? 0)
        HStack(spacing: 10) {
            Button { if !player.toggle(file) { shell.show(file.url == nil ? tr("Still getting it") : tr("That voice message couldn’t be played")) } } label: {
                IconView(on ? .pauseFill : .playFill, size: 17, color: ink).frame(width: 36, height: 36).background(ink.opacity(0.14), in: Circle())
            }
            .buttonStyle(TapOnly())
            .accessibilityLabel(on ? tr("Pause") : trf("Play voice message, {time}", ["time": voiceTime(Double(note.seconds))]))
            let bars = Self.fitted(note.wave, 24)
            VoiceWave(levels: bars, ink: ink, step: 5, played: at / Double(note.seconds))
                .frame(width: 118, height: 26).contentShape(Rectangle())
                .onTapGesture { spot in player.seek(file, spot.x / 118) }
            if on {
                Button { player.faster() } label: {
                    Text(player.rate == 1.5 ? "1.5x" : "\(Int(player.rate))x").font(Theme.font(13, 700)).foregroundStyle(ink).frame(width: 38, height: 26).background(ink.opacity(0.14), in: Capsule())
                }
                .buttonStyle(TapOnly()).accessibilityLabel(tr("Speed"))
            } else {
                Text(voiceTime(at > 0 ? at : Double(note.seconds))).font(Theme.font(13)).monospacedDigit().foregroundStyle(ink).frame(width: 38, alignment: .trailing)
            }
        }
        .accessibilityElement(children: .contain)
    }

    // The loudest of each share, so the wave has the same width whatever its length.
    static func fitted(_ wave: [Double], _ count: Int) -> [Double] {
        guard !wave.isEmpty else { return [] }
        return (0 ..< count).map { i in
            let from = i * wave.count / count
            return wave[from ..< max(from + 1, (i + 1) * wave.count / count)].max() ?? 0
        }
    }
}
