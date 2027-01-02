import AVFoundation
import Gryt
import PhotosUI
import SwiftUI

struct DmHeader: View {
    @Environment(Shell.self) private var shell
    let server: JoinedServer
    let connection: ServerConnection
    let conversation: Conversation
    let openInfo: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            Button { shell.openDm = nil } label: { round(.caretLeftBold, 22) }.accessibilityLabel(tr("Back"))
            HStack(spacing: 10) {
                Avatar(size: 32, picture: connection.picture(of: conversation.other?.id))
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 6) {
                        EmojiText(conversation.title, size: 17).font(Theme.font(17, 700)).foregroundStyle(Theme.text).lineLimit(1)
                        IconView(.caretRightBold, size: 12, color: Theme.text.opacity(0.7))
                    }
                    Text(server.name).font(Theme.font(13)).foregroundStyle(Theme.text.opacity(0.7)).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .contentShape(Rectangle())
            .onTapGesture(perform: openInfo)
            .accessibilityElement(children: .combine)
            .accessibilityAction(named: tr("Conversation info"), openInfo)
            if connection.calling?.conversationId == conversation.id {
                Button { shell.startCall(connection, conversation) } label: { round(.phoneDisconnectFill, 22, Theme.danger) }.accessibilityLabel(tr("Cancel the call"))
            } else {
                Button { shell.startCall(connection, conversation) } label: { round(.phoneFill, 22) }.accessibilityLabel(tr("Start a call"))
                Button { shell.startCall(connection, conversation, video: true) } label: { round(.videoCameraFill, 24) }.accessibilityLabel(tr("Start a video call"))
            }
        }
        .buttonStyle(PressScale())
        .padding(.leading, 16).padding(.trailing, 12).padding(.top, 6).padding(.bottom, 16)
    }

    private func round(_ icon: Icon, _ size: CGFloat, _ color: Color = Theme.text) -> some View {
        IconView(icon, size: size, color: color).frame(width: 44, height: 44).glass(in: Circle()).contentShape(Circle())
    }
}

// The newest pin first; each tap goes to it and moves on to the next.
struct DmPins: View {
    let pins: [Message]
    let jump: (String) -> Void
    @State private var at = 0

    var body: some View {
        let shown = pins[min(at, pins.count - 1)]
        Button {
            jump(shown.messageId)
            at = (at + 1) % pins.count
        } label: {
            HStack(spacing: 14) {
                VStack(spacing: 4) {
                    ForEach(0 ..< min(pins.count, 4), id: \.self) { i in Capsule().fill(i == min(at, 3) ? Theme.text : Theme.border).frame(width: 2) }
                }
                .frame(height: 32)
                IconView(.pushPinFill, size: 16).frame(width: 32, height: 32).background(Theme.surface, in: Circle())
                EmojiText(shown.text.isEmpty ? (shown.sealed != nil ? tr("Encrypted message") : tr("Attachment")) : shown.text, size: 15).font(Theme.font(15, 600)).foregroundStyle(Theme.text).lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.leading, 7).padding(.trailing, 16).frame(height: 58)
            .background(Theme.text.opacity(0.05))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(trf("Pinned: {message}", ["message": shown.text]))
        .onChange(of: pins.count) { at = 0 }
    }
}

// Something that happened rather than somebody talking, in the middle of the chat.
struct DmLine: View {
    let message: Message
    let me: String?
    let themes: () -> Void

