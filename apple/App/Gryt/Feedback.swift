import Gryt
import SwiftUI

struct ReportResult: Equatable { let error: String? }

struct FeedbackScreen: View {
    @Environment(Shell.self) private var shell
    @Environment(\.dismiss) private var dismiss
    let kind: String
    @State private var message = ""
    @State private var sending = false
    @State private var sent = false
    @State private var showing = false
    @State private var problem: String?
    @FocusState private var typing: Bool

    var body: some View {
        let form = shell.reportForm
        VStack(spacing: 0) {
            YouHeader(title: form?.title ?? "") { dismiss() }
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let form { if sent { thanks(form) } else { fields(form) } }
                }
                .padding(16).padding(.bottom, TabBar.space + 40)
            }
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .onAppear {
            (shell.reportForm, shell.reportResult) = (nil, nil)
            try? shell.you?.send(.report(send: false, draft))
            typing = true
        }
        .onChange(of: message) { problem = nil }
        .onChange(of: shell.reportResult) {
            guard let result = shell.reportResult else { return }
            (sending, problem, sent) = (false, result.error, result.error == nil)
            shell.reportResult = nil
        }
    }

    @ViewBuilder private func thanks(_ form: ReportForm) -> some View {
        Text(form.sentTitle).font(Theme.font(20, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
        Text(form.sentBody).font(Theme.font(15)).foregroundStyle(Theme.muted)
        GrytButton(title: tr("Done"), wide: true) { dismiss() }
    }

    @ViewBuilder private func fields(_ form: ReportForm) -> some View {
        Text(form.description).font(Theme.font(15)).foregroundStyle(Theme.muted)
        TextField("", text: $message, prompt: Text(form.placeholder).foregroundStyle(Theme.muted), axis: .vertical)
            .font(Theme.font(16)).foregroundStyle(Theme.text).lineLimit(6 ... 14).focused($typing)
            .padding(14).background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
            .accessibilityLabel(form.description)
        if let problem { Text(problem).font(Theme.font(14)).foregroundStyle(Theme.dangerText) }
        GrytButton(title: sending ? tr("Sending…") : form.send, wide: true) { send(form) }
        Text(form.privacy).font(Theme.font(13)).foregroundStyle(Theme.muted)
        Button { withAnimation(.easeOut(duration: 0.2)) { showing.toggle() } } label: {
            HStack(spacing: 6) {
                Text(form.attached).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                IconView(.caretRightBold, size: 13, color: Theme.muted).rotationEffect(.degrees(showing ? 90 : 0))
            }
            .frame(minHeight: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        if showing {
            VStack(alignment: .leading, spacing: 8) {
                ForEach(form.lines, id: \.label) { line in
                    HStack(alignment: .top, spacing: 12) {
                        Text(line.label).foregroundStyle(Theme.muted).frame(width: 110, alignment: .leading)
                        Text(line.value).foregroundStyle(Theme.text).frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .font(Theme.font(13)).accessibilityElement(children: .combine)
                }
            }
        }
    }

    private func send(_ form: ReportForm) {
        guard !sending else { return }
        let text = message.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return problem = tr("Write something first.") }
        var draft = draft
        draft.message = String(text.prefix(form.max))
        (sending, problem, typing) = (true, nil, false)
        do { try shell.you?.send(.report(send: true, draft)) } catch { sending = false }
    }

    private var draft: ReportDraft {
        let info = Bundle.main.infoDictionary, screen = UIScreen.main
        #if targetEnvironment(simulator)
        let emulator = true
        #else
        let emulator = false
        #endif
        return ReportDraft(
            kind: kind, version: info?["CFBundleShortVersionString"] as? String, build: info?["CFBundleVersion"] as? String, osVersion: UIDevice.current.systemVersion, emulator: emulator,
            width: Int(screen.bounds.width), height: Int(screen.bounds.height), scale: screen.scale, locale: Locale.current.identifier(.bcp47), timezone: TimeZone.current.identifier,
            connected: shell.connection.map { $0.online }, voice: shell.connections.values.contains { $0.call != nil }, url: ProcessInfo.processInfo.environment["GRYT_DEV_REPORTS"]
        )
    }
}
