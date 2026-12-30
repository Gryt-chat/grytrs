import Gryt
import PhotosUI
import SwiftUI

enum YouPage: Hashable {
    case card, owl, privacy, identity, devices, linkThis, linkOther, theme, themeEditor, notifications, micTest, authServer, feedback, bug
}

struct YouScreen: View {
    @Environment(Shell.self) var shell
    @State private var signingOut = false

    var body: some View {
        @Bindable var shell = shell
        NavigationStack(path: $shell.youPath) {
            ScrollView { ScrollViewReader { reader in
                LazyVStack(alignment: .leading, spacing: 20) {
                    CardHeader().tourTarget("profile-card").id("top")
                    YouGroup("Your card") {
                        YouRow(.identificationCardFill, "Edit my card", detail: "Colours, pattern, banner and bio") { shell.youPath.append(.card) }
                        YouRow(.eyesFill, "Design your owl", detail: "Its colours, its expression, and what it is wearing") { shell.youPath.append(.owl) }
                    }
                    YouGroup("Account & security") {
                        YouRow(.userCircleFill, "Gryt account", detail: shell.account.map { $0.email ?? "Signed in" } ?? "Not signed in") {
                            if shell.account == nil { shell.signIn() } else { signingOut = true }
                        }
                        .tourTarget("account-row")
                        YouRow(.fingerprintFill, "Your identity") { shell.youPath.append(.identity) }
                        YouRow(.devicesFill, "Your devices") { shell.youPath.append(.devices) }
                        YouRow(.qrCodeFill, "Link a device") { shell.youPath.append(.linkOther) }
                        YouRow(.qrCodeFill, "Link this device") { shell.youPath.append(.linkThis) }
                    }
                    YouGroup("Privacy") {
                        YouRow(.shieldCheckFill, "Who can reach me", detail: ContactChoice.label(.messages, shell.contact.messages)) { shell.youPath.append(.privacy) }
                        Rectangle().fill(Theme.border).frame(height: 1)
                        LinkPicturesRow()
                    }
                    YouGroup("Messages") {
                        ForEach(MessageStyle.layouts, id: \.value) { option in
                            ChoiceRow(label: option.label, hint: option.hint, chosen: shell.messageLayout == option.value, preview: AnyView(MessageStylePreview(layout: option.value, side: shell.ownSide))) { shell.messageLayout = option.value }
                        }
                    }
                    YouGroup("Your messages") {
                        ForEach(MessageStyle.sides, id: \.value) { option in
                            ChoiceRow(label: option.label, hint: option.hint, chosen: shell.ownSide == option.value, preview: AnyView(MessageStylePreview(layout: shell.messageLayout, side: option.value))) { shell.ownSide = option.value }
                        }
                    }
                    YouGroup("Notifications") {
                        YouRow(.bellSimpleFill, "Notifications") { shell.youPath.append(.notifications) }
                        SwitchRow(label: "Play sounds", detail: "A message arriving, and somebody joining or leaving a call. Silent when the phone is.", on: shell.playSounds) { shell.playSounds = $0 }
                    }
                    YouGroup("Voice & video") {
                        SwitchRow(label: "Push to talk", detail: "In a call, the mute button becomes one you hold down to talk. Let go and nobody hears you.", on: shell.pushToTalk) { shell.pushToTalk = $0 }
                        YouRow(.microphoneFill, "Microphone test", detail: "Check the phone hears you, without joining a call") { shell.youPath.append(.micTest) }
                    }
                    YouGroup("Appearance") {
                        ForEach(Appearance.options, id: \.value) { option in
                            ChoiceRow(label: option.label, hint: option.hint, chosen: shell.appearance == option.value) { shell.appearance = option.value }
                        }
                    }
                    LanguageChoice()
                    YouGroup("Emoji style") {
                        ForEach(EmojiChoice.all, id: \.on) { option in
                            ChoiceRow(label: option.label, hint: option.hint, chosen: GrytEmoji.shared.on == option.on, preview: AnyView(EmojiChoicePreview(gryt: option.on))) { GrytEmoji.shared.on = option.on }
                        }
                        Text(GrytEmoji.credit).font(Theme.font(12)).foregroundStyle(Theme.muted).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 16).padding(.top, 4).padding(.bottom, 12)
                    }
                    YouGroup("Theme") {
                        YouRow(.paletteFill, "Theme", detail: shell.themeName) { shell.youPath.append(.theme) }
                        SwitchRow(label: "Show conversation themes", detail: "Turn it off to see every conversation in your own colours.", on: shell.showDmThemes) { shell.showDmThemes = $0 }
                    }
                    YouGroup("Advanced") {
                        YouRow(.shieldCheckFill, "Auth server", detail: shell.authIssuer.isEmpty ? "Gryt" : shell.authIssuer) { shell.youPath.append(.authServer) }
                    }
                    YouGroup("Help") {
                        YouRow(.chatTeardropDotsFill, tr("Give feedback")) { shell.youPath.append(.feedback) }
                        YouRow(.bugFill, tr("Report a bug")) { shell.youPath.append(.bug) }
                    }
                    YouGroup("About") {
                        YouRow(.compassFill, "Show the tour again") { shell.showTour() }
                        BuildRow()
                        LinkRow(icon: .globeFill, label: "Gryt.chat", hint: "The site", url: "https://gryt.chat")
                        LinkRow(icon: .bookOpenFill, label: "Documentation", hint: "docs.gryt.chat", url: "https://docs.gryt.chat")
                        LinkRow(icon: .fileTextFill, label: "Terms of use", hint: "gryt.chat/terms", url: "https://gryt.chat/terms")
                        LinkRow(icon: .lockFill, label: "Privacy policy", hint: "gryt.chat/privacy", url: "https://gryt.chat/privacy")
                    }
                    Text("© 2022–2026 Sivert Gullberg Hansen · PolyForm Noncommercial 1.0.0")
                        .font(Theme.font(12)).foregroundStyle(Theme.muted).frame(maxWidth: .infinity)
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
                .onChange(of: shell.touring) { if shell.touring == .first { reader.scrollTo("top", anchor: .top) } }
            } }
            .background(Theme.bg.ignoresSafeArea())
            .toolbar(.hidden, for: .navigationBar)
            .alert("Sign out of your Gryt account?", isPresented: $signingOut) {
                Button("Sign out", role: .destructive) { shell.signOut() }
            } message: {
                Text("Servers that need an account will stop letting you in on this phone.")
            }
            .navigationDestination(for: YouPage.self) { page in
                switch page {
                case .card: profilePage("card")
                case .owl: profilePage("owl")
                case .privacy: PrivacyScreen()
                case .identity: IdentityScreen()
                case .devices: DevicesScreen()
                case .linkThis: LinkScreen(role: .newDevice)
                case .linkOther: LinkScreen(role: .approver)
                case .theme: ThemeScreen()
                case .themeEditor: ThemeEditorScreen()
                case .notifications: NotificationsScreen()
                case .micTest: MicTestScreen()
                case .authServer: AuthServerScreen()
                case .feedback: FeedbackScreen(kind: "feedback")
                case .bug: FeedbackScreen(kind: "bug")
                }
            }
        }
    }
}

