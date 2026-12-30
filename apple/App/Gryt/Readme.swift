import Gryt
import PhotosUI
import SwiftUI

struct ReadmeEdit: Identifiable {
    let id = UUID()
    let pageId: String?
    var title = ""
    var text = ""
    // As it came from the server. Nil until it has.
    var came: [String]?
    var others: [String] = []
    var saving = false
    var rules = false
    var mayChangeKind = false
    // A file that came up, to be written in where the caret is.
    var mark: String?
    var uploading = 0

    mutating func fill(_ title: String, _ text: String) { (self.title, self.text, came) = (title, text, [title, text]) }
}

extension ServerConnection {
    func editPage(_ id: String?) {
        readmeEdit = ReadmeEdit(pageId: id)
        ask(.readmeEdit(pageId: id))
    }

    func readmeNews(_ news: ReadmeNews) {
        if let message = news.message { onChatError(message) }
        switch news.type {
        case "readme_editor":
            readmeEdit?.fill(news.title ?? "", news.text ?? "")
            readmeEdit?.others = news.others ?? []
            readmeEdit?.rules = news.rules ?? false
            readmeEdit?.mayChangeKind = news.mayChangeKind ?? false
        case "readme_mark":
            readmeEdit?.uploading -= 1
            readmeEdit?.mark = news.text
        case "readme_others": readmeEdit?.others = news.names ?? []
        case "readme_refused":
            guard readmeEdit?.came != nil else { return readmeEdit = nil }
            readmeEdit?.saving = false
            if let title = news.title, let text = news.text { readmeEdit?.fill(title, text) }
        case "readme_saved": (readmeEdit, readmePage) = (nil, news.pageId)
        case "readme_closed": readmeEdit = nil
        default: break
        }
    }
}

// Pages to read instead of a timeline, as the desktop's readme.rs draws them.
struct ReadmeScreen: View {
    let server: JoinedServer
    let connection: ServerConnection
    let channel: Channel
    @State private var picked: String?

