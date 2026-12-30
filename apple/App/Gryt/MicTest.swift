import Gryt
import SwiftUI

@Observable final class MicCheck {
    static let bars = 48
    static let silence = -46.0
    var history = Array(repeating: -120.0, count: MicCheck.bars)
    var blocked = false
    var running = false
    var started = Date()

    func push(_ db: Double) {
        history.removeFirst()
        history.append(db)
    }

    func reset(running: Bool) {
        history = Array(repeating: -120, count: Self.bars)
        (blocked, self.running, started) = (false, running, Date())
    }

    enum Verdict { case stopped, starting, blocked, silent, working }

    var verdict: Verdict {
        if blocked { return .blocked }
        if !running { return .stopped }
        if history.contains(where: { $0 > Self.silence }) { return .working }
        return Date().timeIntervalSince(started) < 3 ? .starting : .silent
    }
}

struct MicTestScreen: View {
    @Environment(Shell.self) private var shell
    @State private var running = true

    var body: some View {
        let check = shell.micCheck
        let verdict = check.verdict
        VStack(spacing: 0) {
            YouHeader(title: tr("Microphone test"))
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    HStack(alignment: .bottom, spacing: 3) {
                        ForEach(Array(check.history.enumerated()), id: \.offset) { _, db in
                            RoundedRectangle(cornerRadius: 2)
                                .fill(db > -120 ? tone(verdict) : Theme.border)
                                .frame(maxWidth: .infinity)
                                .frame(height: max(0.02, min(1, (db + 60) / 60)) * 116)
                        }
                    }
                    .frame(height: 116, alignment: .bottom)
                    .padding(12)
                    .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
                    .accessibilityElement()
                    .accessibilityLabel(tr("Microphone level"))
                    HStack(spacing: 8) {
                        Circle().fill(tone(verdict)).frame(width: 10, height: 10)
                        Text(message(verdict)).font(Theme.font(15)).foregroundStyle(Theme.text).lineSpacing(3)
                    }
                    GrytButton(title: running ? tr("Stop") : tr("Start again"), tone: .neutral, wide: true) {
                        running.toggle()
                        shell.micTest(running)
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        Text(tr("WHAT THIS IS")).font(Theme.font(13, 600)).foregroundStyle(Theme.muted)
                        ForEach(about, id: \.self) { line in
                            Text(line).font(Theme.font(13)).foregroundStyle(Theme.muted).lineSpacing(4).fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .onAppear { shell.micTest(true) }
        .onDisappear { shell.micTest(false) }
    }

    private let about = [
        tr("The bars show how loud the microphone is over the last couple of seconds. It’s a level, not an equaliser."),
        tr("Nothing is recorded, and nothing leaves the phone."),
        tr("If this says the microphone works and calls are still silent, the problem is in Gryt rather than in the phone or the permission. Put that in the bug report."),
    ]

    private func tone(_ verdict: MicCheck.Verdict) -> Color {
        switch verdict {
        case .working: Theme.success
        case .blocked: Theme.danger
        case .silent: Theme.warning
        case .starting, .stopped: Theme.muted
        }
    }

    private func message(_ verdict: MicCheck.Verdict) -> String {
        switch verdict {
        case .working: tr("The microphone works.")
        case .blocked: tr("Gryt needs the microphone for voice.")
        case .silent: tr("The microphone is open and completely silent. Not even room noise.")
        case .starting: tr("Say something.")
        case .stopped: tr("Stopped.")
        }
    }
}
