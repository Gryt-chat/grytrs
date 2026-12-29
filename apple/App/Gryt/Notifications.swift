import AVFoundation
import Gryt
import SwiftUI

let notifyLevels = [("all", "Everything"), ("mentions", "Only mentions"), ("none", "Nothing")]
private let loudness = ["none": 0, "mentions": 1, "all": 2]

private func levelLabel(_ level: String) -> String { notifyLevels.first { $0.0 == level }?.1 ?? level }

struct NotificationsScreen: View {
    @Environment(Shell.self) private var shell
    @State private var picking: JoinedServer?
    @State private var preview: AVAudioPlayer?

    var body: some View {
        let prefs = shell.notify
        let global = prefs?.global ?? "all"
        VStack(spacing: 0) {
            YouHeader(title: "Notifications")
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    Section("Notification level", hint: "Applies to every server. It can only quieten one, never make one louder — a server you have already muted stays muted.") {
                        ForEach(notifyLevels, id: \.0) { value, label in
                            ChoiceRow(label: label, hint: nil, chosen: global == value) { shell.setNotify(.notifySet(host: nil, level: value)) }
                        }
                    }
                    Section("Message sound", hint: "Plays while Gryt is open. With the app closed, a notification uses the phone’s own sound.") {
                        ForEach(prefs?.messageSounds ?? [], id: \.id) { preset in
                            ChoiceRow(label: preset.label, hint: nil, chosen: prefs?.messageSound == preset.id) { pick(ringtone: false, preset.id, first: prefs?.messageSounds.first?.id) }
                        }
                    }
                    Section("Ringtone", hint: "Plays while somebody is calling you. Tap one to hear it.") {
                        ForEach(prefs?.ringtones ?? [], id: \.id) { preset in
                            ChoiceRow(label: preset.label, hint: nil, chosen: prefs?.ringtone == preset.id) { pick(ringtone: true, preset.id, first: prefs?.ringtones.first?.id) }
                        }
                    }
                    Section("Per server", hint: "How loud each server is on its own. Set from its long-press menu too — this is the same setting, in one place.") {
                        if shell.servers.isEmpty { Empty("No servers yet. Join one and it will show up here.") }
                        ForEach(shell.servers) { server in
                            YouRow(nil, server.name, detail: line(global, prefs?.servers[server.host])) { picking = server }
                        }
                    }
                    Section("When the app is closed", hint: "A server you turn on here can wake this phone for whatever your notification settings let through. The others never reach the push service at all.") {
                        if shell.servers.isEmpty { Empty("No servers yet.") }
                        ForEach(shell.servers) { server in
                            let choice = shell.pushChoices[server.host]
                            SwitchRow(label: server.name, detail: choice.map { $0 ? "On" : "Off" } ?? "Not asked yet", on: choice == true) { shell.answerPush(server.host, $0) }
                        }
                    }
                    Section("Message text", hint: "Shows the first line of a direct message in its notification. It’s sealed on the sender’s device to this phone, so the server and the push service never see it.") {
                        SwitchRow(label: "Show message text", detail: nil, on: prefs?.dmText ?? true) { shell.setNotify(.notifyDmText($0)) }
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
        .confirmationDialog(picking?.name ?? "", isPresented: Binding(get: { picking != nil }, set: { if !$0 { picking = nil } }), titleVisibility: .visible, presenting: picking) { server in
            Button("Default") { shell.setNotify(.notifySet(host: server.host, level: nil)) }
            ForEach(notifyLevels, id: \.0) { value, label in
                Button(label) { shell.setNotify(.notifySet(host: server.host, level: value)) }
            }
        } message: { _ in Text("Notifications") }
    }

    private func pick(ringtone: Bool, _ id: String, first: String?) {
        try? shell.you?.send(.notifySound(ringtone: ringtone, id: id == first ? nil : id))
        guard let url = Bundle.main.url(forResource: "\(ringtone ? "ring" : "message")-\(id)", withExtension: "mp3") else { return }
        preview = try? AVAudioPlayer(contentsOf: url)
        preview?.play()
    }

    private func line(_ global: String, _ own: String?) -> String {
        if loudness[global, default: 2] < loudness[own ?? "all", default: 2] {
            return global == "none" ? "Muted by your notification level" : "Limited to mentions by your notification level"
        }
        return own.map(levelLabel) ?? "Default"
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
