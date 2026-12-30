import AuthenticationServices
import Gryt
import SwiftUI
import UserNotifications

extension UserDefaults {
    // The settings of the account in use, set on the main thread. The first one's are where the app always kept them.
    nonisolated(unsafe) static var account = UserDefaults.standard

    static func of(_ id: String) -> UserDefaults { id == AccountList.first ? .standard : UserDefaults(suiteName: "account.\(id)") ?? .standard }

    static func forget(_ id: String) {
        guard id == AccountList.first else { return UserDefaults.standard.removePersistentDomain(forName: "account.\(id)") }
        if let app = Bundle.main.bundleIdentifier { UserDefaults.standard.removePersistentDomain(forName: app) }
    }
}

// Which account is in use. Switching closes all of the app's Shell and makes a new one, since an iPhone app can't start itself again.
@MainActor @Observable
final class Accounts {
    private(set) var shell: Shell?
    private(set) var list: AccountList?
    private(set) var switching: String?
    @ObservationIgnored private var signIn: SignIn?
    // They belong to the phone, or say what this person has seen, so a new account starts with them.
    private static let copied = ["appearance", "language", "messageLayout", "ownSide", "sounds", "pushToTalk", "theme", "dmThemes", "emojiStyle", "welcome", "onboardingTour", "authIssuer", "authIdentity"]

    private struct SignIn {
        let id: String
        let session: GrytSession
        var web: ASWebAuthenticationSession?
    }

    private struct SignedIn {
        let ok: Bool
        let needsApproval: Bool
        let error: String?
    }

    init() { open() }

    private func open(saying text: String? = nil) {
        let started = Result { try AccountList.ask("start") }
        list = try? started.get()
        let id = list?.active ?? AccountList.first
        DeviceStorage.use(id)
        UserDefaults.account = .of(id)
        GrytEmoji.shared.on = UserDefaults.account.string(forKey: "gryt.emojiStyle") != "system"
        let next = Shell()
        next.accounts = self
        (shell, switching) = (next, nil)
        next.start(list?.then)
        if let text { next.show(text) }
        if case let .failure(error) = started { next.show(error.localizedDescription) }
        tidy()
    }

    // Removed accounts, and any the relay still delivers for since the switch was made offline.
    private func tidy() {
        guard let list else { return }
        Task {
            for id in list.removing + list.accounts.map(\.id) where id != list.active {
                let storage = DeviceStorage.of(id)
                _ = await Self.once(storage, .pushLeave(relay: ProcessInfo.processInfo.environment["GRYT_DEV_PUSH_RELAY"])) { $0 == .pushLeft ? true : nil }
                guard list.removing.contains(id) else { continue }
                do {
                    try storage.erase()
                    UserDefaults.forget(id)
                    if id == AccountList.first {
                        try OldApp.forget()
                        UserDefaults.standard.set(true, forKey: "gryt.oldAppTaken")
                    }
                    self.list = try AccountList.ask("removed", id: id)
                } catch {
                    NSLog("An account couldn't be removed: \(error)")
                }
            }
        }
    }

    private static func once<T>(_ storage: DeviceStorage, _ command: Command, _ answer: (Event) -> T?) async -> T? {
        guard let session = try? GrytSession(storage: storage), (try? session.send(command)) != nil else { return nil }
        let limit = Task {
            try? await Task.sleep(for: .seconds(10))
            session.stop()
        }
        defer { limit.cancel(); session.stop() }
        for await event in session.events { if let found = answer(event) { return found } }
        return nil
    }

    func note(_ name: String, _ mail: String?) {
        if let noted = try? AccountList.ask("note", name: name, mail: mail) { list = noted }
    }

    func use(_ entry: AccountList.Entry, then: String? = nil) {
        if entry.inUse { return shell?.start(then) ?? () }
        change(to: entry.name) { try AccountList.ask("use", id: entry.id, then: then) }
    }

    private func change(to name: String, saying text: String? = nil, _ edit: @escaping () throws -> Void) {
        guard let old = shell else { return }
        if old.linkFinishing { return old.showLinking() }
        cancel()
        (shell, switching) = (nil, name)
        Task {
            await old.close()
            UNUserNotificationCenter.current().removeAllDeliveredNotifications()
            try? FileManager.default.removeItem(at: FileManager.default.temporaryDirectory.appendingPathComponent("sealed"))
            do {
                try edit()
                open(saying: text)
            } catch {
                open(saying: error.localizedDescription)
            }
        }
    }