    var body: some View {
        let theme = message.text.range(of: #"^\[@[^\]]*\]\(mention:[^)]*\) (removed the theme$|changed the theme($| to ))"#, options: .regularExpression) != nil
        HStack(spacing: 4) {
            EmojiText("\(words)\(theme ? "." : "")", size: 12.5).foregroundStyle(Theme.text)
            if theme { Button(action: themes) { Text(tr("Change theme")).font(Theme.font(12.5, 700)).underline().foregroundStyle(Theme.accentText) }.buttonStyle(.plain) }
            else if message.createdAt != nil { Text(verbatim: MessageTimes.time(MessageTimes.date(message.createdAt))).foregroundStyle(Theme.muted).fixedSize() }
        }
        .font(Theme.font(12.5)).multilineTextAlignment(.center)
        .onPill()
        .frame(maxWidth: .infinity).padding(.horizontal, 24).padding(.top, 14).padding(.bottom, 6)
    }

    private func plain(_ text: String) -> String { text.withoutMentionMarkup.replacingOccurrences(of: "@", with: "") }

    private var words: String {
        guard let me, message.text.hasPrefix("[@"), let own = message.text.range(of: "](mention:\(me))"), !message.text[..<own.lowerBound].contains("]") else { return plain(message.text) }
        return plain("You\(message.text[own.upperBound...])")
    }
}

struct DmTime: View {
    let label: String

    var body: some View {
        Text(verbatim: label).font(Theme.font(12, 600)).foregroundStyle(Theme.muted).onPill()
            .frame(maxWidth: .infinity).padding(.top, 18).padding(.bottom, 4)
            .accessibilityAddTraits(.isHeader)
    }
}

private struct PullToReply: ViewModifier {
    let left: Bool
    let enabled: Bool
    @Binding var pull: DmPull
    let reply: (() -> Void)?

    func body(content: Content) -> some View {
        content.dmPan(left: left, enabled: enabled) { pull.distance = $0 } ended: { done in
            if done, pull.armed { reply?() }
            withAnimation(.spring(response: 0.35, dampingFraction: 0.75)) { pull.distance = 0 }
        }
    }
}

// A message in Bubbles, in any chat: no times, and a run from one person joined into one shape with their face at its foot.
struct BubbleRow: View {
    @Environment(Shell.self) private var shell
    let message: Message
    let place: ChatLayout.Place
    let mine: Bool
    let named: Bool
    let picture: URL?
    let connection: ServerConnection
    var parent: Message?
    var pinned = false
    var answer = false
    var thread: ThreadSummary?
    var jump: (() -> Void)?
    var reply: (() -> Void)?
    let hold: (CGRect) -> Void
    @Environment(\.colorScheme) private var scheme
    @State private var frame = CGRect.zero
    @State private var pull = DmPull()

    var body: some View {
        let right = mine && shell.ownSide == "right"
        let marks = [pinned ? tr("pinned") : nil, message.edited == true ? tr("edited") : nil, message.sharedBy.map { _ in trf("shared by {name}", ["name": message.sharedName ?? tr("them")]) }].compactMap { $0 }
        let reacted = message.reactions?.isEmpty == false
        HStack(alignment: .bottom, spacing: 12) {
            if !right {
                if place.last { Avatar(size: 28, picture: picture, initial: message.initial).onTapGesture(perform: openCard).padding(.bottom, reacted && marks.isEmpty ? DmReactions.drop : 0) } else { Color.clear.frame(width: 28, height: 1) }
            }
            VStack(alignment: right ? .trailing : .leading, spacing: 2) {
                if answer { AnswerMark() }
                if named, place.first, !mine, message.replyTo == nil {
                    HStack(spacing: 6) {
                        EmojiText(message.nickname ?? message.senderId ?? "", size: 12).font(Theme.font(12, 600)).foregroundStyle(connection.nameColor(message.senderId, scheme) ?? Theme.muted).lineLimit(1)
                        if message.bot == true { BotTag() }
                    }
                        .onPill().padding(.bottom, 2).onTapGesture(perform: openCard)
                }
                if message.replyTo != nil { DmQuote(message: message, parent: parent, me: connection.me, group: named, right: right, jump: jump) }
                DmBody(message: message, place: place, right: right, mine: mine, connection: connection)
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame = $0 }
                    .contentShape(Rectangle())
                    .holds { hold(frame) }
                    // Theirs only by the bubble: beside it, the same drag goes back.
                    .modifier(PullToReply(left: false, enabled: reply != nil && !right, pull: $pull, reply: reply))
                    .padding(.bottom, reacted ? DmReactions.drop : 0)
                if !marks.isEmpty { Text(verbatim: marks.joined(separator: " · ")).font(Theme.font(12)).foregroundStyle(Theme.muted).onPill() }
                if let thread { RepliesLine(thread: thread, connection: connection) }
            }
            .offset(x: right ? -pull.distance : pull.distance)
            .frame(maxWidth: .infinity, alignment: right ? .trailing : .leading)
        }
        .padding(.leading, right ? 72 : 16).padding(.trailing, right ? 8 : 56)
        .padding(.top, place.first ? 12 : 2)
        .background(alignment: right ? .trailing : .leading) { if pull.distance > 0 { DmReplyIcon(pull: pull, right: right) } }
        .contentShape(Rectangle())
        .modifier(PullToReply(left: true, enabled: reply != nil && right, pull: $pull, reply: reply))
        .sensoryFeedback(trigger: pull.armed) { _, armed in armed ? .impact(weight: .light) : nil }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(message.nickname ?? ""), \(MessageTimes.time(MessageTimes.date(message.createdAt))): \(message.sealedNote ?? message.text)")
        .accessibilityAction(named: tr("Show card"), openCard)
    }