    var body: some View {
        let book = connection.readme.flatMap { $0.conversationId == channel.id ? $0 : nil }
        let page = book?.pages.first { $0.id == picked } ?? (book?.front == true ? nil : book?.pages.first)
        let over = book?.front == true && page != nil
        ZStack {
            VStack(spacing: 0) {
                ChannelHeader(server: server, channel: channel, readme: book.map { tools($0, over ? nil : page) })
                ConnectionNotice(connection: connection)
                if let book {
                    if book.pages.isEmpty { empty(book) } else if let page, !over { content(page) } else { ReadmeFront(book: book, channel: channel) { picked = $0 } }
                } else {
                    ProgressView().tint(Theme.muted).frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .background(Theme.bg.ignoresSafeArea())
            if let book, let page, over {
                VStack(spacing: 0) {
                    header(book, page)
                    ConnectionNotice(connection: connection)
                    content(page)
                }
                .background(Theme.bg.ignoresSafeArea())
                .swipeBack(anywhere: true) { picked = nil }
                .transition(.page)
            }
        }
        .animation(.easeOut(duration: 0.25), value: over)
        .fullScreenCover(item: Binding { connection.readmeEdit } set: { if $0 == nil { connection.readmeEdit = nil } }) { _ in
            ReadmeEditor(connection: connection, conversationId: channel.id)
        }
        .onChange(of: connection.readmePage, initial: true) { _, id in
            guard let id else { return }
            (picked, connection.readmePage) = (id, nil)
        }
        .onDisappear {
            if connection.readmeEdit != nil { connection.ask(.readmeCancel) }
            connection.readmeEdit = nil
        }
    }

    private func content(_ page: ReadmeView.Page) -> some View {
        ReadmePage(connection: connection, page: page) { picked = $0 }.id(page.id)
    }

    private func tools(_ book: ReadmeView, _ page: ReadmeView.Page?) -> ReadmeTools {
        ReadmeTools(connection: connection, book: book, page: page) { picked = $0 }
    }

    private func header(_ book: ReadmeView, _ page: ReadmeView.Page) -> some View {
        HStack(spacing: 8) {
            Button { picked = nil } label: { IconView(.caretLeftBold, size: 20).frame(width: 40, height: 40).glass(in: Circle()) }
                .buttonStyle(PressScale())
                .accessibilityLabel(trf("Back to #{channel}", ["channel": channel.name]))
            HStack(spacing: 10) {
                IconView(page.rules ? .listChecksFill : .fileTextFill, size: 16, color: Theme.muted)
                    .frame(width: 32, height: 32).background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: 10))
                VStack(alignment: .leading, spacing: 0) {
                    Text.emoji(page.title, size: 17, server: connection).font(Theme.font(17, 700)).foregroundStyle(Theme.text).lineLimit(1)
                    Text(verbatim: page.unpublished && book.mayEdit ? tr("Unpublished changes") : "#\(channel.name)").font(Theme.font(12)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                Spacer(minLength: 0)
            }
            .accessibilityElement(children: .combine)
            tools(book, page)
        }
        .padding(.top, 4).padding(.bottom, 8).padding(.leading, 8).padding(.trailing, 16)
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
    }

    private func empty(_ book: ReadmeView) -> some View {
        VStack(spacing: 16) {
            IconView(.fileTextFill, size: 40, color: Theme.muted)
            Text(tr("There are no pages here yet.")).font(Theme.font(16)).foregroundStyle(Theme.muted)
            if book.mayEdit { GrytButton(title: tr("Write the first page"), icon: .plusBold) { connection.editPage(nil) } }
        }
        .padding(.top, 96).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }
}

// Edit, and what the desktop has in its page settings and its list of pages.
struct ReadmeTools: View {
    let connection: ServerConnection
    let book: ReadmeView
    let page: ReadmeView.Page?
    let go: (String?) -> Void
    @State private var picking = false
    @State private var settings = false
    @State private var deleting = false
    @State private var photo: PhotosPickerItem?

    var body: some View {
        let list = book.pages.count > 1 && !book.front
        HStack(spacing: 8) {
            if book.mayEdit, let page { GrytButton(title: tr("Edit"), tone: .neutral, size: .small, icon: .pencilSimpleFill) { connection.editPage(page.id) } }
            if list || (book.mayEdit && !book.pages.isEmpty) {
                Menu {
                    if list { ForEach(book.pages.filter { $0.id != page?.id }) { p in Button(p.title) { go(p.id) } } }
                    if book.mayEdit {
                        Button(tr("New page")) { connection.editPage(nil) }
                        Button(tr("Page settings")) { settings = true }
                        if let page, let at = book.pages.firstIndex(where: { $0.id == page.id }) {
                            if at > 0 { Button(tr("Move up")) { connection.ask(.readmeMove(pageId: page.id, up: true)) } }
                            if at + 1 < book.pages.count { Button(tr("Move down")) { connection.ask(.readmeMove(pageId: page.id, up: false)) } }
                        }
                        Button(tr("Change the banner")) { picking = true }
                        if (page == nil ? book.banner : page?.banner) != nil { Button(tr("Remove the banner"), role: .destructive) { connection.ask(.readmeBanner(pageId: page?.id, file: nil)) } }
                        if page != nil { Button(tr("Delete the page"), role: .destructive) { deleting = true } }
                    }
                } label: { IconView(.dotsThreeVerticalBold, size: 20).frame(width: 40, height: 40).glass(in: Circle()) }
                    .buttonStyle(PressScale()).accessibilityLabel(tr("Pages and banner"))
            }
        }
        .alert(trf("Delete “{page}”?", ["page": page?.title ?? ""]), isPresented: $deleting) {
            Button(tr("Delete the page"), role: .destructive) {
                guard let page else { return }
                connection.ask(.readmeDelete(pageId: page.id))
                go(nil)
            }
            Button(tr("Cancel"), role: .cancel) {}
        } message: { Text(tr("What it says goes with it. This can’t be undone.")) }
        .sheet(isPresented: $settings) { ReadmeSettings(connection: connection, book: book, page: page).presentationDetents([.medium, .large]).presentationDragIndicator(.visible).presentationBackground(Theme.bg) }
        .photosPicker(isPresented: $picking, selection: $photo, matching: .images)
        .onChange(of: photo) { _, item in
            guard let item else { return }
            photo = nil
            Task {
                guard let file = await stagedPhoto(item)?.file else { return connection.onChatError(tr("Couldn’t read that picture")) }
                connection.ask(.readmeBanner(pageId: page?.id, file: file))
            }
        }
    }
}

private struct ReadmeSettings: View {
    let connection: ServerConnection
    let book: ReadmeView
    let page: ReadmeView.Page?
    @Environment(\.dismiss) private var dismiss
    @State private var asking = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text(tr("Page settings")).font(Theme.font(18, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
                if let page, let own = page.settings {
                    section(own, page.id)
                    if book.pages.count > 1 { GrytButton(title: tr("Apply to all pages"), tone: .neutral, wide: true) { asking = true } }
                }
                if let all = book.settings { section(all, nil) }
            }
            .padding(16).padding(.top, 12)
        }
        .alert(tr("Give every page these settings?"), isPresented: $asking) {
            Button(tr("Apply to all pages")) {
                if let page { connection.ask(.readmeApplyAll(pageId: page.id)) }
                dismiss()
            }
            Button(tr("Cancel"), role: .cancel) {}
        } message: { Text(tr("Pages with their own choice lose it.")) }
    }

    private func section(_ s: SettingsForm.Section, _ pageId: String?) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(s.title).font(Theme.font(15, 600)).foregroundStyle(Theme.text)
            AdminCard {
                ForEach(Array(s.parts.enumerated()), id: \.offset) { _, p in
                    if let key = p.key { SettingsSwitch(part: p, again: connection.refusals) { connection.ask(.readmeSwitch(pageId: pageId, key: key, on: $0)) } }
                    else { Text(p.text ?? "").font(Theme.font(12)).foregroundStyle(Theme.muted) }
                }
            }
        }
    }
}