    func remove(_ entry: AccountList.Entry) {
        let edit = { [self] in list = try AccountList.ask("remove", id: entry.id) }
        if entry.inUse, let next = list?.accounts.first(where: { !$0.inUse }) { return change(to: next.name, edit) }
        do {
            try edit()
            tidy()
        } catch {
            shell?.show(error.localizedDescription)
        }
    }

    func signOut(_ entry: AccountList.Entry) {
        if entry.inUse { return shell?.signOut() ?? () }
        Task {
            _ = await Self.once(.of(entry.id), .accountSignOut) { if case .account = $0 { true } else { nil } }
            list = try? AccountList.ask("signed_out", id: entry.id)
        }
    }

    private func make() throws -> String {
        guard let id = AccountList.newId() else { throw GrytError.badConfig }
        let settings = UserDefaults.of(id)
        for key in Self.copied.map({ "gryt.\($0)" }) { settings.set(UserDefaults.account.object(forKey: key), forKey: key) }
        try DeviceStorage.of(id).copyThemes(from: .app)
        return id
    }

    private func add(_ id: String, signedOut: Bool = false, saying text: String? = nil) {
        change(to: tr("your new account"), saying: text) {
            try AccountList.ask("add", id: id, signedOut: signedOut)
            try AccountList.ask("use", id: id)
        }
    }

    func addGuest() {
        do { add(try make()) } catch { shell?.show(trf("Couldn't make the account: {why}", ["why": error.localizedDescription])) }
    }

    // The new account signs in on its own storage and is only listed once that worked, so a sign-in you leave adds nothing.
    func addSignedIn(register: Bool) {
        guard let shell else { return }
        cancel()
        do {
            let id = try make()
            let session = try GrytSession(storage: .of(id))
            signIn = SignIn(id: id, session: session)
            try session.send(shell.signInCommand(register: register, adding: DeviceStorage.accounts.path(percentEncoded: false)))
            Task {
                for await event in session.events {
                    switch event {
                    case let .accountSignIn(url): browse(url)
                    case let .account(ok, _, error, needsApproval): added(id, SignedIn(ok: ok, needsApproval: needsApproval, error: error))
                    default: break
                    }
                }
            }
        } catch {
            shell.show(trf("Couldn't make the account: {why}", ["why": error.localizedDescription]))
        }
    }

    private func browse(_ url: URL) {
        let web = ASWebAuthenticationSession(url: url, callbackURLScheme: "gryt") { [weak self] callback, _ in
            Task { @MainActor in
                guard let callback else { self?.cancel(); return }
                try? self?.signIn?.session.send(.accountCallback(url: callback.absoluteString))
            }
        }
        web.presentationContextProvider = SignInAnchor.shared
        signIn?.web = web
        web.start()
    }

    private func added(_ id: String, _ answer: SignedIn) {
        guard signIn?.id == id else { return }
        if answer.ok || answer.needsApproval {
            signIn?.session.stop()
            signIn = nil
            return add(id, signedOut: !answer.ok, saying: answer.error)
        }
        cancel()
        if let error = answer.error { shell?.show(error) }
    }

    private func cancel() {
        guard let left = signIn else { return }
        signIn = nil
        left.web?.cancel()
        left.session.stop()
        Task {
            await GrytSession.settled()
            try? DeviceStorage.of(left.id).erase()
            UserDefaults.forget(left.id)
        }
    }
}

extension Shell {
    // What the account was picked for, once it's the one in use.
    func start(_ then: String?) {
        switch then {
        case "words": (tab, youPath) = (.you, [.identity])
        case "sign-in":
            tab = .you
            signIn()
        default: break
        }
        if then == "words" { revealWords() }
    }
}

struct Switching: View {
    let name: String

    var body: some View {
        VStack(spacing: 16) {
            ProgressView()
            Text(trf("Switching to {name}…", ["name": name])).font(Theme.font(16)).foregroundStyle(Theme.text)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.bg.ignoresSafeArea())
    }
}

struct AccountsScreen: View {
    @Environment(Shell.self) private var shell
    @Environment(Accounts.self) private var accounts
    @State private var leavingCall: Leaving?
    @State private var removing: AccountList.Entry?
    @State private var adding = false