    private func openCard() { shell.openCard(message.senderId, connection) }
}

// The message itself, in the chat and lifted out of it by the hold menu.
struct DmBody: View {
    @Environment(\.dmLook) private var look
    let message: Message
    let place: ChatLayout.Place
    let right: Bool
    let mine: Bool
    let connection: ServerConnection

    var body: some View {
        VStack(alignment: right ? .trailing : .leading, spacing: 2) {
            if message.emojiOnly { MessageText(message: message, host: connection.server.host, size: 17, lineSpacing: 2).padding(.horizontal, 5) }
            else if !message.cardOnly, !message.text.isEmpty || message.sealedNote != nil { bubble { MessageText(message: message, host: connection.server.host, size: 17, lineSpacing: 2).padding(.horizontal, 13).padding(.vertical, 9.5) } }
            if let poll = message.poll {
                PollCard(poll: poll) { connection.ask(.pollVote(conversationId: message.conversationId, messageId: message.messageId, choices: $0)) }
            }
            if let file = message.files?.first, let note = file.voice {
                bubble { VoiceNoteView(file: file, note: note).padding(.leading, 5).padding(.trailing, 12).padding(.vertical, 5) }
            } else if let files = message.files, !files.isEmpty { Attachments(files: files, report: connection.can(message, in: message.conversationId).report) }
            if message.cards != nil { WebhookCards(message: message, connection: connection) }
            if let links = message.links, !links.isEmpty { LinkCards(urls: links, message: message, mine: mine, connection: connection) }
        }
        .overlay(alignment: .bottomLeading) {
            if message.reactions?.isEmpty == false { DmReactions(message: message, connection: connection).fixedSize().offset(x: 6, y: DmReactions.drop) }
        }
    }

