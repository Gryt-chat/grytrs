import AVFoundation
import Gryt
import SwiftUI

let notifyLevels = [("all", msg("Everything")), ("mentions", msg("Only mentions")), ("none", msg("Nothing"))]
private let loudness = ["none": 0, "mentions": 1, "all": 2]

private func levelLabel(_ level: String) -> String { notifyLevels.first { $0.0 == level }.map { tr($0.1) } ?? level }

struct NotificationsScreen: View {
    @Environment(Shell.self) private var shell
    @State private var preview: AVAudioPlayer?

    var body: some View {
        let prefs = shell.notify
        let global = prefs?.global ?? "all"
        VStack(spacing: 0) {
            YouHeader(title: tr("Notifications"))
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    Section(tr("Notification level"), hint: tr("Applies to every server. It can only quieten one, never make one louder — a server you have already muted stays muted.")) {
                        ForEach(notifyLevels, id: \.0) { value, label in
                            ChoiceRow(label: tr(label), hint: nil, chosen: global == value) { shell.setNotify(.notifySet(host: nil, level: value)) }
                        }
                    }
                    Section(tr("Message sound"), hint: tr("Plays while Gryt is open. With the app closed, a notification uses the phone’s own sound.")) {
                        ForEach(prefs?.messageSounds ?? [], id: \.id) { preset in
                            ChoiceRow(label: preset.label, hint: nil, chosen: prefs?.messageSound == preset.id) { pick(ringtone: false, preset.id, first: prefs?.messageSounds.first?.id) }
                        }
                    }
                    Section(tr("Ringtone"), hint: tr("Plays while somebody is calling you. Tap one to hear it.")) {
                        ForEach(prefs?.ringtones ?? [], id: \.id) { preset in
                            ChoiceRow(label: preset.label, hint: nil, chosen: prefs?.ringtone == preset.id) { pick(ringtone: true, preset.id, first: prefs?.ringtones.first?.id) }
                        }
                    }
                    Section(tr("Per server"), hint: tr("How loud each server is on its own. Set from its long-press menu too — this is the same setting, in one place.")) {
                        if shell.servers.isEmpty { Empty(tr("No servers yet. Join one and it will show up here.")) }
                        ForEach(shell.servers) { server in
                            YouRow(nil, server.name, detail: line(global, prefs?.servers[server.host])) { shell.levelFor = server }
                        }
                    }
                    Section(tr("When the app is closed"), hint: tr("A server you turn on here can wake this phone for whatever your notification settings let through. The others never reach the push service at all.")) {
                        if shell.servers.isEmpty { Empty(tr("No servers yet.")) }
                        ForEach(shell.servers) { server in
                            let choice = shell.pushChoices[server.host]
                            SwitchRow(label: server.name, detail: choice.map { $0 ? tr("On") : tr("Off") } ?? tr("Not asked yet"), on: choice == true) { shell.answerPush(server.host, $0) }
                        }
                    }
                    Section(tr("Message text"), hint: tr("Shows the first line of a direct message in its notification. It’s sealed on the sender’s device to this phone, so the server and the push service never see it.")) {
                        SwitchRow(label: tr("Show message text"), detail: nil, on: prefs?.dmText ?? true) { shell.setNotify(.notifyDmText($0)) }
                    }
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .onAppear { try? shell.you?.send(.notifyPrefs) }
        .onDisappear { preview?.stop() }
    }

    private func pick(ringtone: Bool, _ id: String, first: String?) {
        try? shell.you?.send(.notifySound(ringtone: ringtone, id: id == first ? nil : id))
        guard let url = Bundle.main.url(forResource: "\(ringtone ? "ring" : "message")-\(id)", withExtension: "mp3") else { return }
        preview = try? AVAudioPlayer(contentsOf: url)
        preview?.play()
    }

    private func line(_ global: String, _ own: String?) -> String {
        if loudness[global, default: 2] < loudness[own ?? "all", default: 2] {
            return global == "none" ? tr("Muted by your notification level") : tr("Limited to mentions by your notification level")
        }
        return own.map(levelLabel) ?? tr("Default")
    }
}

private struct Section<Content: View>: View {
    let title: String
    let hint: String
    @ViewBuilder let content: Content

    init(_ title: String, hint: String, @ViewBuilder content: () -> Content) {
        (self.title, self.hint, self.content) = (title, hint, content())
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title.uppercased()).font(Theme.font(13, 600)).tracking(0.6).foregroundStyle(Theme.muted).padding(.horizontal, 4)
            Text(hint).font(Theme.font(13)).foregroundStyle(Theme.muted).lineSpacing(3).padding(.horizontal, 4).fixedSize(horizontal: false, vertical: true)
            VStack(spacing: 0) { content }
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
        }
    }
}

private struct Empty: View {
    let text: String
    init(_ text: String) { self.text = text }

    var body: some View {
        Text(text).font(Theme.font(13)).foregroundStyle(Theme.muted).frame(maxWidth: .infinity, alignment: .leading).padding(16)
    }
}

@MainActor
enum Sounds {
    private static var player: AVAudioPlayer?

    static func play(_ file: String, after delay: TimeInterval = 0) {
        guard ProcessInfo.processInfo.environment["GRYT_DEV_SILENT"] == nil,
              let url = Bundle.main.url(forResource: file, withExtension: "mp3") else { return }
        player = try? AVAudioPlayer(contentsOf: url)
        player?.play(atTime: (player?.deviceCurrentTime ?? 0) + delay)
    }
}

struct SwitchRow: View {
    let label: String
    let detail: String?
    let on: Bool
    let set: (Bool) -> Void

    var body: some View {
        Toggle(isOn: Binding(get: { on }, set: set)) {
            VStack(alignment: .leading, spacing: 2) {
                Text(label).font(Theme.font(16, 500)).foregroundStyle(Theme.text).lineLimit(1)
                if let detail { Text(detail).font(Theme.font(13)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true) }
            }
        }
        .tint(Theme.accent)
        .padding(.horizontal, 16).padding(.vertical, 12)
    }
}
