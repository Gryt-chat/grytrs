import AVKit
import Gryt
import SwiftUI

struct CallPerson: Identifiable, Equatable {
    var id: String
    var name: String
    var muted: Bool
    var deafened: Bool
    var speaking: Bool
    var picture: URL?
    var camera = false
    var shares = 0
}

extension ServerConnection {
    func people(in call: VoiceCall) -> [CallPerson] {
        let seats = voiceSeats[call.channelId] ?? []
        let myName = seats.first { $0.user == me }?.name ?? members.first { $0.id == me }?.name ?? tr("You")
        let mine = CallPerson(id: me ?? "me", name: myName, muted: call.muted || serverMuted, deafened: call.deafened || serverDeafened, speaking: call.micSpeaking && !call.muted, picture: self.mine?.picture.flatMap(URL.init(string:)), camera: call.camera)
        guard call.conversation else {
            return [mine] + seats.filter { $0.user != me }.map {
                CallPerson(id: $0.user, name: $0.name, muted: $0.muted, deafened: $0.deafened, speaking: call.speaking.contains($0.user), picture: picture(of: $0.user), camera: $0.camera, shares: $0.shares)
            }
        }
        let convo = conversations.first { $0.id == call.channelId }
        let people = [convo?.other].compactMap { $0 } + (convo?.members ?? [])
        let name = { (id: String) in people.first { $0.id == id }?.nickname ?? self.members.first { $0.id == id }?.name ?? tr("Someone") }
        return [mine] + (callMembers[call.channelId] ?? []).filter { $0.id != me }.map {
            CallPerson(id: $0.id, name: name($0.id), muted: $0.muted, deafened: $0.deafened, speaking: call.speaking.contains($0.id), picture: picture(of: $0.id))
        }
    }
}

func callClock(_ seconds: Int) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60)
    return h > 0 ? String(format: "%d:%02d:%02d", h, m, s) : String(format: "%d:%02d", m, s)
}

struct CallSheet: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let call: VoiceCall

    var body: some View {
        VStack(spacing: 0) {
            let room = connection.channels.first { $0.id == call.channelId && $0.textInVoice == true }
            CallHeader(server: shell.servers.first { $0.host == connection.server.host } ?? connection.server, call: call, shrink: { shell.callOpen = false }, chat: room.map { room in { shell.openVoiceChat(connection, room) } })
            if let line {
                Text(line.text).font(Theme.font(14, 600)).foregroundStyle(line.problem ? Theme.danger : Theme.muted)
                    .multilineTextAlignment(.center).padding(.horizontal, 16).padding(.vertical, 8)
            }
            CallTiles(connection: connection, people: connection.people(in: call))
            CallControls(connection: connection, call: call, onMute: { connection.setVoice(muted: !call.muted, deafened: call.deafened) },
                         onDeafen: { connection.setVoice(muted: call.muted, deafened: !call.deafened) },
                         onLeave: shell.leaveCall)
        }
        .padding(.top, 20)
        .sheetLook([.large])
    }

    private var line: (text: String, problem: Bool)? {
        switch call.phase {
        case .asking: (tr("Asking the server…"), false)
        case .connecting: (tr("Connecting…"), false)
        case .connected: nil
        case let .failed(message): (message, true)
        }
    }
}

private struct CallHeader: View {
    let server: JoinedServer
    let call: VoiceCall
    let shrink: () -> Void
    var chat: (() -> Void)?

    var body: some View {
        HStack(spacing: 10) {
            Button(action: shrink) {
                IconView(.caretDownBold, size: 20).frame(width: 40, height: 40).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(tr("Shrink the call"))
            ServerIcon(server: server, size: 34)
            VStack(alignment: .leading, spacing: 1) {
                Text(call.name).font(Theme.font(17, 700)).foregroundStyle(Theme.text).lineLimit(1)
                TimelineView(.periodic(from: .now, by: 1)) { context in
                    HStack(spacing: 0) {
                        Text(server.name).foregroundStyle(Theme.muted)
                        if let since = call.since {
                            Text(" · \(callClock(max(0, Int(context.date.timeIntervalSince(since)))))").foregroundStyle(Theme.success).monospacedDigit()
                        }
                    }
                    .font(Theme.font(12)).lineLimit(1)
                }
            }
            Spacer(minLength: 0)
            if let chat {
                Button(action: chat) { IconView(.chatTeardropTextFill, size: 20).frame(width: 40, height: 40).glass(in: Circle()) }
                    .buttonStyle(PressScale()).accessibilityLabel(tr("Open the chat"))
            }
        }
        .padding(.leading, 8).padding(.trailing, 12).padding(.bottom, 12)
    }
}

private struct CallTiles: View {
    let connection: ServerConnection
    let people: [CallPerson]