    private func bubble(@ViewBuilder _ content: () -> some View) -> some View {
        let (top, bottom): (CGFloat, CGFloat) = (place.first ? 20 : 4, place.last ? 20 : 4)
        let ink = look.flatMap { UIColor(hex: mine ? $0.sentInk : $0.receivedInk) }.map(Color.init(uiColor:))
        return content()
            .environment(\.bubbleInk, ink)
            .background { if let look { BubbleFill(look: look, mine: mine) } else if mine { Theme.accent.opacity(0.2).background(Theme.bg) } else { Theme.surfaceRaised } }
            .clipShape(UnevenRoundedRectangle(topLeadingRadius: right ? 20 : top, bottomLeadingRadius: right ? 20 : bottom, bottomTrailingRadius: right ? bottom : 20, topTrailingRadius: right ? top : 20))
    }
}

// Adding things is always on the left and emoji on the right. The microphone turns into Send once there's something to send.
struct DmComposer: View {
    @Environment(Shell.self) private var shell
    @Environment(\.scenePhase) private var phase
    let server: JoinedServer
    let connection: ServerConnection
    let conversation: Conversation
    var chain: ChainBox?
    @Environment(\.dmLook) private var look
    @State private var draft = ""
    @State private var focused = false
    @State private var selection = NSRange(location: 0, length: 0)
    @State private var staged: [StagedFile] = []
    @State private var uploading = false
    @State private var problem: String?
    @State private var photos: [PhotosPickerItem] = []
    @State private var choosingPhotos = false
    @State private var choosingCamera = false
    @State private var choosingFiles = false
    @State private var choosingEmoji = false

