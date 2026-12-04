import AVKit
import Gryt
import SwiftUI

struct Attachments: View {
    let files: [MessageFile]
    @State private var openAt: Int?

    var body: some View {
        let pictures = files.filter { $0.state == "image" }
        VStack(alignment: .leading, spacing: 8) {
            ForEach(files) { file in
                switch file.state {
                case "image":
                    // Two or more pictures go in one gallery, where the first of them would be.
                    if pictures.count < 2 { Picture(file: file) { openAt = 0 } }
                    else if file.id == pictures[0].id { Gallery(files: pictures) { openAt = $0 } }
                case "video": Clip(file: file)
                case "checking": Checking(file: file)
                case "refused": FileCard(file: file, note: "Couldn't be used")
                default: FileCard(file: file)
                }
            }
        }
        .padding(.top, 8)
        .fullScreenCover(isPresented: Binding(get: { openAt != nil }, set: { if !$0 { openAt = nil } })) {
            Lightbox(files: pictures, start: openAt ?? 0)
        }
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

// A video plays in the row with the system's own controls, and goes full screen from there.
private struct Clip: View {
    let file: MessageFile
    @State private var player: AVPlayer?

    var body: some View {
        let size = (file.width ?? 0) > 0 && (file.height ?? 0) > 0 ? box(file) : CGSize(width: 300, height: 169)
        Player(player: player)
            .frame(width: size.width, height: size.height)
            .background(Theme.surfaceRaised)
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
            .accessibilityLabel(file.name)
            .onAppear { if player == nil { player = file.full.flatMap(URL.init(string:)).map(AVPlayer.init(url:)) } }
    }
}

// AVKit's controller rather than SwiftUI's VideoPlayer, which has no full-screen button.
private struct Player: UIViewControllerRepresentable {
    let player: AVPlayer?
    func makeUIViewController(context: Context) -> AVPlayerViewController { AVPlayerViewController() }
    func updateUIViewController(_ controller: AVPlayerViewController, context: Context) { controller.player = player }
}

private struct Picture: View {
    let file: MessageFile
    var size: CGSize?
    let onTap: () -> Void
    @State private var tries = 0

    var body: some View {
        let size = size ?? box(file)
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

// The desktop's shape: the first picture's, kept between 4:5 and 16:9, with the next one peeking in.
// shortcut: stops at either end where the TS gallery loops round.
private struct Gallery: View {
    let files: [MessageFile]
    let onTap: (Int) -> Void
    @State private var shown: String?
    private let width: CGFloat = 300
    private let peek: CGFloat = 28

    var body: some View {
        let first = files[0]
        let ratio = first.width.flatMap { w in first.height.map { h in CGFloat(w) / CGFloat(max(h, 1)) } } ?? 1
        let slide = CGSize(width: width - peek, height: ((width - peek) / min(max(ratio, 4 / 5), 16 / 9)).rounded())
        let index = files.firstIndex { $0.id == shown } ?? 0
        VStack(alignment: .trailing, spacing: 6) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(Array(files.enumerated()), id: \.element.id) { i, file in
                        Picture(file: file, size: slide) { onTap(i) }
                    }
                }
                .scrollTargetLayout()
            }
            .scrollTargetBehavior(.viewAligned)
            .scrollPosition(id: $shown)
            .frame(width: width, height: slide.height)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(files[index].name)
            .accessibilityValue("\(index + 1) / \(files.count)")
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { onTap(index) }
            .accessibilityAdjustableAction { direction in
                let next = direction == .increment ? min(index + 1, files.count - 1) : max(index - 1, 0)
                withAnimation { shown = files[next].id }
            }
            Text(verbatim: "\(index + 1) / \(files.count)").font(Theme.font(13)).foregroundStyle(Theme.muted)
                .padding(.trailing, peek)
                .accessibilityHidden(true)
        }
        .frame(width: width)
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
    let files: [MessageFile]
    @State private var page: Int

    init(files: [MessageFile], start: Int) {
        self.files = files
        _page = State(initialValue: start)
    }

    var body: some View {
        ZStack(alignment: .topTrailing) {
            Color.black.ignoresSafeArea()
            TabView(selection: $page) {
                ForEach(Array(files.enumerated()), id: \.element.id) { i, file in
                    AsyncImage(url: file.full.flatMap(URL.init(string:))) { image in
                        image.resizable().scaledToFit()
                    } placeholder: {
                        ProgressView().tint(.white)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .accessibilityLabel(file.name)
                    .tag(i)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
            .ignoresSafeArea()
            Button { dismiss() } label: {
                IconView(.xBold, size: 20, color: .white)
                    .frame(width: 44, height: 44)
                    .background(.white.opacity(0.15), in: Circle())
            }
            .accessibilityLabel("Close")
            .padding(16)
            .zIndex(1)
        }
    }
}