    var body: some View {
        let shares = people.filter { $0.id != connection.me }.flatMap { p in (0..<p.shares).map { (key: "\(p.id)/\($0)", person: p, track: $0 + 1) } }
        GeometryReader { geo in
            // Shares sit full width above everyone, as in the phone app.
            let shareHeight = shares.isEmpty ? 0 : min(geo.size.width * 9 / 16, geo.size.height / 2)
            let left = geo.size.height - CGFloat(shares.count) * (shareHeight + 8)
            let columns = people.count <= 2 && left > geo.size.width ? 1 : people.count <= 4 ? 2 : 3
            let rows = (people.count + columns - 1) / columns
            let height = max(80, (left - CGFloat(rows - 1) * 8) / CGFloat(max(rows, 1)))
            ScrollView {
                VStack(spacing: 8) {
                    ForEach(shares, id: \.key) { ShareTile(connection: connection, person: $0.person, track: $0.track).frame(height: shareHeight) }
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: columns), spacing: 8) {
                        ForEach(people) { CallTile(connection: connection, person: $0).frame(height: height) }
                    }
                }
            }
            .scrollDisabled(left > 0)
        }
        .padding(.horizontal, 8)
    }
}

private struct ShareTile: View {
    let connection: ServerConnection
    let person: CallPerson
    let track: Int
    @State private var watching = false
    @State private var full = false

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 16).fill(Theme.surfaceRaised)
            if watching {
                VideoView(connection: connection, user: person.id, track: track).clipShape(RoundedRectangle(cornerRadius: 16))
                    .onTapGesture { full = true }
                    .accessibilityElement().accessibilityLabel(person.name).accessibilityHint(tr("Opens it fullscreen")).accessibilityAddTraits(.isButton)
                Button { watching = false } label: {
                    IconView(.xBold, size: 14, color: .white).frame(width: 26, height: 26).background(Color.black.opacity(0.45), in: Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(trf("Stop watching {name}", ["name": person.name]))
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing).padding(8)
            } else {
                Button(tr("Watch")) { watching = true }.buttonStyle(.bordered).tint(Theme.text)
            }
            Text(person.name).font(Theme.font(16, 500)).foregroundStyle(watching ? .white : Theme.text).lineLimit(1)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                .padding(.leading, 12).padding(.bottom, 9).padding(.trailing, 34)
                .allowsHitTesting(false)
        }
        .fullScreenCover(isPresented: $full) { FullscreenShare(connection: connection, user: person.id, track: track) }
    }
}

// A watched share filling the screen, turned sideways when it's wider than a portrait phone.
private struct FullscreenShare: View {
    let connection: ServerConnection
    let user: String
    let track: Int
    @Environment(\.dismiss) private var dismiss
    @State private var video: CGSize?