private extension YouScreen {
    @ViewBuilder func profilePage(_ value: String) -> some View {
        if let connection = shell.connection { SettingsFormScreen(connection: connection, value: value) } else {
            VStack(spacing: 0) {
                YouHeader(title: value == "card" ? "Edit my card" : "Design your owl")
                Text("Join a server first. Your card lives on the servers you’re on.").font(Theme.font(15)).foregroundStyle(Theme.muted).multilineTextAlignment(.center).padding(32)
                Spacer()
            }
            .background(Theme.bg.ignoresSafeArea()).toolbar(.hidden, for: .navigationBar)
        }
    }
}

private struct CardHeader: View {
    @Environment(Shell.self) private var shell
    @State private var draft = ""
    @State private var picked: PhotosPickerItem?
    @FocusState private var editing: Bool

    var body: some View {
        VStack(spacing: 12) {
            if let connection = shell.connection {
                PhotosPicker(selection: $picked, matching: .images, preferredItemEncoding: .compatible) {
                    Avatar(size: 96, image: shell.owl, picture: shell.picture)
                        .overlay(alignment: .bottomTrailing) {
                            Group {
                                if connection.pictureSaving { ProgressView().tint(Theme.onAccent) } else { IconView(.pencilSimpleFill, size: 14, color: Theme.onAccent) }
                            }
                            .frame(width: 30, height: 30)
                            .background(Theme.accent, in: Circle())
                            .overlay(Circle().strokeBorder(Theme.surface, lineWidth: 2))
                        }
                        .opacity(connection.pictureSaving ? 0.6 : 1)
                }
                .disabled(!connection.online || connection.pictureSaving)
                .accessibilityLabel("Change your picture")
                .onChange(of: picked) {
                    guard let item = picked else { return }
                    picked = nil
                    Task {
                        guard let data = try? await item.loadTransferable(type: Data.self) else { return shell.show("Couldn't read that picture") }
                        shell.setPicture(data)
                    }
                }
            } else {
                Avatar(size: 96, image: shell.owl)
            }
            TextField("Nickname", text: $draft)
                .font(Theme.font(22, 700)).foregroundStyle(Theme.text)
                .multilineTextAlignment(.center)
                .submitLabel(.done)
                .focused($editing)
                .onSubmit { shell.setNickname(draft) }
                .accessibilityLabel("Nickname")
            Text(servers).font(Theme.font(14)).foregroundStyle(Theme.muted)
        }
        .padding(.vertical, 24)
        .frame(maxWidth: .infinity)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
        .onChange(of: shell.shownName, initial: true) { if !editing { draft = shell.shownName ?? "" } }
        .onChange(of: editing) { if !editing { shell.setNickname(draft); draft = shell.shownName ?? draft } }
    }

