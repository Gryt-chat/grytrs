import Gryt
import SwiftUI
import UniformTypeIdentifiers

struct IdentityScreen: View {
    @Environment(Shell.self) private var shell
    @Environment(\.scenePhase) private var phase
    @State private var entry = ""

    var body: some View {
        VStack(spacing: 0) {
            YouHeader(title: "Your identity")
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    Text("Twenty-four words").font(Theme.font(17, 600)).foregroundStyle(Theme.text)
                    Text("These words are your identity, not a password for it. Anyone who reads them is you on every server you've joined, and if you lose them you lose those memberships. The key is worked out from the words and isn't stored anywhere else.")
                        .font(Theme.font(15)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
                    words
                    if let words = shell.words {
                        GrytButton(title: "Hide my words", tone: .neutral, wide: true) { shell.hideWords() }
                        GrytButton(title: "Copy to clipboard", tone: .neutral, wide: true) { copy(words) }
                    } else {
                        GrytButton(title: "Show my words", wide: true) { shell.revealWords() }
                    }
                    restore.padding(.top, 16)
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .overlay { if phase != .active { Theme.bg.ignoresSafeArea() } }
        .onChange(of: phase) { if phase != .active { shell.hideWords() } }
        .onChange(of: shell.scannedWords) {
            guard let scanned = shell.scannedWords else { return }
            (entry, shell.scannedWords) = (scanned, nil)
        }
        .onChange(of: shell.restores) { entry = "" }
        .onDisappear {
            shell.hideWords()
            shell.stopScan()
        }
    }

    private var words: some View {
        LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], alignment: .leading, spacing: 8) {
            ForEach(0..<24, id: \.self) { i in
                HStack(spacing: 4) {
                    Text("\(i + 1).").font(Theme.font(13)).foregroundStyle(Theme.muted)
                    Text(shell.words?[safe: i] ?? "••••••").font(Theme.font(16, 600)).foregroundStyle(Theme.text)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(shell.words?[safe: i] ?? "Hidden word \(i + 1)")
                .accessibilityIdentifier("recovery-word")
            }
        }
        .padding(12)
        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
        .privacySensitive()
    }

    private var restore: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Restore from words").font(Theme.font(17, 600)).foregroundStyle(Theme.text)
            HStack(alignment: .top, spacing: 8) {
                IconView(.shieldWarningFill, size: 20, color: Theme.warning)
                Text("This replaces the identity on this phone. Every server you joined with the current one stops recognising you. Those memberships aren't deleted, they just can't be reached from here.")
                    .font(Theme.font(14)).foregroundStyle(Theme.text).fixedSize(horizontal: false, vertical: true)
            }
            if shell.scanning == "words" {
                ScanBox(prompt: "Point the camera at the code in Settings on a device that has your key.")
            } else {
                GrytButton(title: "Scan a code instead", tone: .neutral, wide: true) { shell.startScan("words") }
            }
            WordsEntry(entry: $entry)
            GrytButton(title: "Restore", tone: .neutral, wide: true) { shell.restore(entry) }
        }
    }

    private func copy(_ words: [String]) {
        UIPasteboard.general.setItems([[UTType.utf8PlainText.identifier: words.joined(separator: " ")]], options: [.localOnly: true, .expirationDate: Date.now.addingTimeInterval(60)])
        shell.show("Copied", "It stays on this phone and clears from the clipboard in a minute.")
    }
}

private struct WordsEntry: View {
    @Environment(Shell.self) private var shell
    @Binding var entry: String

    var body: some View {
        TextField("Your twenty-four words, separated by spaces", text: $entry, axis: .vertical)
            .font(Theme.font(15)).foregroundStyle(Theme.text)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .lineLimit(3...6)
            .padding(12)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(shell.restoreError == nil ? Theme.border : Theme.danger))
            .privacySensitive()
            .accessibilityLabel("Your twenty-four words")
            .onChange(of: entry) { shell.restoreError = nil }
        if let error = shell.restoreError {
            Text(error).font(Theme.font(14)).foregroundStyle(Theme.danger)
        }
    }
}

struct BackupUnreachable: View {
    @Environment(Shell.self) private var shell
    @State private var restoring = false
    @State private var confirming = false
    @State private var entry = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(restoring ? "Restore with 24 words" : "We couldn’t reach your backup").font(Theme.font(22, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
            if restoring {
                WordsEntry(entry: $entry)
                GrytButton(title: "Restore", wide: true) { shell.restore(entry) }
                GrytButton(title: "Back", tone: .ghost, wide: true) { (restoring, shell.restoreError) = (false, nil) }
            } else {
                if let error = shell.restoreError { Text(error).font(Theme.font(14)).foregroundStyle(Theme.danger) }
                GrytButton(title: "Try again", wide: true) { shell.retryBackup() }
                GrytButton(title: "Restore with 24 words", tone: .neutral, wide: true) { (restoring, shell.restoreError) = (true, nil) }
                GrytButton(title: "Start as someone new", tone: .ghost, wide: true) { confirming = true }
            }
        }
        .padding(20).frame(maxWidth: 480).frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.bg.ignoresSafeArea())
        .alert("Start as someone new?", isPresented: $confirming) {
            Button("Start as someone new", role: .destructive) { shell.startNew() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Your servers and DMs will see a new person. You can only get back to who you were with your 24 words or your backup.")
        }
    }
}

extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}

struct DevicesScreen: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        VStack(spacing: 0) {
            YouHeader(title: "Your devices")
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    Text("Each app or browser you use for encrypted DMs is a device. Every server has its own list.")
                        .font(Theme.font(14)).foregroundStyle(Theme.muted).padding(.horizontal, 4)
                    if shell.servers.isEmpty {
                        Text("No servers yet. Join one and it will show up here.").font(Theme.font(15)).foregroundStyle(Theme.muted)
                    }
                    ForEach(shell.servers) { server in
                        if let c = shell.connections[server.host] { ServerDevices(server: server, connection: c) }
                    }
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
    }
}

private struct ServerDevices: View {
    let server: JoinedServer
    let connection: ServerConnection
    @State private var removing: OwnDevice?

    var body: some View {
        YouGroup(server.name) {
            if !connection.online {
                note("Connect to this server to see your devices there.")
            } else if !connection.mlsReady {
                note("This server doesn't have encrypted DMs.")
            } else if let error = connection.ownDevicesError {
                note(error)
            } else if let list = connection.ownDevices {
                ForEach(list.filter(\.thisDevice) + list.filter { !$0.thisDevice }) { row($0) }
            } else {
                note("Loading…")
            }
        }
        .task(id: connection.mlsReady) { if connection.mlsReady { connection.listDevices() } }
        .alert("Remove this device?", isPresented: .init(get: { removing != nil }, set: { if !$0 { removing = nil } }), presenting: removing) { device in
            Button("Remove", role: .destructive) { connection.removeDevice(device.deviceId) }
        } message: { device in
            Text("\(device.name.map { "“\($0)”" } ?? "That device") won't get new encrypted DMs on \(server.name) anymore. The next time it connects, it deletes the encrypted DMs it has from there. To use it again, approve it like a new device.")
        }
    }

    private func note(_ text: String) -> some View {
        Text(text).font(Theme.font(14)).foregroundStyle(Theme.muted).frame(maxWidth: .infinity, alignment: .leading).padding(16)
    }

    private func row(_ device: OwnDevice) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(device.name ?? "Another device").font(Theme.font(16, 500)).foregroundStyle(Theme.text)
                if device.thisDevice { Text("This device").font(Theme.font(13)).foregroundStyle(Theme.accent) }
            }
            Spacer(minLength: 0)
            if !device.thisDevice {
                GrytButton(title: "Remove", tone: .ghost, size: .small) { removing = device }
                    .accessibilityLabel("Remove \(device.name ?? "Another device")")
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 12)
    }
}

struct LinkScreen: View {
    @Environment(Shell.self) private var shell
    let role: LinkRole
    @State private var code = ""