    var body: some View {
        GeometryReader { geo in
            let turn = geo.size.height > geo.size.width && (video.map { $0.width > $0.height } ?? false)
            ZStack(alignment: .topTrailing) {
                VideoView(connection: connection, user: user, track: track) { video = $0 }
                Button { dismiss() } label: {
                    IconView(.cornersInBold, size: 20, color: .white).frame(width: 40, height: 40).background(Color.black.opacity(0.5), in: Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(tr("Exit fullscreen"))
                .padding(16)
            }
            .frame(width: turn ? geo.size.height : geo.size.width, height: turn ? geo.size.width : geo.size.height)
            .rotationEffect(.degrees(turn ? 90 : 0))
            .frame(width: geo.size.width, height: geo.size.height)
        }
        .background(.black)
        .ignoresSafeArea()
        .statusBarHidden()
    }
}

// How loud one person is for you, held out of their tile.
private struct VolumeSheet: View {
    let connection: ServerConnection
    let person: CallPerson

    private var percent: Int { connection.volumes[person.id] ?? 100 }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(person.name).font(Theme.font(20, 700)).foregroundStyle(Theme.text).lineLimit(1).accessibilityAddTraits(.isHeader)
            HStack {
                Text(tr("Volume")).foregroundStyle(Theme.muted)
                Spacer()
                Text(verbatim: "\(percent)%").foregroundStyle(Theme.text).monospacedDigit()
            }
            .font(Theme.font(15, 600)).accessibilityHidden(true)
            Slider(value: Binding { Double(percent) } set: { set(Int($0)) }, in: 0 ... 200, step: 5)
                .tint(Theme.accent).accessibilityLabel(tr("Volume")).accessibilityValue("\(percent)%")
            GrytButton(title: tr("Reset volume"), tone: .neutral, wide: true) { set(nil) }
        }
        .padding(.horizontal, 16).padding(.top, 28).padding(.bottom, 16)
        .sheetLook()
    }

    private func set(_ percent: Int?) {
        guard percent != connection.volumes[person.id] else { return }
        connection.ask(.userVolumes(serverUserId: person.id, percent: percent))
    }
}

private struct CallTile: View {
    let connection: ServerConnection
    let person: CallPerson
    @State private var louder = false

    var body: some View {
        let mine = person.id == connection.me
        GeometryReader { geo in
            let avatar = min(geo.size.width, geo.size.height) * 0.38
            ZStack {
                RoundedRectangle(cornerRadius: 16).fill(Theme.surfaceRaised)
                if person.camera {
                    let mirrored = person.id == connection.me && connection.call?.front == true
                    VideoView(connection: connection, user: person.id, track: 0, fill: true).scaleEffect(x: mirrored ? -1 : 1).clipShape(RoundedRectangle(cornerRadius: 16))
                } else {
                    Avatar(size: avatar, picture: person.picture)
                        .overlay(Circle().strokeBorder(Theme.success, lineWidth: 3).padding(-5).opacity(person.speaking ? 1 : 0))
                        .animation(.easeOut(duration: 0.15), value: person.speaking)
                }
                Text(person.name).font(Theme.font(16, 500)).foregroundStyle(Theme.text).lineLimit(1)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                    .padding(.leading, 12).padding(.bottom, 9).padding(.trailing, 34)
                if person.deafened || person.muted {
                    IconView(person.deafened ? .earSlashFill : .microphoneSlashFill, size: 13, color: .white)
                        .frame(width: 22, height: 22).background(Color.black.opacity(0.35), in: Circle())
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing).padding(8)
                }
            }
        }
        .contentShape(Rectangle())
        .holds(enabled: !mine, open)
        .sheet(isPresented: $louder) { VolumeSheet(connection: connection, person: person) }
        .accessibilityElement(children: .ignore)
        .accessibilityActions { if !mine { Button(tr("Volume"), action: open) } }
        .accessibilityLabel([person.name, person.speaking ? tr("speaking") : nil, person.deafened ? tr("deafened") : person.muted ? tr("muted") : nil].compactMap { $0 }.joined(separator: ", "))
    }

    private func open() {
        connection.ask(.userVolumes(serverUserId: nil, percent: nil))
        louder = true
    }
}

enum ControlState { case idle, off, blocked, live }

struct ControlButton: View {
    let icon: Icon
    let label: String
    var state = ControlState.idle
    var size: CGFloat = 52
    let action: () -> Void

    var body: some View {
        Button(action: action) { ControlFace(icon: icon, state: state, size: size) }
            .buttonStyle(PressScale())
            .accessibilityLabel(label)
    }
}

struct ControlFace: View {
    let icon: Icon
    var state = ControlState.idle
    var size: CGFloat = 52

    var body: some View {
        let tint = state == .live ? Theme.success : state == .idle ? Theme.text : Theme.danger
        IconView(icon, size: 22, color: tint)
            .frame(width: size, height: size)
            .background(state == .off || state == .live ? tint.opacity(0.18) : Theme.surfaceRaised, in: Circle())
            .overlay(alignment: .bottomTrailing) {
                if state == .blocked { IconView(.lockSimpleFill, size: size / 4.3, color: Theme.danger).padding(size * 0.16) }
            }
            .opacity(state == .blocked ? 0.6 : 1)
    }
}