    var body: some View {
        let label = editing != nil ? tr("Edit your message") : chain != nil ? tr("Reply in thread") : conversation.request?.hint ?? tr("Message …")
        let sending = connection.dmFiles[conversation.id] != nil
        VStack(spacing: 8) {
            if focused { ComposerTools(text: $draft, selection: $selection, connection: connection, conversationId: conversation.id, formats: selection.length > 0).background(Theme.surface, in: RoundedRectangle(cornerRadius: 14)) }
            if let editing {
                ComposerContext(label: tr("Editing message"), quote: editing.quote, cancelLabel: tr("Stop editing"), cancel: stopEditing)
            } else if let parent = connection.replying[key] {
                ReplyBar(parent: parent, mine: parent.senderId == connection.me) { connection.replying[key] = nil }
            }
            VStack(spacing: 0) {
                if !staged.isEmpty { StagedStrip(files: staged, busy: sending) { gone in staged.removeAll { $0.id == gone.id } } }
                if let problem {
                    Text(verbatim: problem).font(Theme.font(13)).foregroundStyle(Theme.danger).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 16).padding(.top, 8)
                }
                HStack(alignment: .bottom, spacing: 0) {
                    let idle = trimmed.isEmpty && staged.isEmpty && editing == nil
                    if editing == nil {
                        Menu {
                            Button(tr("Camera")) { attach(openCamera) }
                            Button(tr("Photos")) { attach { choosingPhotos = true } }
                            Button(tr("Files")) { attach { choosingFiles = true } }
                            if conversation.themes, chain == nil { Button(tr("Theme")) { shell.openDmThemes(DmTarget(host: server.host, id: conversation.id), conversation.theme) } }
                        } label: { IconView(.plusBold, size: 20, color: look == nil ? Theme.text : Theme.onAccent).frame(width: 34, height: 34).background(look == nil ? Theme.text.opacity(0.08) : Theme.accent, in: Circle()).contentShape(Circle()) }
                        .padding(.leading, 5).padding(.bottom, 4.5)
                        .accessibilityLabel(tr("Add a picture or a file"))
                    }
                    ComposerField(text: $draft, selection: $selection, focused: $focused, label: trf("Message {name}", ["name": conversation.title]), size: 17, connection: connection)
                        .overlay(alignment: .leading) {
                            if draft.isEmpty { Text(label).font(Theme.font(17)).foregroundStyle(Theme.muted).allowsHitTesting(false).accessibilityHidden(true) }
                        }
                        .padding(.leading, editing == nil ? 9 : 16).padding(.vertical, 11)
                    Button { connection.ask(.emojiPicker); choosingEmoji = true } label: { small(.smileyFill) }.accessibilityLabel(tr("Emoji"))
                    if idle {
                        Button { attach(record) } label: { small(.microphoneFill) }.padding(.trailing, 6).accessibilityLabel(tr("Record a voice message"))
                    } else {
                        Button(action: send) {
                            Group {
                                if sending { ProgressView().tint(Theme.onAccent) } else { IconView(editing != nil ? .checkBold : .paperPlaneTiltFill, size: 19, color: Theme.onAccent) }
                            }
                            .frame(width: 50, height: 34).background(Theme.accent, in: Capsule())
                        }
                        .padding(.leading, 2).padding(.trailing, 5).padding(.bottom, 4.5)
                        .accessibilityLabel(editing != nil ? tr("Save") : sending ? tr("Sending") : tr("Send"))
                    }
                }
                .buttonStyle(PressScale())
                .frame(minHeight: 43)
            }
            .glass(in: RoundedRectangle(cornerRadius: 21.5), interactive: false)
            // The box stays under the recorder, so the keyboard doesn't drop.
            .opacity(recorder == nil ? 1 : 0).accessibilityHidden(recorder != nil).allowsHitTesting(recorder == nil)
            .overlay(alignment: .bottom) {
                if let recorder { VoiceBar(recorder: recorder, sending: sending, drop: dropRecording, send: sendRecording) }
            }
            if recorder != nil, let problem { Text(verbatim: problem).font(Theme.font(13)).foregroundStyle(Theme.danger).padding(.horizontal, 12).padding(.vertical, 6).background(Theme.surface, in: Capsule()) }
        }
        .padding(.horizontal, 8).padding(.bottom, 8)
        .composerGround(editing != nil || connection.replying[key] != nil, middle: 8 + 21.5)
        .animation(.easeOut(duration: 0.15), value: trimmed.isEmpty)
        .onChange(of: key, initial: true) { _, key in draft = connection.privateDrafts[key] ?? "" }
        .onChange(of: draft) { _, text in
            guard editing == nil else { return }
            connection.privateDrafts[key] = trimmed.isEmpty ? nil : text
        }
        .onChange(of: connection.returned[key], initial: true) { _, text in
            if let text { (draft, connection.returned[key]) = (text, nil) }
        }
        .onChange(of: connection.replying[key]?.messageId) { _, id in if id != nil { focused = true } }
        .onChange(of: editing?.messageId, initial: true) { _, id in
            if id != nil, let editing {
                (draft, focused) = (editing.draft ?? editing.text, true)
                selection = NSRange(location: draft.utf16.count, length: 0)
            }
        }
        .onChange(of: connection.filesSent[conversation.id]) { _, done in
            guard let done, uploading else { return }
            uploading = false
            if recorder != nil {
                if let error = done.error { problem = error } else { (shell.recordings[key], connection.replying[key]) = (nil, nil) }
                return
            }
            if let error = done.error { problem = error } else { (staged, draft, connection.replying[key]) = ([], "", nil) }
        }
        .photosPicker(isPresented: $choosingPhotos, selection: $photos, maxSelectionCount: maxAttachments, matching: .any(of: [.images, .videos]), preferredItemEncoding: .compatible)
        .onChange(of: photos) { _, items in
            guard !items.isEmpty else { return }
            photos = []
            Task { for item in items { if let file = await stagedPhoto(item) { stage(file) } else { problem = tr("Couldn’t read that file.") } } }
        }
        .fullScreenCover(isPresented: $choosingCamera) {
            CameraPicker { image in
                choosingCamera = false
                guard let image else { return }
                if let shot = stagedShot(image) { stage(shot) } else { problem = tr("Couldn’t read that picture.") }
            }
            .ignoresSafeArea()
        }
        .fileImporter(isPresented: $choosingFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            ((try? result.get()) ?? []).compactMap { stagedFile($0) }.forEach(stage)
        }
        .onChange(of: phase) { _, now in if now == .background { recorder?.stop() } }
        .onDisappear { recorder?.stop() }
        .sheet(isPresented: $choosingEmoji) { EmojiPicker(connection: connection, title: msg("Emoji")) { insert($0) } }
    }

