import Gryt
import SwiftUI

struct IncomingShare: Equatable {
    struct File: Equatable {
        let url: URL
        let name: String
    }

    let text: String?
    let files: [File]
    let dropped: Int
}

enum ShareInbox {
    private static let manifest = "pending.json"

    static func consume() -> IncomingShare? {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "GrytAppGroup") as? String,
              let inbox = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?.appending(path: "share"),
              FileManager.default.fileExists(atPath: inbox.path) else { return nil }
        let manifestURL = inbox.appending(path: manifest)
        guard let data = try? Data(contentsOf: manifestURL),
              let raw = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            sweep(inbox, keeping: nil)
            return nil
        }
        try? FileManager.default.removeItem(at: manifestURL)
        sweep(inbox, keeping: raw["batch"] as? String)
        let files = (raw["files"] as? [[String: Any]] ?? []).compactMap { entry -> IncomingShare.File? in
            guard let path = entry["path"] as? String else { return nil }
            let url = inbox.appending(path: path)
            guard FileManager.default.fileExists(atPath: url.path) else { return nil }
            return IncomingShare.File(url: url, name: entry["name"] as? String ?? url.lastPathComponent)
        }
        let text = (raw["text"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
        let share = IncomingShare(text: text?.isEmpty == false ? text : nil, files: Array(files.prefix(maxAttachments)), dropped: max(files.count - maxAttachments, 0))
        return share.text == nil && share.files.isEmpty ? nil : share
    }

    private static func sweep(_ inbox: URL, keeping batch: String?) {
        for url in (try? FileManager.default.contentsOfDirectory(at: inbox, includingPropertiesForKeys: nil)) ?? [] where url.lastPathComponent != manifest && url.lastPathComponent != batch {
            try? FileManager.default.removeItem(at: url)
        }
    }
}

extension Shell {
    func takeShare() {
        guard let incoming = ShareInbox.consume() else { return }
        share = incoming
        let d = incoming.dropped
        if d > 0 { show("Only \(maxAttachments) at a time", "\(d) more \(d == 1 ? "file was" : "files were") left out.") }
    }

    func shareTo(host: String, channel: Channel) {
        connections[host]?.shared[channel.id] = share
        share = nil
        activeHost = host
        openChannels[host] = channel.id
        tab = .server
    }
}

struct ShareSheet: View {
    @Environment(Shell.self) private var shell
    let share: IncomingShare

    var body: some View {
        ZStack(alignment: .bottom) {
            Theme.scrim.ignoresSafeArea().onTapGesture { shell.share = nil }.accessibilityLabel("Close")
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text("Share to").font(Theme.font(21, 700)).foregroundStyle(Theme.text)
                    Spacer()
                    Button { shell.share = nil } label: {
                        IconView(.xBold, size: 18, color: Theme.muted).frame(width: 34, height: 34)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Close")
                }
                preview
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) { destinations }
                }
                .frame(maxHeight: 340)
            }
            .padding(20)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 26))
            .overlay(RoundedRectangle(cornerRadius: 26).strokeBorder(Theme.border))
            .padding(.horizontal, 14)
            .padding(.bottom, 14)
        }
        .transition(.opacity)
    }

    private var preview: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let text = share.text {
                Text(text).font(Theme.font(14)).foregroundStyle(Theme.text).lineLimit(4)
            }
            ForEach(share.files, id: \.url) { file in
                HStack(spacing: 8) {
                    if let image = UIImage(contentsOfFile: file.url.path) {
                        Image(uiImage: image).resizable().scaledToFill().frame(width: 36, height: 36).clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    Text(file.name).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
    }

    @ViewBuilder private var destinations: some View {
        let ready = shell.servers.compactMap { s in shell.connections[s.host].map { (s, $0) } }
        if ready.allSatisfy({ $0.1.channels.isEmpty }) {
            Text(shell.servers.isEmpty ? "Add a server first, then share again." : "Waiting for your servers to connect…")
                .font(Theme.font(13)).foregroundStyle(Theme.muted).padding(.vertical, 8)
        }
        ForEach(ready, id: \.0.host) { server, connection in
            SectionLabel(title: server.name)
            ForEach(connection.channels.filter { $0.kind == "text" }, id: \.id) { channel in
                row("# \(channel.name)") { shell.shareTo(host: server.host, channel: channel) }
            }
        }
    }

    private func row(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title).font(Theme.font(15, 600)).foregroundStyle(Theme.text).lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 10).padding(.horizontal, 8)
                .contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
    }
}