    private struct Leaving {
        let label: String
        let go: () -> Void
    }

    var body: some View {
        VStack(spacing: 0) {
            YouHeader(title: tr("Switch account"))
            ScrollView {
                VStack(spacing: 16) {
                    YouGroup(tr("On this phone")) {
                        ForEach(accounts.list?.accounts ?? []) { AccountRow(entry: $0, pick: pick, remove: { removing = $0 }) }
                    }
                    GrytButton(title: tr("Add account"), tone: .neutral, wide: true, icon: .plusBold) { ask(tr("Continue")) { adding = true } }
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .alert(tr("Leave the call?"), isPresented: Binding { leavingCall != nil } set: { if !$0 { leavingCall = nil } }, presenting: leavingCall) { leaving in
            Button(tr("Stay"), role: .cancel) {}
            Button(leaving.label, action: leaving.go)
        } message: { _ in
            Text(tr("You leave the call when you switch to another account."))
        }
        .alert(trf("Remove {name}?", ["name": removing?.name ?? ""]), isPresented: Binding { removing != nil } set: { if !$0 { removing = nil } }, presenting: removing) { entry in
            Button(tr("Cancel"), role: .cancel) {}
            Button(tr("Show the words")) { pick(entry, "words") }
            Button(tr("Remove"), role: .destructive) { accounts.remove(entry) }
        } message: { entry in
            Text(entry.beforeRemoving)
        }
        .confirmationDialog(tr("Add account"), isPresented: $adding, titleVisibility: .visible) {
            Button(tr("Sign in")) { accounts.addSignedIn(register: false) }
            Button(tr("Create account")) { accounts.addSignedIn(register: true) }
            Button(tr("Use without an account")) { accounts.addGuest() }
            Button(tr("Cancel"), role: .cancel) {}
        }
    }

    private func pick(_ entry: AccountList.Entry, _ then: String?) {
        if entry.inUse { return accounts.use(entry, then: then) }
        ask(tr("Leave and switch")) { accounts.use(entry, then: then) }
    }

    private func ask(_ label: String, _ go: @escaping () -> Void) {
        if shell.inCall == nil { go() } else { leavingCall = Leaving(label: label, go: go) }
    }
}

private struct AccountRow: View {
    @Environment(Shell.self) private var shell
    @Environment(Accounts.self) private var accounts
    let entry: AccountList.Entry
    let pick: (AccountList.Entry, String?) -> Void
    let remove: (AccountList.Entry) -> Void
    @State private var face: UIImage?

    var body: some View {
        HStack(spacing: 0) {
            Button { pick(entry, entry.signedOut ? "sign-in" : nil) } label: {
                HStack(spacing: 12) {
                    if entry.inUse { Avatar(size: 40, image: shell.owl, picture: shell.picture) } else { Avatar(size: 40, image: face, picture: face == nil ? owl : nil) }
                    VStack(alignment: .leading, spacing: 2) {
                        Text(entry.name).font(Theme.font(16, 500)).foregroundStyle(Theme.text)
                        Text(tr(entry.line)).font(Theme.font(13)).foregroundStyle(Theme.muted)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 0)
                    if entry.inUse { IconView(.checkBold, size: 18, color: Theme.accent) }
                }
                .padding(.leading, 16).padding(.vertical, 12)
                .contentShape(Rectangle())
            }
            .buttonStyle(RowPress())
            .accessibilityLabel(entry.inUse ? trf("{name}, in use", ["name": entry.name]) : entry.name)
            .accessibilityValue(tr(entry.line))
            Menu {
                if entry.signedIn { Button(tr("Sign out")) { accounts.signOut(entry) } } else { Button(tr("Sign in")) { pick(entry, "sign-in") } }
                Button(tr("Remove from this phone"), role: .destructive) { remove(entry) }
            } label: {
                IconView(.dotsThreeVerticalBold, size: 20, color: Theme.muted).frame(width: 48, height: 48).contentShape(Rectangle())
            }
            .accessibilityLabel(trf("More for {name}", ["name": entry.name]))
        }
        .onAppear { face = DeviceStorage.of(entry.id).face.flatMap(UIImage.init(data:)) }
    }

    private var owl: URL? { entry.name.addingPercentEncoding(withAllowedCharacters: .alphanumerics).flatMap { URL(string: "gryt-owl:/\($0)") } }
}
