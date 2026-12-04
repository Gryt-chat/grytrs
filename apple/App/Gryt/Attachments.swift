import Gryt
import SwiftUI

struct Attachments: View {
    let files: [MessageFile]
    @State private var open: MessageFile?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(files) { file in
                switch file.state {
                case "image": Picture(file: file) { open = file }
                case "checking": Checking(file: file)
                case "refused": FileCard(file: file, note: "Couldn't be used")
                default: FileCard(file: file)
                }
            }
        }
        .padding(.top, 8)
        .fullScreenCover(item: $open) { Lightbox(file: $0) }
    }
}

// The phone app's imageBox: a 4:3 guess when the upload has no dimensions.
private func box(_ file: MessageFile, available: CGFloat = 300) -> CGSize {
    guard let w = file.width.map(CGFloat.init), let h = file.height.map(CGFloat.init), w > 0, h > 0 else {
        return CGSize(width: min(available, 260), height: (min(available, 260) * 3 / 4).rounded())
    }
    let scale = min(available / w, 320 / h, 1)
    return CGSize(width: (w * scale).rounded(), height: (h * scale).rounded())
}

private struct Picture: View {
    let file: MessageFile
    let onTap: () -> Void
    @State private var tries = 0

    var body: some View {
        let size = box(file)
        let placeholder = RoundedRectangle(cornerRadius: Theme.radiusMd).fill(Theme.surfaceRaised).frame(width: size.width, height: size.height)
        AsyncImage(url: file.url.flatMap(URL.init(string:))) { phase in
            if let image = phase.image {
                Button(action: onTap) {
                    image.resizable().scaledToFill().frame(width: size.width, height: size.height)
                        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(file.name)
            } else if (phase.error as? URLError)?.code == .cancelled, tries < 3 {
                // A lazy stack cancels loads while it lays out, and AsyncImage never starts them again.
                placeholder.onAppear { tries += 1 }
            } else if phase.error != nil {
                FileCard(file: file, note: "Could not load")
            } else {
                placeholder
            }
        }
        .id(tries)
    }
}

private struct Checking: View {
    let file: MessageFile

    var body: some View {
        HStack(spacing: 8) {
            ProgressView().tint(Theme.muted)
            Text("Checking…").font(Theme.font(13)).foregroundStyle(Theme.muted)
        }
        .padding(8)
        .frame(minHeight: 56)
        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(file.name), still being checked")
    }
}

private struct FileCard: View {
    let file: MessageFile
    var note: String?

    var body: some View {
        HStack(spacing: 8) {
            IconView(.fileFill, size: 20, color: Theme.muted)
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: file.name).font(Theme.font(14)).foregroundStyle(Theme.text).lineLimit(1)
                let detail = [note, file.size.isEmpty ? nil : file.size].compactMap { $0 }.joined(separator: " · ")
                if !detail.isEmpty { Text(verbatim: detail).font(Theme.font(12)).foregroundStyle(Theme.muted) }
            }
        }
        .padding(8)
        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
        .accessibilityElement(children: .combine)
    }
}

private struct Lightbox: View {
    @Environment(\.dismiss) private var dismiss
    let file: MessageFile

    var body: some View {
        ZStack(alignment: .topTrailing) {
            Color.black.ignoresSafeArea()
            AsyncImage(url: file.full.flatMap(URL.init(string:))) { image in
                image.resizable().scaledToFit()
            } placeholder: {
                ProgressView().tint(.white)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .accessibilityLabel(file.name)
            Button { dismiss() } label: {
                IconView(.xBold, size: 20, color: .white)
                    .frame(width: 44, height: 44)
                    .background(.white.opacity(0.15), in: Circle())
            }
            .accessibilityLabel("Close")
            .padding(16)
        }
    }
}