private struct CameraButton: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let call: VoiceCall

    var body: some View {
        if call.camera {
            Menu {
                Button(tr("Switch camera")) { connection.setCamera(on: true, front: !call.front) { shell.show($0) } }
                Button(tr("Turn camera off"), role: .destructive) { connection.setCamera(on: false) }
            } label: {
                ControlFace(icon: .cameraFill, state: .live)
            }
            .accessibilityLabel(tr("Camera is on"))
        } else if call.conversation || connection.may(call.channelId, "share_video") {
            ControlButton(icon: .cameraSlashFill, label: tr("Turn the camera on")) { connection.setCamera(on: true, front: call.front) { shell.show($0) } }
        }
    }
}

private struct ScreenButton: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let call: VoiceCall

    var body: some View {
        if call.screen != .off {
            ControlButton(icon: .monitorArrowUpFill, label: tr("Stop sharing your screen"), state: .live) { connection.stopScreen() }
                .opacity(call.screen == .asked ? 0.6 : 1)
        } else if call.phase == .connected, call.conversation || connection.may(call.channelId, "share_screen") {
            ControlButton(icon: .monitorArrowUpFill, label: tr("Share your screen")) { connection.shareScreen { shell.show($0) } }
        }
    }
}

private struct TalkButton: View {
    let connection: ServerConnection

    var body: some View {
        IconView(.microphoneFill, size: 22, color: connection.talking ? Theme.onAccent : Theme.text)
            .frame(width: 52, height: 52)
            .background(connection.talking ? Theme.accent : Theme.surfaceRaised, in: Circle())
            .gesture(DragGesture(minimumDistance: 0).onChanged { _ in connection.talking = true }.onEnded { _ in connection.talking = false })
            .accessibilityLabel(tr("Hold to talk"))
            .accessibilityAddTraits(connection.talking ? [.isButton, .isSelected] : .isButton)
    }
}

private struct CallControls: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let call: VoiceCall
    let onMute: () -> Void
    let onDeafen: () -> Void
    let onLeave: () -> Void

    var body: some View {
        // Six buttons at 12 apart don't fit an iPhone 375 points wide.
        HStack(spacing: 8) {
            let (lockedMic, lockedEar) = (connection.serverMuted, connection.serverDeafened)
            if connection.pushToTalk, !call.muted, !lockedMic {
                TalkButton(connection: connection)
            } else {
                ControlButton(icon: call.muted || lockedMic ? .microphoneSlashFill : .microphoneFill, label: call.muted || lockedMic ? tr("Unmute") : tr("Mute"), state: lockedMic ? .blocked : call.muted ? .off : .idle) {
                    if lockedMic { shell.show(tr("You are server muted by an admin.")) } else { onMute() }
                }
            }
            ControlButton(icon: call.deafened || lockedEar ? .earSlashFill : .earFill, label: call.deafened || lockedEar ? tr("Undeafen") : tr("Deafen"), state: lockedEar ? .blocked : call.deafened ? .off : .idle) {
                if lockedEar { shell.show(tr("You are server deafened by an admin.")) } else { onDeafen() }
            }
            CameraButton(connection: connection, call: call)
            ScreenButton(connection: connection, call: call)
            RouteButton()
            Button(action: onLeave) {
                IconView(call.conversation ? .phoneDisconnectFill : .signOutFill, size: 22, color: Theme.onDanger).frame(width: 52, height: 52).background(Theme.danger, in: Circle())
            }
            .buttonStyle(PressScale())
            .accessibilityLabel(tr("Leave"))
        }
        .padding(.vertical, 12)
    }
}

private struct RouteButton: View {
    var body: some View {
        IconView(.speakerHighFill, size: 22)
            .frame(width: 52, height: 52)
            .background(Theme.surfaceRaised, in: Circle())
            .overlay { RoutePicker().clipShape(Circle()) }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(tr("Choose output"))
    }
}

