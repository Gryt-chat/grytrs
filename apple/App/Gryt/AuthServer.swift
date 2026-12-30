import Gryt
import SwiftUI

enum AuthServer {
    static let defaultIssuer = "https://auth.gryt.chat/realms/gryt"
    static let defaultIdentity = "https://id.gryt.chat"
    static let local = (issuer: "http://localhost:18080/realms/gryt", identity: "http://localhost:18081")

    static func clean(_ url: String) -> String {
        var url = url.trimmingCharacters(in: .whitespacesAndNewlines)
        while url.hasSuffix("/") { url.removeLast() }
        return url
    }
}

// Saves when a field loses focus, and only once both halves are set or both empty. A half-set pair fails sign-in with no reason given.
struct AuthServerScreen: View {
    @Environment(Shell.self) private var shell
    @Environment(\.dismiss) private var dismiss
    @State private var issuer = ""
    @State private var identity = ""
    @State private var saved = false
    @State private var pending: [String]?
    @FocusState private var focus: Int?

    var body: some View {
        let halfSet = AuthServer.clean(issuer).isEmpty != AuthServer.clean(identity).isEmpty
        VStack(spacing: 0) {
            YouHeader(title: tr("Auth server")) {
                focus = nil
                if !commit() { dismiss() }
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    Text(tr("Where Gryt accounts on this phone come from. Leave both empty to use Gryt’s own. Changes save when you leave a field, and signing out is part of it — a session from one server means nothing to another."))
                        .font(Theme.font(15)).foregroundStyle(Theme.muted).lineSpacing(4).fixedSize(horizontal: false, vertical: true)
                    field(tr("Auth server"), tr("A Keycloak realm. This is the URL that appears in a token's issuer."), AuthServer.defaultIssuer, $issuer, 0)
                    field(tr("Identity service"), tr("Signs the certificate that proves your account to a Gryt server. A separate host from the auth server, so it has to be set too."), AuthServer.defaultIdentity, $identity, 1)
                    if halfSet {
                        callout(.shieldWarningFill, Theme.warning, tr("Set both, or neither — nothing is saved until you do. A token from one server posted to the other's identity service is refused with an error that does not say why."))
                    }
                    if saved {
                        callout(.checkCircleFill, Theme.success, tr("Saved, and signed out. Sign in again from the You tab."))
                    }
                    VStack(alignment: .leading, spacing: 8) {
                        Text(tr("PRESETS")).font(Theme.font(13, 600)).foregroundStyle(Theme.muted)
                        GrytButton(title: tr("Local development"), tone: .neutral, wide: true) { apply(AuthServer.local.issuer, AuthServer.local.identity) }
                        Text(tr("Keycloak and the identity service that ops/start_dev.sh brings up. localhost is this Mac from a simulator; on a real phone, use the computer's address on your network."))
                            .font(Theme.font(13)).foregroundStyle(Theme.muted).lineSpacing(3).fixedSize(horizontal: false, vertical: true)
                        GrytButton(title: tr("Use Gryt’s own"), tone: .neutral, wide: true) { apply("", "") }
                    }
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .onAppear { (issuer, identity) = (shell.authIssuer, shell.authIdentity) }
        .onChange(of: focus) { old, _ in if old != nil { commit() } }
        .alert(tr("Change the auth server?"), isPresented: Binding(get: { pending != nil }, set: { if !$0 { pending = nil } }), presenting: pending) { next in
            Button(tr("Change and sign out"), role: .destructive) { save(next[0], next[1]) }
            Button(tr("Cancel"), role: .cancel) { (issuer, identity) = (shell.authIssuer, shell.authIdentity) }
        } message: { _ in
            Text(tr("You will be signed out of your Gryt account. Your servers and your twenty-four words stay exactly as they are."))
        }
    }

    // True when it has to ask first, so the caller stays on the screen.
    @discardableResult private func commit() -> Bool {
        let (next, nextIdentity) = (AuthServer.clean(issuer), AuthServer.clean(identity))
        guard next.isEmpty == nextIdentity.isEmpty, (next, nextIdentity) != (shell.authIssuer, shell.authIdentity) else { return false }
        if shell.account == nil { save(next, nextIdentity); return false }
        pending = [next, nextIdentity]
        return true
    }

    private func apply(_ next: String, _ nextIdentity: String) {
        focus = nil
        if (next, nextIdentity) == (shell.authIssuer, shell.authIdentity) {
            (issuer, identity) = (next, nextIdentity)
            return shell.show(next.isEmpty ? tr("Already using Gryt’s own") : tr("Already using these"))
        }
        (issuer, identity) = (next, nextIdentity)
        commit()
    }

    private func save(_ next: String, _ nextIdentity: String) {
        shell.setAuthServer(next, nextIdentity)
        (issuer, identity, saved) = (next, nextIdentity, true)
    }

    private func field(_ label: String, _ hint: String, _ placeholder: String, _ text: Binding<String>, _ tag: Int) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).font(Theme.font(16, 600)).foregroundStyle(Theme.text)
            TextField("", text: text, prompt: Text(verbatim: placeholder).foregroundStyle(Theme.muted))
                .font(Theme.font(15)).foregroundStyle(Theme.text)
                .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                .submitLabel(.done).focused($focus, equals: tag)
                .onChange(of: text.wrappedValue) { saved = false }
                .padding(.horizontal, 12).frame(minHeight: 44)
                .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                .accessibilityLabel(label)
            Text(hint).font(Theme.font(13)).foregroundStyle(Theme.muted).lineSpacing(3).fixedSize(horizontal: false, vertical: true)
        }
    }

    private func callout(_ icon: Icon, _ tone: Color, _ text: String) -> some View {
        HStack(alignment: .top, spacing: 10) {
            IconView(icon, size: 18, color: tone)
            Text(text).font(Theme.font(14)).foregroundStyle(Theme.text).lineSpacing(3).fixedSize(horizontal: false, vertical: true)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tone.opacity(0.12), in: RoundedRectangle(cornerRadius: Theme.radiusMd))
        .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(tone.opacity(0.4)))
    }
}