    private var servers: String {
        shell.server.map { "on \($0.name)" } ?? "On this device"
    }
}

struct YouGroup<Content: View>: View {
    let title: String
    @ViewBuilder let content: Content

    init(_ title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title.uppercased()).font(Theme.font(13, 600)).tracking(0.6).foregroundStyle(Theme.muted).padding(.horizontal, 4)
            VStack(spacing: 0) { content }
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
                .clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg))
        }
    }
}

struct YouRow: View {
    let icon: Icon?
    let label: String
    var detail: String?
    let action: () -> Void

    init(_ icon: Icon?, _ label: String, detail: String? = nil, action: @escaping () -> Void) {
        (self.icon, self.label, self.detail, self.action) = (icon, label, detail, action)
    }

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                if let icon { IconView(icon, size: 22) }
                VStack(alignment: .leading, spacing: 2) {
                    Text(label).font(Theme.font(16, 500)).foregroundStyle(Theme.text)
                    if let detail { Text(detail).font(Theme.font(13)).foregroundStyle(Theme.muted) }
                }
                Spacer(minLength: 0)
                IconView(.caretRightBold, size: 14, color: Theme.muted)
            }
            .padding(.horizontal, 16).padding(.vertical, 14)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityLabel(label)
        .accessibilityValue(detail ?? "")
    }
}

private struct LinkRow: View {
    @Environment(\.openURL) private var openURL
    let icon: Icon
    let label: String
    let hint: String
    let url: String

    var body: some View {
        YouRow(icon, label, detail: hint) { openURL(URL(string: url)!) }
    }
}

// One language and there's nothing to choose.
private struct LanguageChoice: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        if Lang.languages.count > 1 {
            YouGroup(tr("Language")) {
                ForEach([Language(code: "system", name: tr("System"))] + Lang.languages, id: \.code) { option in
                    ChoiceRow(label: option.name, hint: nil, chosen: shell.language == option.code) { shell.language = option.code }
                }
            }
        }
    }
}

enum Appearance {
    static let options = [
        (value: "system", label: "System", hint: "Follows the phone, and changes with it."),
        (value: "light", label: "Light", hint: "Always light, even when the phone is dark."),
        (value: "dark", label: "Dark", hint: "Always dark, even when the phone is light."),
    ]
}

private struct BuildRow: View {
    @State private var copied = false

    private var details: String {
        let info = Bundle.main.infoDictionary
        let version = info?["CFBundleShortVersionString"] as? String ?? "unknown"
        let build = info?["CFBundleVersion"] as? String
        return "Gryt \(build.map { "\(version) (\($0))" } ?? version) · iOS \(UIDevice.current.systemVersion)"
    }