private struct RoutePicker: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let picker = AVRoutePickerView()
        (picker.tintColor, picker.activeTintColor) = (.clear, .clear)
        picker.prioritizesVideoDevices = false
        return picker
    }

    func updateUIView(_ view: AVRoutePickerView, context: Context) {}
}

struct CallButton: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let call: VoiceCall

    var body: some View {
        Button { shell.callOpen = true } label: {
            ServerIcon(server: connection.server, size: 50)
                .clipShape(Circle())
                .padding(3)
                .overlay(Circle().strokeBorder(Theme.success, lineWidth: 3))
                .overlay(alignment: .bottomTrailing) {
                    IconView(.phoneFill, size: 11, color: Theme.bg)
                        .frame(width: 22, height: 22)
                        .background(Theme.success, in: Circle())
                        .overlay(Circle().strokeBorder(Theme.bg, lineWidth: 2))
                        .offset(x: 5, y: 5)
                }
        }
        .buttonStyle(PressScale())
        .contextMenu {
            Button(call.muted ? tr("Unmute") : tr("Mute")) { connection.setVoice(muted: !call.muted, deafened: call.deafened) }
            Button(call.deafened ? tr("Undeafen") : tr("Deafen")) { connection.setVoice(muted: call.muted, deafened: !call.deafened) }
            Button(tr("Leave"), role: .destructive, action: shell.leaveCall)
        }
        .accessibilityLabel(trf("Show the call, {name}", ["name": call.name]))
        .accessibilityHint(tr("Hold for mute, deafen and leave"))
    }
}

struct IncomingCallCard: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let ring: Ring

    var body: some View {
        let caller = ring.from.nickname ?? tr("Somebody")
        VStack(spacing: 12) {
            HStack(spacing: 12) {
                Avatar(size: 40, picture: connection.picture(of: ring.from.id))
                VStack(alignment: .leading, spacing: 1) {
                    Text(connection.title(of: ring.conversationId, or: caller)).font(Theme.font(17, 600)).foregroundStyle(Theme.text).lineLimit(1)
                    Text(trf("{name} is calling", ["name": caller])).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .accessibilityElement(children: .combine)
            HStack(spacing: 8) {
                GrytButton(title: tr("Answer"), wide: true) { shell.answer(host: connection.server.host, conversationId: ring.conversationId) }
                GrytButton(title: tr("Decline"), tone: .ghost, wide: true) { connection.decline(ring.conversationId) }
            }
        }
        .padding(16)
        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
        .padding(.horizontal, 12).padding(.top, 8)
        .onAppear { Ringtone.shared.start(shell.notify?.ringtone) }
        .onDisappear { Ringtone.shared.stop() }
        .task(id: ring.expiresAt) {
            let left = ring.expiresAt / 1000 - Date().timeIntervalSince1970
            if left > 0 { try? await Task.sleep(for: .seconds(left)) }
            if connection.ringing == ring { connection.ringing = nil }
        }
    }
}

@MainActor
final class Ringtone {
    static let shared = Ringtone()
    private var player: AVAudioPlayer?

    func start(_ id: String?) {
        guard player == nil, ProcessInfo.processInfo.environment["GRYT_DEV_SILENT"] == nil,
              let url = Bundle.main.url(forResource: "ring-\(id ?? "classic")", withExtension: "mp3") else { return }
        player = try? AVAudioPlayer(contentsOf: url)
        player?.numberOfLoops = -1
        player?.play()
    }

    func stop() {
        player?.stop()
        player = nil
    }
}

struct VoiceSeats: View {
    let seats: [Seat]
    var picture: (String) -> URL? = { _ in nil }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(seats, id: \.user) { seat in
                HStack(spacing: 8) {
                    Avatar(size: 22, picture: picture(seat.user))
                    Text(seat.name).font(Theme.font(14)).foregroundStyle(Theme.muted).lineLimit(1)
                    Spacer(minLength: 0)
                    if seat.deafened { IconView(.earSlashFill, size: 14, color: Theme.danger) } else if seat.muted { IconView(.microphoneSlashFill, size: 14, color: Theme.danger) }
                }
                .padding(.leading, 60).padding(.trailing, 14).frame(minHeight: 30)
                .accessibilityElement(children: .combine)
            }
        }
        .padding(.bottom, 6)
    }
}
