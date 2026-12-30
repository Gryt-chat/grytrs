import AVKit
import Gryt
import Photos
import SwiftUI
import UniformTypeIdentifiers

struct Attachments: View {
    let files: [MessageFile]
    var report: (() -> Void)?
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
                case "voice":
                    if let note = file.voice { VoiceNoteView(file: file, note: note).padding(.leading, 6).padding(.trailing, 12).padding(.vertical, 6).background(Theme.surfaceRaised, in: Capsule()) }
                case "video": Clip(file: file).id(file.full)
                case "image_deleted", "deleted": DeletedFile(file: file)
                case "checking": Checking(file: file)
                case "refused": FileCard(file: file, note: tr("Couldn't be used"))
                default: FileCard(file: file)
                }
            }
        }
        .padding(.top, 8)
        .fullScreenCover(isPresented: Binding(get: { openAt != nil }, set: { if !$0 { openAt = nil } })) {
            Lightbox(files: pictures, start: openAt ?? 0, report: report).presentationBackground(.clear)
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

// A still with a play button. A tap plays it in the row with the system's own controls, and full screen from there.
private struct Clip: View {
    @Environment(Shell.self) private var shell
    let file: MessageFile
    @State private var player: AVPlayer?
    @State private var still: UIImage?
    @State private var failed = false

    var body: some View {
        let known = (file.width ?? 0) > 0 && (file.height ?? 0) > 0
        let size = known ? box(file) : still.map { fit($0.size) } ?? CGSize(width: 300, height: 169)
        if failed { FileCard(file: file, note: tr("This phone can’t play it")) } else {
            Group {
                if let player { Player(player: player) } else {
                    ZStack {
                        Color.black
                        if let still { Image(uiImage: still).resizable().scaledToFill() }
                        else if let url = file.url, url != file.full { ServerImage(url: URL(string: url)) { $0.resizable().scaledToFill() } waiting: { _ in Color.clear } }
                        IconView(.playFill, size: 24, color: .white).frame(width: 56, height: 56).background(.black.opacity(0.55), in: Circle())
                    }
                    .contentShape(Rectangle())
                    .onTapGesture { Task { await play() } }
                    .accessibilityElement(children: .ignore).accessibilityLabel(trf("Play {name}", ["name": file.name])).accessibilityAddTraits(.isButton)
                }
            }
            .frame(width: size.width, height: size.height)
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
            .task { if file.url == nil || file.url == file.full { await firstFrame() } }
            .onDisappear { player?.pause() }
        }
    }

    private func link() async -> URL? {
        guard let url = file.full.flatMap(URL.init(string:)) else { return nil }
        return await ServerFiles.shared.fresh(url) ?? url
    }

    private func fit(_ s: CGSize) -> CGSize {
        let scale = min(300 / max(s.width, 1), 320 / max(s.height, 1))
        return CGSize(width: (s.width * scale).rounded(), height: (s.height * scale).rounded())
    }

    private func firstFrame() async {
        guard still == nil, let url = await link() else { return }
        let maker = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        maker.appliesPreferredTrackTransform = true
        maker.maximumSize = CGSize(width: 900, height: 960)
        if let made = try? await maker.image(at: .zero).image { still = UIImage(cgImage: made) }
    }

    private func play() async {
        guard let url = await link() else { return shell.show(tr("Still getting it")) }
        let asset = AVURLAsset(url: url)
        guard (try? await asset.load(.isPlayable)) == true else { return failed = true }
        // In a call the call owns the audio session. Otherwise it plays with the silent switch on, as in other apps.
        if shell.inCall == nil {
            shell.voicePlayer.stop()
            try? AVAudioSession.sharedInstance().setCategory(.playback)
            try? AVAudioSession.sharedInstance().setActive(true)
        }
        let made = AVPlayer(playerItem: AVPlayerItem(asset: asset))
        player = made
        made.play()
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

    var body: some View {
        let size = size ?? box(file)
        let shape = RoundedRectangle(cornerRadius: Theme.radiusMd)
        ServerImage(url: file.url.flatMap(URL.init(string:)), moves: true, fades: true) { image in
            Button(action: onTap) { image.resizable().scaledToFill().frame(width: size.width, height: size.height).clipShape(shape) }
                .buttonStyle(TapOnly())
                .accessibilityLabel(file.name)
        } waiting: { failed in
            if failed { FileCard(file: file, note: tr("Could not load")) } else { Blur(png: file.blur).frame(width: size.width, height: size.height).clipShape(shape) }
        }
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
            Text(tr("Checking…")).font(Theme.font(13)).foregroundStyle(Theme.muted)
        }
        .padding(8)
        .frame(minHeight: 56)
        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(trf("{name}, still being checked", ["name": file.name]))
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
                    Text(tr("Image deleted")).font(Theme.font(12)).foregroundStyle(Theme.muted)
                }
                .frame(width: 240, height: 140)
            } else {
                HStack(spacing: 8) {
                    IconView(.fileFill, size: 18, color: Theme.muted)
                    (Text(verbatim: file.name).strikethrough() + Text(verbatim: " · \(tr("Deleted"))")).font(Theme.font(13)).foregroundStyle(Theme.muted).lineLimit(1)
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
    @Environment(Shell.self) private var shell
    let files: [MessageFile]
    let report: (() -> Void)?
    @State private var page: Int
    @State private var zoomed = false
    @State private var fallen: CGFloat = 0
    @State private var shared: URL?

    init(files: [MessageFile], start: Int, report: (() -> Void)?) {
        (self.files, self.report) = (files, report)
        _page = State(initialValue: start)
    }

    var body: some View {
        ZStack(alignment: .top) {
            Color.black.opacity(1 - min(fallen / 500, 1)).ignoresSafeArea()
            ScrollView(.horizontal) {
                LazyHStack(spacing: 0) {
                    ForEach(Array(files.enumerated()), id: \.element.id) { i, file in
                        Zoomable(file: file, active: page == i, zoomed: $zoomed, fallen: $fallen, close: drop)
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
                chrome(.xBold, tr("Close")) { dismiss() }
                Spacer()
                if files.count > 1 {
                    Text(trf("{number} of {total}", ["number": page + 1, "total": files.count])).font(Theme.font(12)).foregroundStyle(.white.opacity(0.6))
                }
                Spacer()
                Menu {
                    Button(tr("Copy image")) { shell.copyPicture(files[page]) }
                    Button(tr("Save image")) { shell.savePictures([files[page]]) }
                    Button(tr("Share")) { Task { shared = await downloaded(files[page]) } }
                    if let report { Button(tr("Report"), role: .destructive) { dismiss(); report() } }
                } label: { round(.dotsThreeVerticalBold) }
                .accessibilityLabel(tr("More for this picture"))
            }
            .padding(16)
            .opacity(fallen > 0 ? 0 : 1)
            .zIndex(1)
        }
        .sheet(isPresented: Binding(get: { shared != nil }, set: { if !$0 { shared = nil } })) {
            if let shared { ActivitySheet(url: shared).presentationDetents([.medium, .large]) }
        }
    }

    // The picture falls off the screen and the black fades with it. Only then does the cover, by now empty, go.
    private func drop() {
        withAnimation(.easeOut(duration: 0.22)) { fallen = 1000 } completion: { dismiss() }
    }

    private func chrome(_ icon: Icon, _ label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) { round(icon) }.accessibilityLabel(label)
    }

    private func round(_ icon: Icon) -> some View {
        IconView(icon, size: 20, color: .white).frame(width: 44, height: 44).background(.white.opacity(0.15), in: Circle())
    }
}

extension Shell {
    func copyPicture(_ file: MessageFile) {
        Task {
            guard let url = await downloaded(file), url.isFileURL, let data = try? Data(contentsOf: url), let image = UIImage(data: data) else { return show(tr("Couldn’t copy the image")) }
            // Other apps read these as they are, and a GIF keeps moving. The rest go over as pixels.
            let known: [UTType] = [.gif, .png, .jpeg]
            if let type = CGImageSourceCreateWithData(data as CFData, nil).flatMap(CGImageSourceGetType).flatMap({ UTType($0 as String) }), known.contains(type) {
                UIPasteboard.general.setData(data, forPasteboardType: type.identifier)
            } else { UIPasteboard.general.image = image }
            show(tr("Image copied"))
        }
    }

    func savePictures(_ files: [MessageFile]) {
        Task {
            guard await PHPhotoLibrary.requestAuthorization(for: .addOnly) == .authorized else { return show(tr("Gryt can’t save to your photos"), tr("Turn it on for Gryt in Settings.")) }
            var saved = 0
            for file in files {
                guard let url = await downloaded(file), url.isFileURL else { continue }
                let done: Void? = try? await PHPhotoLibrary.shared().performChanges { PHAssetCreationRequest.forAsset().addResource(with: .photo, fileURL: url, options: nil) }
                if done != nil { saved += 1 }
            }
            show(saved == 0 ? tr("Couldn’t save the image") : saved < files.count ? trf("Saved {count} of {total} images", ["count": saved, "total": files.count]) : saved == 1 ? tr("Image saved") : trn(saved, "{count} image saved", "{count} images saved"))
        }
    }
}

// The bytes go to the sheet so its Save Image works; a failed download shares the link instead.
private func downloaded(_ file: MessageFile) async -> URL? {
    guard let first = file.full.flatMap(URL.init(string:)) else { return nil }
    let link = await ServerFiles.shared.fresh(first) ?? first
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
    @Binding var fallen: CGFloat
    let close: () -> Void
    @State private var fitted: CGSize = .zero
    @State private var scale: CGFloat = 1
    @State private var offset: CGSize = .zero
    @GestureState private var magnification: CGFloat = 1
    @GestureState private var pan: CGSize = .zero
    @GestureState private var drop: CGFloat = 0
    @State private var leaving = false

    var body: some View {
        GeometryReader { page in
            let zoom = min(max(scale * magnification, 1), 4)
            ServerImage(url: file.full.flatMap(URL.init(string:)), moves: true) { image in
                image.resizable().scaledToFit()
                    .overlay {
                        GeometryReader { picture in
                            Color.clear
                                .onChange(of: picture.size, initial: true) { _, size in fitted = size }
                        }
                    }
            } waiting: { failed in
                if failed { Text(tr("Could not load")).font(Theme.font(15)).foregroundStyle(.white) } else { ProgressView().tint(.white) }
            }
            .scaleEffect(zoom)
            .offset(bounded(pan, zoom, page.size))
            .offset(y: zoom == 1 && active ? fallen : 0)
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
        .onChange(of: drop) { _, drop in if active, !leaving { withAnimation(drop == 0 ? .easeOut(duration: 0.2) : nil) { fallen = drop } } }
        .onChange(of: active) { _, visible in if !visible { reset(1) } }
    }

    private func bounded(_ delta: CGSize, _ zoom: CGFloat, _ page: CGSize) -> CGSize {
        return photoPan(CGSize(width: offset.width + delta.width, height: offset.height + delta.height), fitted: fitted, zoom: zoom, page: page)
    }

    private var dismissDrag: some Gesture {
        DragGesture(minimumDistance: 12)
            .updating($drop) { value, state, _ in
                // Once it falls it keeps falling, however the finger wanders.
                if state > 0 || value.translation.height > abs(value.translation.width) { state = max(1, value.translation.height) }
            }
            // The gesture's own state is cleared by now, so this goes by where the finger went.
            .onEnded { value in
                guard active, value.translation.height > abs(value.translation.width) else { return }
                if value.translation.height > 100 || value.predictedEndTranslation.height > 300 { leaving = true; close() }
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
