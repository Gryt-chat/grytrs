import Gryt
import UIKit

struct ChannelDraft: Codable {
    let text: String
    let files: [File]

    struct File: Codable {
        let folder: String
        let name: String
        let mime: String
        let width: Int?
        let height: Int?

        init(_ file: OutgoingFile) {
            folder = URL(fileURLWithPath: file.path).deletingLastPathComponent().lastPathComponent
            (name, mime, width, height) = (file.name, file.mime, file.width, file.height)
        }

        func restore() -> StagedFile? {
            guard UUID(uuidString: folder) != nil, !name.contains("/"), name != ".", name != ".." else { return nil }
            let url = FileManager.default.temporaryDirectory.appendingPathComponent(folder).appendingPathComponent(name)
            guard (try? url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true else { return nil }
            let file = OutgoingFile(path: url.path, name: name, mime: mime, width: width, height: height)
            return StagedFile(file: file, preview: mime.hasPrefix("image/") ? UIImage(contentsOfFile: url.path) : nil)
        }
    }

    static func read(_ key: String) -> ChannelDraft? {
        guard let data = UserDefaults.standard.data(forKey: key) else { return nil }
        return try? JSONDecoder().decode(Self.self, from: data)
    }

    func save(_ key: String) {
        if files.isEmpty && text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            UserDefaults.standard.removeObject(forKey: key)
        } else if let data = try? JSONEncoder().encode(self) {
            UserDefaults.standard.set(data, forKey: key)
        }
    }
}