private struct ReadmeBanner: View {
    let banner: ReadmeView.Banner
    let height: CGFloat

    var body: some View {
        let url = URL(string: banner.url)
        Theme.surfaceRaised.frame(height: height).frame(maxWidth: .infinity)
            .overlay {
                if banner.video, let url { BannerVideo(url: url).id(url.path) }
                else { ServerImage(url: url, moves: true) { $0.resizable().scaledToFill() } waiting: { _ in Color.clear } }
            }
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusLg))
            .allowsHitTesting(false).accessibilityHidden(true)
    }
}

private struct ReadmeFront: View {
    @Environment(Shell.self) private var shell
    let book: ReadmeView
    let channel: Channel
    let open: (String) -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if let banner = book.banner { ReadmeBanner(banner: banner, height: 170).padding(.bottom, 24) }
                Text.emoji(channel.name, size: 34, server: shell.connection).font(Theme.font(34, 800)).foregroundStyle(Theme.text)
                if let about = channel.description, !about.isEmpty {
                    Text.emoji(about, size: 17, server: shell.connection).font(Theme.font(17)).lineSpacing(6).foregroundStyle(Theme.muted).padding(.top, 8)
                }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 300), spacing: 12)], spacing: 12) { ForEach(book.pages, content: card) }.padding(.top, 24)
            }
            .frame(maxWidth: 744, alignment: .leading).padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 40).frame(maxWidth: .infinity)
        }
    }

    private func card(_ page: ReadmeView.Page) -> some View {
        Button { open(page.id) } label: {
            HStack(spacing: 14) {
                IconView(page.rules ? .listChecksFill : .fileTextFill, size: 22, color: Theme.accentText).frame(width: 32)
                VStack(alignment: .leading, spacing: 2) {
                    Text.emoji(page.title, size: 17, server: shell.connection).font(Theme.font(17, 600)).foregroundStyle(Theme.text).lineLimit(1)
                    if let about = page.about { Text.emoji(about, size: 14, server: shell.connection).font(Theme.font(14)).foregroundStyle(Theme.muted).lineLimit(1) }
                }
                Spacer(minLength: 0)
                if page.must { UnreadPill(count: 1) }
                IconView(.caretRightBold, size: 16, color: Theme.muted)
            }
            .padding(16).frame(maxWidth: .infinity)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 16))
            .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Theme.border))
        }
        .buttonStyle(PressScale())
    }
}

