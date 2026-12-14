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
                case "video": Clip(file: file).id(file.full)
                case "image_deleted", "deleted": DeletedFile(file: file)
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

struct Picture: View {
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

// A file an owner deleted: its name struck through, or an empty tile where a picture was.
private struct DeletedFile: View {
    let file: MessageFile

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Theme.radiusMd)
        Group {
            if file.state == "image_deleted" {
                VStack(spacing: 4) {
                    IconView(.imageFill, size: 20, color: Theme.muted)
                    Text(verbatim: "Image deleted").font(Theme.font(12)).foregroundStyle(Theme.muted)
                }
                .frame(width: 240, height: 140)
            } else {
                HStack(spacing: 8) {
                    IconView(.fileFill, size: 18, color: Theme.muted)
                    (Text(verbatim: file.name).strikethrough() + Text(verbatim: " · Deleted")).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
                }
                .padding(8)
            }
        }
        .background(Theme.surface, in: shape)
        .overlay(shape.strokeBorder(Theme.border))
        .accessibilityElement(children: .combine)
    }
}

private struct Lightbox: View {
    @Environment(\.dismiss) private var dismiss
    let files: [MessageFile]
    @State private var page: Int
    @State private var zoomed = false
    @State private var shared: URL?

    init(files: [MessageFile], start: Int) {
        self.files = files
        _page = State(initialValue: start)
    }

    var body: some View {
        ZStack(alignment: .top) {
            Color.black.ignoresSafeArea()
            ScrollView(.horizontal) {
                LazyHStack(spacing: 0) {
                    ForEach(Array(files.enumerated()), id: \.element.id) { i, file in
                        Zoomable(file: file, active: page == i, zoomed: $zoomed, close: { dismiss() })
                            .containerRelativeFrame([.horizontal, .vertical])
                            .id(i)
                    }
                }
                .scrollTargetLayout()
            }
            .scrollIndicators(.hidden)
            .scrollTargetBehavior(.paging)
            .scrollPosition(id: Binding<Int?>(get: { page }, set: { if let index = $0 { page = index } }))
            .scrollDisabled(zoomed)
            .ignoresSafeArea()
            HStack {
                chrome(.xBold, "Close") { dismiss() }
                Spacer()
                if files.count > 1 {
                    Text(verbatim: "\(page + 1) of \(files.count)").font(Theme.font(12)).foregroundStyle(.white.opacity(0.6))
                }
                Spacer()
                chrome(.shareFill, "Share") { Task { shared = await downloaded(files[page]) } }
            }
            .padding(16)
            .zIndex(1)
        }
        .sheet(isPresented: Binding(get: { shared != nil }, set: { if !$0 { shared = nil } })) {
            if let shared { ActivitySheet(url: shared).presentationDetents([.medium, .large]) }
        }
    }

    private func chrome(_ icon: Icon, _ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            IconView(icon, size: 20, color: .white).frame(width: 44, height: 44).background(.white.opacity(0.15), in: Circle())
        }
        .accessibilityLabel(label)
    }
}

// The bytes go to the sheet so its Save Image works; a failed download shares the link instead.
private func downloaded(_ file: MessageFile) async -> URL? {
    guard let link = file.full.flatMap(URL.init(string:)) else { return nil }
    guard let (temp, _) = try? await URLSession.shared.download(from: link) else { return link }
    let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString).appendingPathComponent(file.name)
    try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    return (try? FileManager.default.moveItem(at: temp, to: url)) != nil ? url : link
}

private struct ActivitySheet: UIViewControllerRepresentable {
    let url: URL
    func makeUIViewController(context: Context) -> UIActivityViewController { UIActivityViewController(activityItems: [url], applicationActivities: nil) }
    func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}

private struct Zoomable: View {
    let file: MessageFile
    let active: Bool
    @Binding var zoomed: Bool
    let close: () -> Void
    @State private var fitted: CGSize = .zero
    @State private var scale: CGFloat = 1
    @State private var offset: CGSize = .zero
    @GestureState private var magnification: CGFloat = 1
    @GestureState private var pan: CGSize = .zero
    @GestureState private var vertical: Bool?
    @GestureState private var drop: CGFloat = 0

    var body: some View {
        GeometryReader { page in
            let zoom = min(max(scale * magnification, 1), 4)
            AsyncImage(url: file.full.flatMap(URL.init(string:))) { image in
                image.resizable().scaledToFit()
                    .overlay {
                        GeometryReader { picture in
                            Color.clear
                                .onChange(of: picture.size, initial: true) { _, size in fitted = size }
                        }
                    }
            } placeholder: {
                ProgressView().tint(.white)
            }
            .scaleEffect(zoom)
            .offset(bounded(pan, zoom, page.size))
            .offset(y: zoom == 1 ? drop : 0)
            .frame(width: page.size.width, height: page.size.height)
            .contentShape(Rectangle())
            .onTapGesture(count: 2) { withAnimation { reset(scale > 1 ? 1 : 2.4) } }
            .simultaneousGesture(MagnifyGesture()
                .updating($magnification) { value, state, _ in state = value.magnification }
                .onEnded { value in
                    let next = min(scale * value.magnification, 4)
                    if next <= 1.02 { reset(1) } else {
                        offset = bounded(.zero, next, page.size)
                        scale = next
                    }
                })
            .highPriorityGesture(scale > 1 ? DragGesture()
                .updating($pan) { value, state, _ in state = value.translation }
                .onEnded { offset = bounded($0.translation, scale, page.size) } : nil)
            .simultaneousGesture(scale == 1 ? dismissDrag : nil)
            .accessibilityLabel(file.name)
        }
        .onChange(of: scale) { _, value in if active { zoomed = value > 1 } }
        .onChange(of: active) { _, visible in if !visible { reset(1) } }
    }

    private func bounded(_ delta: CGSize, _ zoom: CGFloat, _ page: CGSize) -> CGSize {
        return photoPan(CGSize(width: offset.width + delta.width, height: offset.height + delta.height), fitted: fitted, zoom: zoom, page: page)
    }

    private var dismissDrag: some Gesture {
        DragGesture(minimumDistance: 12)
            .updating($vertical) { value, state, _ in
                if state == nil { state = abs(value.translation.width) < 12 && value.translation.height > 0 }
            }
            .updating($drop) { value, state, _ in
                if vertical == true { state = max(0, value.translation.height) }
            }
            .onEnded { value in
                if active && vertical == true && magnification == 1 && (value.translation.height > 120 || value.velocity.height > 800) { close() }
            }
    }

    private func reset(_ zoom: CGFloat) {
        scale = zoom
        offset = .zero
    }
}

func photoPan(_ proposed: CGSize, fitted: CGSize, zoom: CGFloat, page: CGSize) -> CGSize {
    let x = max(0, (fitted.width * zoom - page.width) / 2)
    let y = max(0, (fitted.height * zoom - page.height) / 2)
    return CGSize(width: min(x, max(-x, proposed.width)), height: min(y, max(-y, proposed.height)))
}