    var body: some View {
        Button {
            UIPasteboard.general.string = details
            copied = true
        } label: {
            HStack(spacing: 12) {
                IconView(copied ? .checkBold : .copy, size: 22, color: copied ? Theme.success : Theme.text)
                VStack(alignment: .leading, spacing: 2) {
                    Text(copied ? "Copied" : "Version").font(Theme.font(16, 500)).foregroundStyle(Theme.text)
                    Text(details).font(Theme.font(13)).foregroundStyle(Theme.muted)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 16).padding(.vertical, 14)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityLabel("Copy build details: \(details)")
    }
}

struct YouHeader: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    var back: (() -> Void)?
    var trailing: (label: String, act: () -> Void)?
    var menu: [(label: String, act: () -> Void)] = []

    var body: some View {
        HStack(spacing: 8) {
            Button { if let back { back() } else { dismiss() } } label: {
                IconView(.caretLeftBold, size: 20)
                    .frame(width: 40, height: 40).glass(in: Circle())
            }
            .buttonStyle(PressScale())
            .accessibilityLabel("Back")
            Text(title).font(Theme.font(18, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
            Spacer()
            if let trailing { GrytButton(title: trailing.label, size: .small, action: trailing.act) }
            if !menu.isEmpty {
                Menu { ForEach(menu, id: \.label) { Button($0.label, action: $0.act) } } label: { IconView(.dotsThreeVerticalBold, size: 20).frame(width: 40, height: 40) }
                    .accessibilityLabel("More")
            }
        }
        .padding(.horizontal, 8).padding(.vertical, 8)
        .background(Theme.surface)
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
    }
}

enum ContactChoice: CaseIterable {
    case messages, calls

    var title: String { self == .messages ? "Who can send me messages" : "Who can call me" }

    var choices: [(value: String, label: String, hint: String)] {
        let friends = "People you've added on that server. Until you add one, anybody you've written to counts."
        return self == .messages
            ? [("everyone", "Anyone on the server", "Anybody who shares the server with you."), ("friends", "Friends", friends), ("nobody", "Nobody", "Conversations you already have stop taking messages too, and nobody can send you a friend request.")]
            : [("everyone", "Anyone who can message me", "Whoever your message setting lets through."), ("friends", "Friends", friends), ("nobody", "Nobody", "Nothing rings.")]
    }

    static func label(_ kind: ContactChoice, _ value: String) -> String {
        kind.choices.first { $0.value == value }?.label ?? value
    }
}

private struct PrivacyScreen: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        VStack(spacing: 0) {
            YouHeader(title: "Privacy")
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    ForEach(ContactChoice.allCases, id: \.self) { kind in
                        YouGroup(kind.title) {
                            ForEach(kind.choices, id: \.value) { choice in
                                ChoiceRow(label: choice.label, hint: choice.hint, chosen: current(kind) == choice.value) { pick(kind, choice.value) }
                            }
                        }
                    }
                    Text("Every server you're on gets these.").font(Theme.font(13)).foregroundStyle(Theme.muted).padding(.horizontal, 4)
                    BlockedPeople()
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
    }

    private func current(_ kind: ContactChoice) -> String {
        kind == .messages ? shell.contact.messages : shell.contact.sentCalls
    }

    private func pick(_ kind: ContactChoice, _ value: String) {
        if kind == .messages { return shell.contact.messages = value }
        if shell.contact.messages == "nobody", value != "nobody" {
            return shell.show("Nobody can message you, so nobody can call", "A call rings inside a conversation. Let somebody message you first.")
        }
        shell.contact.calls = value
    }
}

struct ChoiceRow: View {
    let label: String
    let hint: String?
    let chosen: Bool
    var preview: AnyView?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(alignment: preview == nil ? .top : .center, spacing: 12) {
                if let preview { preview }
                VStack(alignment: .leading, spacing: 2) {
                    Text(label).font(Theme.font(16, 500)).foregroundStyle(Theme.text)
                    if let hint { Text(hint).font(Theme.font(13)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true) }
                }
                Spacer(minLength: 0)
                Circle().strokeBorder(chosen ? Theme.accent : Theme.border, lineWidth: chosen ? 7 : 2).frame(width: 22, height: 22)
            }
            .padding(.horizontal, 16).padding(.vertical, 12)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .accessibilityLabel(label)
        .accessibilityHint(hint ?? "")
        .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
    }
}

private enum EmojiChoice {
    static let all = [
        (on: true, label: "Gryt", hint: "The same on every computer and phone."),
        (on: false, label: "System", hint: "The ones that come with your phone."),
    ]
}

private struct EmojiChoicePreview: View {
    let gryt: Bool

    var body: some View {
        HStack(spacing: 4) {
            ForEach(["😂", "🔥"], id: \.self) { emoji in
                if gryt, let one = emoji.first { GrytEmojiView(emoji: one, side: 28) } else { Text(verbatim: emoji).font(.system(size: 24)) }
            }
        }
        .frame(width: 62).accessibilityHidden(true)
    }
}
