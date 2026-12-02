import UIKit
import UniformTypeIdentifiers

class ShareViewController: UIViewController {
    private static let manifest = "pending.json"
    private let batch = UUID().uuidString
    private let lock = NSLock()
    nonisolated(unsafe) private var text: String?
    nonisolated(unsafe) private var files: [[String: String]] = []
    private var collected = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .clear
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !collected else { return }
        collected = true
        collect()
    }

    private func collect() {
        guard let inbox = Self.inbox, let items = extensionContext?.inputItems as? [NSExtensionItem] else { return finish(opening: false) }
        let folder = inbox.appending(path: batch)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let group = DispatchGroup()
        for item in items {
            if let typed = item.attributedContentText?.string, !typed.isEmpty { locked { if text == nil { text = typed } } }
            for provider in item.attachments ?? [] {
                group.enter()
                load(provider, into: folder) { group.leave() }
            }
        }
        group.notify(queue: .main) { [self] in
            write(to: inbox)
            finish(opening: true)
        }
    }

    // trap: a photo also conforms to public.url and public.file-url, so the file types are asked about first.
    private func load(_ provider: NSItemProvider, into folder: URL, done: @escaping @Sendable () -> Void) {
        for type in [UTType.image, .movie, .audio, .pdf, .fileURL] where provider.hasItemConformingToTypeIdentifier(type.identifier) {
            provider.loadItem(forTypeIdentifier: type.identifier) { [self] value, _ in
                defer { done() }
                if let url = value as? URL, url.isFileURL {
                    copy(url, into: folder)
                } else if let data = value as? Data {
                    save(data, name: "shared", type: type, into: folder)
                } else if let image = value as? UIImage, let data = image.jpegData(compressionQuality: 0.9) {
                    save(data, name: "image.jpg", type: .jpeg, into: folder)
                }
            }
            return
        }
        if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
            provider.loadItem(forTypeIdentifier: UTType.url.identifier) { [self] value, _ in
                defer { done() }
                if let url = value as? URL { locked { text = url.absoluteString } }
            }
            return
        }
        if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
            provider.loadItem(forTypeIdentifier: UTType.plainText.identifier) { [self] value, _ in
                defer { done() }
                if let shared = value as? String { locked { if text == nil { text = shared } } }
            }
            return
        }
        done()
    }

    nonisolated private func copy(_ from: URL, into folder: URL) {
        let name = from.lastPathComponent
        var to = folder.appending(path: name)
        if FileManager.default.fileExists(atPath: to.path) { to = folder.appending(path: "\(UUID().uuidString)-\(name)") }
        guard (try? FileManager.default.copyItem(at: from, to: to)) != nil else { return }
        record(to, name: name, mime: UTType(filenameExtension: from.pathExtension)?.preferredMIMEType)
    }

    nonisolated private func save(_ data: Data, name: String, type: UTType, into folder: URL) {
        let filename = name.contains(".") ? name : "\(name).\(type.preferredFilenameExtension ?? "bin")"
        let to = folder.appending(path: "\(UUID().uuidString)-\(filename)")
        guard (try? data.write(to: to)) != nil else { return }
        record(to, name: filename, mime: type.preferredMIMEType)
    }

    nonisolated private func record(_ url: URL, name: String, mime: String?) {
        var entry = ["path": "\(batch)/\(url.lastPathComponent)", "name": name]
        if let mime { entry["mime"] = mime }
        locked { files.append(entry) }
    }

    nonisolated private func locked(_ body: () -> Void) {
        lock.lock()
        body()
        lock.unlock()
    }

    // trap: the manifest goes last, because the app takes it as the sign that every copy is in place.
    private func write(to inbox: URL) {
        guard text != nil || !files.isEmpty,
              let data = try? JSONSerialization.data(withJSONObject: ["batch": batch, "text": text as Any, "files": files]) else { return }
        try? data.write(to: inbox.appending(path: Self.manifest))
    }

    private func finish(opening: Bool) {
        if opening { open() }
        extensionContext?.completeRequest(returningItems: nil)
    }

    // trap: share extensions can't call NSExtensionContext.open, so this finds UIApplication on the responder chain.
    private func open() {
        guard let url = URL(string: "gryt://share") else { return }
        var responder: UIResponder? = self
        while let current = responder {
            if let app = current as? UIApplication {
                app.open(url)
                return
            }
            responder = current.next
        }
    }

    private static var inbox: URL? {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "GrytAppGroup") as? String,
              let container = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else { return nil }
        let inbox = container.appending(path: "share")
        try? FileManager.default.createDirectory(at: inbox, withIntermediateDirectories: true)
        return inbox
    }
}