private struct ReadmePage: View {
    let connection: ServerConnection
    let page: ReadmeView.Page
    let go: (String?) -> Void

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                if let banner = page.banner { ReadmeBanner(banner: banner, height: 140).padding(.bottom, 24) }
                Text.emoji(page.title, size: 30, server: connection).font(Theme.font(30, 800)).foregroundStyle(Theme.text)
                if let by = page.by { Text(by).font(Theme.font(14)).foregroundStyle(Theme.muted).padding(.top, 8) }
                if page.loading {
                    ProgressView().tint(Theme.muted).frame(maxWidth: .infinity).padding(40)
                } else {
                    VStack(alignment: .leading, spacing: 0) { ForEach(Array(page.parts.enumerated()), id: \.offset) { _, p in part(p) } }.padding(.top, 20)
                }
                if page.must { agree }
                if let after = page.after { turn(after) }
            }
            .frame(maxWidth: 680, alignment: .leading).padding(.horizontal, 20).padding(.top, 20).padding(.bottom, 40).frame(maxWidth: .infinity)
        }
    }

    private func text(_ m: Message, _ size: CGFloat = 16) -> some View {
        MessageText(message: m, host: connection.server.host, size: size, lineSpacing: 6, headings: 1.2)
    }

    @ViewBuilder private func part(_ p: ReadmeView.Part) -> some View {
        if let rules = p.rules {
            VStack(spacing: 12) { ForEach(Array(rules.enumerated()), id: \.offset) { n, rule in row(n + 1, rule) } }.padding(.vertical, 8)
        } else if let m = p.message {
            switch p.kind {
            case "files": Attachments(files: m.files ?? []).padding(.vertical, 8)
            case "poll": if let poll = m.poll { PollCard(poll: poll) { connection.ask(.pollVote(conversationId: m.conversationId, messageId: m.messageId, choices: $0)) }.padding(.vertical, 8) }
            case "link":
                // A link with no card is written out.
                if let url = m.links?.first, connection.linkCards[url] != .some(nil) { LinkCards(urls: [url], message: m, mine: false, connection: connection).padding(.vertical, 8) } else { text(m) }
            default: text(m)
            }
        }
    }

    private func row(_ n: Int, _ rule: ReadmeView.Rule) -> some View {
        HStack(alignment: .top, spacing: 14) {
            Text("\(n)").font(Theme.font(16.5, 800)).foregroundStyle(Theme.text).frame(width: 40, height: 40).background(Theme.accent.opacity(0.28), in: Circle())
            VStack(alignment: .leading, spacing: 4) {
                text(rule.title, 17)
                if let about = rule.about { text(about, 15) }
            }
            .frame(maxWidth: .infinity, minHeight: 40, alignment: .leading)
        }
        .padding(16)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(Theme.border))
    }

    private var agree: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(tr("To use this server, you must agree to the rules.")).font(Theme.font(15)).lineSpacing(4).foregroundStyle(Theme.text)
            GrytButton(title: tr("I agree"), wide: true) { connection.ask(.readmeAgree(pageId: page.id)) }
        }
        .padding(16).background(Theme.accent.opacity(0.16), in: RoundedRectangle(cornerRadius: Theme.radiusLg)).padding(.top, 24)
    }

    private func turn(_ after: ReadmeView.Turn) -> some View {
        HStack(alignment: .bottom, spacing: 16) {
            if let before = page.before {
                Button { go(before.id) } label: {
                    HStack(spacing: 8) {
                        IconView(.caretLeftBold, size: 13, color: Theme.muted)
                        Text(before.title).font(Theme.font(16)).foregroundStyle(Theme.muted).lineLimit(1)
                    }
                    .frame(minHeight: 44).contentShape(Rectangle())
                }
                .buttonStyle(PressScale())
            }
            Spacer(minLength: 0)
            Button { go(after.id) } label: {
                VStack(alignment: .trailing, spacing: 2) {
                    Text(page.last ? tr("Back to") : tr("Next")).font(Theme.font(12)).foregroundStyle(Theme.muted)
                    HStack(spacing: 8) {
                        Text(after.title).font(Theme.font(20, 700)).foregroundStyle(Theme.text).lineLimit(1)
                        IconView(.caretRightBold, size: 16, color: Theme.accentText)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(PressScale()).layoutPriority(1)
        }
        .padding(.top, 20)
        .overlay(alignment: .top) { Rectangle().fill(Theme.border).frame(height: 1) }
        .padding(.top, 40)
    }
}

private struct ReadmeEditor: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var connection: ServerConnection
    let conversationId: String
    @State private var selection = NSRange(location: 0, length: 0)
    @State private var writing = false
    @State private var leaving = false
    @State private var photosOpen = false
    @State private var filesOpen = false
    @State private var photos: [PhotosPickerItem] = []

    var body: some View {
        let edit = connection.readmeEdit ?? ReadmeEdit(pageId: nil)
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                GrytButton(title: tr("Cancel"), tone: .neutral, size: .small) { if edit.came == nil || edit.came == [edit.title, edit.text] { close() } else { leaving = true } }
                Text(edit.pageId == nil ? tr("New page") : tr("Edit page")).font(Theme.font(17, 700)).foregroundStyle(Theme.text).frame(maxWidth: .infinity)
                GrytButton(title: edit.saving ? tr("Saving…") : tr("Save"), size: .small) {
                    guard edit.came != nil, !edit.saving else { return }
                    connection.readmeEdit?.saving = true
                    connection.ask(.readmeSave(title: edit.title, text: edit.text, rules: edit.rules))
                }
            }
            .padding(.horizontal, 16).padding(.vertical, 8)
            .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
            ConnectionNotice(connection: connection)
            if edit.came == nil {
                ProgressView().tint(Theme.muted).frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                if !edit.others.isEmpty {
                    Text(trn(edit.others.count, "{names} is editing too", "{names} are editing too", ["names": edit.others.formatted(.list(type: .and).locale(Lang.locale))])).font(Theme.font(13)).foregroundStyle(Theme.muted).padding(.top, 10)
                }
                TextField("", text: field(\.title), prompt: Text(tr("Title")).foregroundStyle(Theme.muted))
                    .font(Theme.font(24, 800)).foregroundStyle(Theme.text).padding(.horizontal, 20).padding(.vertical, 14)
                if edit.mayChangeKind {
                    Picker(tr("Kind of page"), selection: Binding { edit.rules } set: { setRules($0) }) { Text(tr("Page")).tag(false); Text(tr("Rules")).tag(true) }
                        .pickerStyle(.segmented).padding(.horizontal, 20).padding(.bottom, 12)
                }
                ComposerField(text: field(\.text), selection: $selection, focused: $writing, label: tr("Page text"), connection: connection, page: true).padding(.horizontal, 20)
                HStack(spacing: 4) {
                    Menu {
                        Button(tr("Photos")) { photosOpen = true }
                        Button(tr("Files")) { filesOpen = true }
                    } label: { Group { if edit.uploading > 0 { ProgressView().tint(Theme.muted) } else { IconView(.imageFill, size: 22, color: Theme.muted) } }.frame(width: 44, height: 44) }
                        .accessibilityLabel(tr("Add a picture or a file"))
                    ComposerTools(text: field(\.text), selection: $selection, connection: connection, conversationId: conversationId).frame(maxWidth: .infinity, alignment: .leading)
                }
                    .padding(.horizontal, 8).overlay(alignment: .top) { Rectangle().fill(Theme.border).frame(height: 1) }
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .photosPicker(isPresented: $photosOpen, selection: $photos, maxSelectionCount: 10, matching: .any(of: [.images, .videos]), preferredItemEncoding: .compatible)
        .onChange(of: photos) { _, items in
            guard !items.isEmpty else { return }
            photos = []
            Task { for item in items { add(await stagedPhoto(item)) } }
        }
        .fileImporter(isPresented: $filesOpen, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            ((try? result.get()) ?? []).forEach { add(stagedFile($0)) }
        }
        .onChange(of: connection.readmeEdit?.came == nil, initial: true) { _, waiting in
            if !waiting { selection = NSRange(location: ((connection.readmeEdit?.text ?? "") as NSString).length, length: 0) }
        }
        .onChange(of: connection.readmeEdit?.mark) { _, mark in
            guard let mark else { return }
            connection.readmeEdit?.mark = nil
            let text = connection.readmeEdit?.text ?? ""
            var next = ComposerEdit(text: text, selection: selection)
            let at = min(selection.location, (text as NSString).length)
            next.replace(NSRange(location: at, length: 0), with: (at == 0 || (text as NSString).character(at: at - 1) == 10 ? "" : "\n") + mark + "\n")
            connection.readmeEdit?.text = next.text
            selection = next.selection
        }
        .alert(tr("Leave without saving?"), isPresented: $leaving) {
            Button(tr("Leave"), role: .destructive, action: close)
            Button(tr("Keep writing"), role: .cancel) {}
        }
    }

    private func add(_ file: StagedFile?) {
        guard let file else { return connection.onChatError(tr("Couldn’t read that file.")) }
        connection.readmeEdit?.uploading += 1
        connection.ask(.readmeFile(file.file))
    }

    // Each numbered line of a rules page is one rule.
    private func setRules(_ on: Bool) {
        connection.readmeEdit?.rules = on
        if on, connection.readmeEdit?.text.isEmpty == true { connection.readmeEdit?.text = "1. " }
    }

    private func field(_ key: WritableKeyPath<ReadmeEdit, String>) -> Binding<String> {
        Binding { connection.readmeEdit?[keyPath: key] ?? "" } set: { connection.readmeEdit?[keyPath: key] = $0 }
    }

    private func close() {
        connection.ask(.readmeCancel)
        connection.readmeEdit = nil
    }
}
