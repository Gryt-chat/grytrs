import AVFoundation
import Gryt
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

let maxAttachments = 10

struct StagedFile: Identifiable {
    let id = UUID()
    let file: OutgoingFile
    let preview: UIImage?
}

// Copies go in their own folder, so the name the server sees is the one picked.
private func copy(_ write: (URL) throws -> Void, name: String, mime: String) -> StagedFile? {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let url = folder.appendingPathComponent(name)
    guard (try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)) != nil, (try? write(url)) != nil else { return nil }
    let image = mime.hasPrefix("image/") ? UIImage(contentsOfFile: url.path) : nil
    let size = image.map { (Int($0.size.width * $0.scale), Int($0.size.height * $0.scale)) }
    return StagedFile(file: OutgoingFile(path: url.path, name: name, mime: mime, width: size?.0, height: size?.1, colours: image.flatMap(sixColours)), preview: image)
}

// What others see while the picture is on its way: three by two of it, or two by three when it's tall.
private func sixColours(_ image: UIImage) -> [String?]? {
    let (cols, rows) = image.size.width >= image.size.height ? (3, 2) : (2, 3)
    var pixels = [UInt8](repeating: 0, count: 24)
    let drawn: Bool = pixels.withUnsafeMutableBytes { bytes in
        guard let c = CGContext(data: bytes.baseAddress, width: cols, height: rows, bitsPerComponent: 8, bytesPerRow: cols * 4, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
        c.interpolationQuality = .high
        c.translateBy(x: 0, y: CGFloat(rows))
        c.scaleBy(x: 1, y: -1)
        UIGraphicsPushContext(c)
        image.draw(in: CGRect(x: 0, y: 0, width: cols, height: rows))
        UIGraphicsPopContext()
        return true
    }
    guard drawn else { return nil }
    return stride(from: 0, to: 24, by: 4).map { pixels[$0 + 3] > 31 ? String(format: "#%02x%02x%02x", pixels[$0], pixels[$0 + 1], pixels[$0 + 2]) : nil }
}

// The picker deletes its file when the import returns, so the copy is made inside it.
private struct Movie: Transferable {
    let url: URL
    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .movie) { received in
            let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            let url = folder.appendingPathComponent(received.file.lastPathComponent)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try FileManager.default.copyItem(at: received.file, to: url)
            return Movie(url: url)
        }
    }
}

@MainActor func stagedPhoto(_ item: PhotosPickerItem) async -> StagedFile? {
    if item.supportedContentTypes.contains(where: { $0.conforms(to: .movie) }) {
        guard let url = try? await item.loadTransferable(type: Movie.self)?.url else { return nil }
        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        generator.appliesPreferredTrackTransform = true
        let frame = try? await generator.image(at: .zero).image
        let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "video/mp4"
        let file = OutgoingFile(path: url.path, name: url.lastPathComponent, mime: mime, width: frame?.width, height: frame?.height)
        return StagedFile(file: file, preview: frame.map(UIImage.init(cgImage:)))
    }
    guard let data = try? await item.loadTransferable(type: Data.self) else { return nil }
    return redrawn(data)
}

@MainActor func stagedShot(_ image: UIImage) -> StagedFile? {
    image.jpegData(compressionQuality: 1).flatMap(redrawn)
}

@MainActor func stagedShared(_ file: IncomingShare.File) -> StagedFile? {
    guard UTType(filenameExtension: file.url.pathExtension)?.conforms(to: .image) == true, let data = try? Data(contentsOf: file.url) else {
        return stagedFile(file.url, name: file.name)
    }
    return redrawn(data)
}

@MainActor private func redrawn(_ data: Data) -> StagedFile? {
    // Drawn again rather than passed through: drops the location a camera writes, and turns the pixels upright.
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    let upright = UIImage(data: data).map { i in UIGraphicsImageRenderer(size: i.size, format: format).image { _ in i.draw(at: .zero) } }
    let (bytes, mime): (Data?, String) = switch Shell.uploadable(data).1 {
    case "image/gif": (data, "image/gif")
    case "image/png": (upright?.pngData(), "image/png")
    default: (upright?.jpegData(compressionQuality: 0.9), "image/jpeg")
    }
    guard let bytes else { return nil }
    let ext = mime.split(separator: "/").last.map(String.init)?.replacingOccurrences(of: "jpeg", with: "jpg") ?? "jpg"
    return copy({ try bytes.write(to: $0) }, name: "photo.\(ext)", mime: mime)
}

@MainActor func stagedFile(_ url: URL, name: String? = nil) -> StagedFile? {
    let scoped = url.startAccessingSecurityScopedResource()
    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
    let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
    return copy({ try FileManager.default.copyItem(at: url, to: $0) }, name: name ?? url.lastPathComponent, mime: mime)
}

struct StagedStrip: View {
    let files: [StagedFile]
    let busy: Bool
    let onRemove: (StagedFile) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(files) { staged in
                    tile(staged)
                        .overlay {
                            if busy { ProgressView().tint(Theme.text) }
                        }
                        .overlay(alignment: .topTrailing) {
                            if !busy {
                                Button { onRemove(staged) } label: {
                                    IconView(.xBold, size: 12, color: Theme.text)
                                        .frame(width: 22, height: 22)
                                        .background(Theme.surfaceRaised, in: Circle())
                                        .overlay(Circle().strokeBorder(Theme.border))
                                }
                                .offset(x: 6, y: -6)
                                .accessibilityLabel(trf("Remove {name}", ["name": staged.file.name]))
                            }
                        }
                        .opacity(busy ? 0.5 : 1)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
    }

    @ViewBuilder private func tile(_ staged: StagedFile) -> some View {
        let shape = RoundedRectangle(cornerRadius: Theme.radiusMd)
        if let preview = staged.preview {
            Image(uiImage: preview).resizable().scaledToFill().frame(width: 56, height: 56).clipShape(shape)
                .accessibilityLabel(staged.file.name)
        } else {
            VStack(spacing: 2) {
                IconView(.fileFill, size: 18, color: Theme.muted)
                Text(verbatim: staged.file.name).font(Theme.font(9)).foregroundStyle(Theme.muted).lineLimit(1)
            }
            .padding(.horizontal, 4)
            .frame(width: 56, height: 56)
            .background(Theme.surface, in: shape)
            .overlay(shape.strokeBorder(Theme.border))
            .accessibilityElement(children: .combine)
        }
    }
}