    private func small(_ icon: Icon) -> some View { IconView(icon, size: 24).frame(width: 40, height: 43).contentShape(Rectangle()) }

    private func attach(_ then: () -> Void) {
        problem = nil
        if let request = conversation.request { return shell.show(request.files) }
        then()
    }

    private var recorder: VoiceRecorder? { shell.recordings[key] }

    private func record() {
        if shell.inCall != nil { return shell.show(tr("You’re in a call"), tr("Hang up to record a voice message.")) }
        shell.voicePlayer.stop()
        Task {
            if ProcessInfo.processInfo.environment["GRYT_DEV_MIC"] == nil, await !AVAudioApplication.requestRecordPermission() {
                return shell.show(tr("Gryt can’t use the microphone"), tr("Turn it on for Gryt in Settings."))
            }
            let made = VoiceRecorder()
            do { try made.start() } catch { return shell.show(tr("The microphone didn’t start"), tr("Another app may be using it.")) }
            shell.recordings[key] = made
        }
    }

    private func dropRecording() {
        guard connection.dmFiles[conversation.id] == nil else { return }
        recorder?.drop()
        (shell.recordings[key], problem) = (nil, nil)
    }

    private func sendRecording() {
        guard let recorder, connection.dmFiles[conversation.id] == nil else { return }
        problem = nil
        if let notice = dmNotice(connection.dmModes[conversation.id], conversation) { recorder.stop(); return shell.show(notice, tr("Your voice message is still here.")) }
        recorder.stop()
        shell.whenTermsAgreed {
            uploading = true
            connection.sendFiles("", [recorder.finish()], to: conversation, replyTo: replyTo)
        }
    }

    private func openCamera() {
        guard UIImagePickerController.isSourceTypeAvailable(.camera) else { return problem = tr("There’s no camera on this device.") }
        if [.denied, .restricted].contains(AVCaptureDevice.authorizationStatus(for: .video)) { return problem = tr("Camera access is off for Gryt. Turn it on in Settings.") }
        choosingCamera = true
    }

    private func stage(_ file: StagedFile) { if staged.count < maxAttachments { staged.append(file) } }

    private func insert(_ emoji: String) {
        var next = ComposerEdit(text: draft, selection: selection)
        next.replace(selection, with: emoji)
        (draft, selection, focused) = (next.text, next.selection, true)
    }

    private var key: String { chain?.key ?? conversation.id }
    private var editing: Message? { connection.editing[key] }
    private var replyTo: String? { connection.replying[key]?.messageId ?? chain?.newest }

    private func stopEditing() { (connection.editing[key], draft) = (nil, connection.privateDrafts[key] ?? "") }

    private var trimmed: String { draft.trimmingCharacters(in: .whitespacesAndNewlines) }

    private func send() {
        guard connection.dmFiles[conversation.id] == nil else { return }
        if let editing {
            guard !trimmed.isEmpty else { return shell.show(tr("Write something first"), tr("To remove the message, hold it and pick Delete.")) }
            connection.edit(editing, trimmed)
            return stopEditing()
        }
        if let request = conversation.request, let why = request.hint ?? (trimmed.utf16.count > request.max ? request.tooLong : nil) { return shell.show(why) }
        if let notice = dmNotice(connection.dmModes[conversation.id], conversation) { return shell.show(notice, tr("Your message is still in the box.")) }
        shell.whenTermsAgreed(post)
    }

    private func post() {
        if !staged.isEmpty {
            (problem, uploading) = (nil, true)
            return connection.sendFiles(trimmed, staged.map(\.file), to: conversation, replyTo: replyTo)
        }
        if conversation.kind == "group" { connection.sendGroup(trimmed, to: conversation.id, replyTo: replyTo) } else { connection.sendDm(trimmed, to: conversation.id, replyTo: replyTo) }
        connection.privateDrafts[key] = nil
        (draft, connection.replying[key]) = ("", nil)
    }
}
