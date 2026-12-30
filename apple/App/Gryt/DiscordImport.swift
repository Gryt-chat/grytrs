import Gryt
import SwiftUI
import UniformTypeIdentifiers

struct DiscordImport {
    var busy = false
    var error: String?
    var dms: [DiscordDm] = []
    var picked: DiscordDm?
    var plan: (messages: Int, withFiles: Int)?
    var started = false
    var progress: DiscordProgress?
    var done: DiscordDone?
}

private func fmt(_ n: Int) -> String { n.formatted(.number.locale(Locale(identifier: Lang.code))) }

// Pick the package, pick the chat, import from here.
struct DiscordImportSheet: View {
    let connection: ServerConnection
    let conversationId: String
    let peerName: String
    @Binding var open: Bool
    @State private var picking = false
    @State private var everything = false

    var body: some View {
        let d = connection.discord
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text(tr("Import from Discord")).font(Theme.font(20, 700)).foregroundStyle(Theme.text)
                if let done = d.done {
                    finished(done, withFiles: d.plan?.withFiles ?? 0)
                } else if d.started {
                    sending(d.progress)
                } else if let dm = d.picked, let plan = d.plan {
                    confirm(dm, plan, error: d.error)
                } else if !d.dms.isEmpty {
                    pick(d.dms, busy: d.busy, error: d.error)
                } else {
                    get(busy: d.busy, error: d.error)
                }
            }
            .padding(20).padding(.top, 8)
        }
        .sheetLook([.large])
        .fileImporter(isPresented: $picking, allowedContentTypes: [.zip]) { result in
            if case let .success(url) = result { read(url) }
        }
    }

    @ViewBuilder private func get(busy: Bool, error: String?) -> some View {
        hint(trf("Bring your Discord chat with {peer} over. Gryt doesn’t log in to Discord: you ask Discord for a copy of your data, and this phone reads it.", ["peer": peerName]))
        hint(tr("1. In Discord, open Settings → Data & Privacy → Request all of my data."))
        hint(tr("2. Tick Account, Messages and Servers. Discord emails you a .zip, usually within a few days."))
        hint(tr("3. Choose the .zip here the day the email comes."))
        if let error { hint(error, danger: true) }
        GrytButton(title: busy ? tr("Reading the package…") : tr("Choose the .zip")) { if !busy { picking = true } }
    }

    @ViewBuilder private func pick(_ dms: [DiscordDm], busy: Bool, error: String?) -> some View {
        hint(trn(dms.count, "Your package has {count} DM. The one you talk most in is first. Tap the one to import.", "Your package has {count} DMs. The one you talk most in is first. Tap the one to import.", ["count": fmt(dms.count)]))
        let duplicates = Set(Dictionary(grouping: dms, by: \.name).filter { $0.value.count > 1 }.keys)
        ForEach(dms) { dm in
            Button { if !busy { connection.discordPlan(dm) } } label: {
                HStack(spacing: 12) {
                    AsyncImage(url: dm.avatarUrl.flatMap(URL.init(string:))) { phase in
                        if let image = phase.image {
                            image.resizable().scaledToFill()
                        } else {
                            Text(dm.name.prefix(1).uppercased()).font(Theme.font(15, 800)).foregroundStyle(Theme.muted)
                        }
                    }
                    .frame(width: 32, height: 32).background(Theme.surfaceHover).clipShape(Circle())
                    .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(dm.name).font(Theme.font(15, 700)).foregroundStyle(Theme.text)
                        if duplicates.contains(dm.name) { Text(dm.channelId).font(Theme.font(12)).foregroundStyle(Theme.muted) }
                        Text(trn(dm.messages, "{count} message from you", "{count} messages from you", ["count": fmt(dm.messages)]) + " · " + trn(dm.files, "{count} file", "{count} files", ["count": fmt(dm.files)])).font(Theme.font(12.5)).foregroundStyle(Theme.muted)
                    }
                    Spacer(minLength: 0)
                }
                .padding(12).background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 14)).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
        }
        if let error { hint(error, danger: true) }
    }

    @ViewBuilder private func confirm(_ dm: DiscordDm, _ plan: (messages: Int, withFiles: Int), error: String?) -> some View {
        hint(trf("Found {name} in your package: {messages} and {files}.", ["name": dm.name, "messages": trn(dm.messages, "{count} message", "{count} messages", ["count": fmt(dm.messages)]), "files": trn(dm.files, "{count} file", "{count} files", ["count": fmt(dm.files)])]))
        option(tr("Messages now, files on desktop"), trn(plan.messages - plan.withFiles, "{count} message imports here in a few minutes. The {files} with files come over when you import the same package in Gryt on your computer.", "{count} messages import here in a few minutes. The {files} with files come over when you import the same package in Gryt on your computer.", ["count": fmt(plan.messages - plan.withFiles), "files": fmt(plan.withFiles)]), on: !everything) { everything = false }
        option(tr("Everything on this phone"), trf("All {messages} and {files}. Files download to this phone first, so it needs the space. Wi-Fi is best, and Gryt has to stay open.", ["messages": trn(dm.messages, "{count} message", "{count} messages", ["count": fmt(dm.messages)]), "files": trn(dm.files, "{count} file", "{count} files", ["count": fmt(dm.files)])]), on: everything) { everything = true }
        hint(trf("Only your side is in your package. {peer} sees yours come in, tagged Discord, and can add theirs from their own package.", ["peer": peerName]))
        if let error { hint(error, danger: true) }
        HStack(spacing: 8) {
            Spacer()
            GrytButton(title: tr("Cancel"), tone: .neutral) { close() }
            GrytButton(title: tr("Start")) { connection.discordStart(conversationId, everything: everything) }
        }
    }

    @ViewBuilder private func sending(_ p: DiscordProgress?) -> some View {
        hint(tr("Keep Gryt open until it’s done."))
        if let at = p?.finishesAt { hint(trf("Finishes around {time}.", ["time": Date(timeIntervalSince1970: at / 1000).formatted(Date.FormatStyle(date: .omitted, time: .shortened, locale: Lang.locale))])) }
        if let p {
            bar(tr("Messages"), p.messages)
            if p.downloaded.total > 0 { bar(tr("Downloaded"), p.downloaded) }
            if p.sent.total > 0 { bar(tr("Sent to server"), p.sent) }
        }
        GrytButton(title: tr("Stop"), tone: .neutral) { close() }
    }

    @ViewBuilder private func finished(_ done: DiscordDone, withFiles: Int) -> some View {
        hint(trn(done.messages ?? 0, "{count} message is in.", "{count} messages are in.", ["count": fmt(done.messages ?? 0)]))
        if let n = done.tooLarge, n > 0 {
            let mb = Int((((done.leftOut ?? []).compactMap(\.size).max() ?? 0) / (1024 * 1024)).rounded(.up))
            hint(trn(n, "{count} file was too big for this server, and its message says so. Ask whoever runs it to raise the upload limit to at least {size} MB, then import the same package again.", "{count} files were too big for this server, and their messages say so. Ask whoever runs it to raise the upload limit to at least {size} MB, then import the same package again.", ["count": fmt(n), "size": fmt(mb)]))
        }
        ForEach(Array((done.leftOut ?? []).enumerated()), id: \.offset) { Text($1.name).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1) }
        if let n = done.missing, n > 0 { hint(trn(n, "{count} file couldn’t be downloaded, and its message says so. A newer package from Discord gets it: import it the same way.", "{count} files couldn’t be downloaded, and their messages say so. A newer package from Discord gets them: import it the same way.", ["count": fmt(n)])) }
        if !everything, withFiles > 0 { hint(trn(withFiles, "The {count} message with files is left for your computer. Open Gryt there, go to this chat, and import the same package.", "The {count} messages with files are left for your computer. Open Gryt there, go to this chat, and import the same package.", ["count": fmt(withFiles)])) }
        GrytButton(title: tr("Done")) { close() }
    }

    private func hint(_ text: String, danger: Bool = false) -> some View {
        Text(text).font(Theme.font(14)).lineSpacing(4).foregroundStyle(danger ? Theme.danger : Theme.muted).fixedSize(horizontal: false, vertical: true)
    }

    private func bar(_ label: String, _ c: DiscordProgress.Count) -> some View {
        VStack(spacing: 6) {
            HStack {
                Text(label)
                Spacer()
                Text(trf("{number} of {total}", ["number": fmt(c.done), "total": fmt(c.total)]))
            }
            .font(Theme.font(13)).foregroundStyle(Theme.muted)
            GeometryReader { g in
                Capsule().fill(Theme.surfaceRaised)
                    .overlay(alignment: .leading) { Capsule().fill(Theme.accent).frame(width: g.size.width * (c.total > 0 ? Double(c.done) / Double(c.total) : 1)) }
            }
            .frame(height: 6)
        }
        .accessibilityElement(children: .combine)
    }

    private func option(_ title: String, _ sub: String, on: Bool, pick: @escaping () -> Void) -> some View {
        Button(action: pick) {
            HStack(alignment: .top, spacing: 12) {
                Circle().strokeBorder(on ? Theme.accent : Theme.border, lineWidth: on ? 6 : 2).frame(width: 20, height: 20)
                VStack(alignment: .leading, spacing: 4) {
                    Text(title).font(Theme.font(15.5, 700)).foregroundStyle(Theme.text)
                    hint(sub)
                }
                Spacer(minLength: 0)
            }
            .padding(14)
            .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 16))
            .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(on ? Theme.accent : .clear, lineWidth: 1.5))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func close() {
        open = false
        connection.discordStop()
    }

    private func read(_ url: URL) {
        connection.discord = DiscordImport(busy: true)
        let dest = FileManager.default.temporaryDirectory.appendingPathComponent("discord-package.zip")
        Task {
            let copied = await Task.detached { Self.copy(url, to: dest) }.value
            if copied { connection.discordOpen(dest.path) } else { connection.discord = DiscordImport(error: tr("That file couldn’t be read.")) }
        }
    }

    private nonisolated static func copy(_ url: URL, to dest: URL) -> Bool {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        try? FileManager.default.removeItem(at: dest)
        return (try? FileManager.default.copyItem(at: url, to: dest)) != nil
    }
}