    var body: some View {
        VStack(spacing: 0) {
            YouHeader(title: role == .newDevice ? "Link this device" : "Link a device")
            ScrollView {
                VStack(alignment: .leading, spacing: 16) { content }
                    .padding(16)
                    .padding(.bottom, TabBar.space + 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .onAppear { if role == .newDevice, shell.linkRole != .newDevice { shell.linkThisDevice() } }
        // A phone that locks itself drops the connection halfway.
        .onChange(of: shell.linking && !shell.linkSteps.isEmpty, initial: true) { _, on in UIApplication.shared.isIdleTimerDisabled = on }
        .onDisappear {
            UIApplication.shared.isIdleTimerDisabled = false
            shell.stopScan()
            shell.leaveLink()
        }
    }

    @ViewBuilder private var content: some View {
        let state = shell.linkRole == role ? shell.link : nil
        let device = state?.device?.name ?? "The other device"
        switch (role, state?.phase) {
        case (.approver, nil):
            if shell.scanning == "link" {
                ScanBox(prompt: "Point the camera at the code on the new device.")
            } else {
                GrytButton(title: "Scan the code", wide: true) { shell.startScan("link") }
            }
            line("Or type the code the new device shows. It's on the new device under Link this device.")
            TextField("Code", text: $code)
                .font(Theme.font(22, 700)).foregroundStyle(Theme.text)
                .textInputAutocapitalization(.characters)
                .autocorrectionDisabled()
                .padding(12)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                .submitLabel(.go)
                .onSubmit { shell.approveDevice(code: code) }
                .accessibilityLabel("Code")
            GrytButton(title: "Link", wide: true) { shell.approveDevice(code: code) }
        case (.newDevice, nil), (.newDevice, "opening"):
            line("Asking for a code…")
        case (.newDevice, "warn"):
            line(state?.text ?? "")
            GrytButton(title: "Link anyway", wide: true) { shell.linkThisDevice(anyway: true) }
            GrytButton(title: "Cancel", tone: .neutral, wide: true) { shell.youPath.removeLast() }
        case (.newDevice, "showing"):
            if let qr = shell.linkQr {
                Image(uiImage: qr).interpolation(.none).resizable().frame(width: 220, height: 220).frame(maxWidth: .infinity)
                    .accessibilityLabel("Linking code as a QR code")
            }
            Text(state?.code ?? "").font(Theme.font(32, 800)).tracking(4).foregroundStyle(Theme.text).frame(maxWidth: .infinity)
                .accessibilityLabel("Linking code \(state?.code ?? "")")
                .accessibilityIdentifier("link-code")
            line("On a device that already has your Gryt, open You, then Link a device, and type this code.")
        case (_, "comparing"), (_, "confirming"):
            if role == .approver { line("\(device) wants to link. Check it shows these four, in this order.") } else { line("Check your other device shows these four, in this order. If it does, tap They match here and approve it there.") }
            if role == .approver, let near = state?.near { line(near) }
            emoji(state?.emoji ?? [])
            if role == .approver {
                GrytButton(title: "They match", wide: true) { shell.answerMatch(true) }
                GrytButton(title: "They don't match", tone: .neutral, wide: true) { shell.answerMatch(false) }
            } else {
                if shell.linkMatched { line("Waiting for your other device…") } else { GrytButton(title: "They match", wide: true) { shell.linkMatch() } }
                GrytButton(title: "They don't match", tone: .neutral, wide: true) { shell.mismatch() }
            }
        case (.approver, "claiming"), (.approver, "waiting"):
            line("Waiting for the new device…")
        case (_, "signing_in"), (.approver, "browser"), (.approver, "waiting_ready"), (.approver, "adding"), (.approver, "sending"), (.newDevice, "joining"), (.newDevice, "linked"), (_, "done"):
            let done = state?.phase == "done"
            Text(role == .approver ? (done ? "\(device) is linked" : "Linking \(device)") : done ? "This phone is linked" : "Linking this phone")
                .font(Theme.font(24, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
            if !done { LinkWarning() }
            if state?.phase == "browser" { line("Your sign-in server can’t approve this from inside Gryt, so it opened in your browser. Choose Yes there, then come back here.") }
            LinkSteps(steps: shell.linkSteps)
            if done { GrytButton(title: "Done", wide: true) { shell.youPath.removeLast() } }
        case (_, "ended"):
            line(state?.text ?? "Linking stopped before it finished.")
            GrytButton(title: "Try again", wide: true) { role == .newDevice ? shell.linkThisDevice(anyway: true) : shell.cancelPairing() }
        default:
            line("Linking…")
        }
    }

    private func line(_ text: String) -> some View {
        Text(text).font(Theme.font(15)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
    }

    private func emoji(_ list: [PairingEmoji]) -> some View {
        HStack(spacing: 8) {
            ForEach(Array(list.enumerated()), id: \.offset) { _, e in
                VStack(spacing: 4) {
                    Text(e.emoji).font(.system(size: 44))
                    Text(e.name).font(Theme.font(13)).foregroundStyle(Theme.muted)
                }
                .frame(maxWidth: .infinity)
            }
        }
        .padding(.vertical, 12)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("link-emoji")
    }
}

private struct LinkWarning: View {
    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            IconView(.warningFill, size: 24, color: Theme.warning)
            VStack(alignment: .leading, spacing: 2) {
                Text("Don’t close Gryt").font(Theme.font(17, 700)).foregroundStyle(Theme.text)
                Text("Keep it open on both devices until every step is done.").font(Theme.font(15)).foregroundStyle(Theme.text).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
        }
        .padding(14)
        .background(Theme.warning.opacity(0.14), in: RoundedRectangle(cornerRadius: Theme.radiusLg))
        .accessibilityElement(children: .combine)
    }
}

private struct LinkSteps: View {
    let steps: [LinkStep]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(steps, id: \.title) { step in
                HStack(alignment: .top, spacing: 12) {
                    Group {
                        switch step.state {
                        case .done: IconView(.checkCircleFill, size: 24, color: Theme.success)
                        case .now: ProgressView().tint(Theme.text)
                        case .next: Circle().strokeBorder(Theme.border, lineWidth: 2).frame(width: 20, height: 20)
                        }
                    }
                    .frame(width: 24, height: 24)
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(alignment: .firstTextBaseline) {
                            Text(step.title).font(Theme.font(16, step.state == .now ? 700 : 500)).foregroundStyle(step.state == .next ? Theme.muted : Theme.text)
                            Spacer(minLength: 8)
                            if let detail = step.detail { Text(detail).font(Theme.font(14)).monospacedDigit().foregroundStyle(Theme.muted).lineLimit(1) }
                        }
                        .frame(minHeight: 24)
                        if let share = step.share {
                            GeometryReader { geo in
                                Capsule().fill(Theme.surfaceHover)
                                Capsule().fill(Theme.accent).frame(width: max(6, geo.size.width * share))
                            }
                            .frame(height: 6)
                        }
                    }
                }
                .padding(.vertical, 11)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(step.title). \(["done": "Done", "now": "In progress", "next": "Coming up"][step.state.rawValue] ?? ""). \(step.detail ?? "")")
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 5)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
        .animation(.easeOut(duration: 0.25), value: steps)
    }
}
