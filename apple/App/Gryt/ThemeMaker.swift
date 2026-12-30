import Gryt
import PhotosUI
import SwiftUI

struct ThemeHalf {
    let file: URL
    let small: Data
    let shown: UIImage
    var made = false
}

struct ThemeMaking {
    var light: ThemeHalf?
    var dark: ThemeHalf?
    var leads: [[String]] = []
    var pick = 0
    var busy = false

    subscript(_ mode: ColorScheme) -> ThemeHalf? {
        get { mode == .dark ? dark : light }
        set { if mode == .dark { dark = newValue } else { light = newValue } }
    }

    var pair: ThemePair? {
        guard let light, let dark else { return nil }
        return ThemePair(light: light.small, dark: dark.small, lightPath: light.file.path, darkPath: dark.file.path)
    }
}

private let looked = 64
private let turnedSide = 1200

private func rgba(_ image: CGImage, _ side: Int) -> Data? {
    var bytes = Data(count: side * side * 4)
    let drawn = bytes.withUnsafeMutableBytes { raw -> Bool in
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(data: raw.baseAddress, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return false }
        context.interpolationQuality = .high
        context.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
        return true
    }
    return drawn ? bytes : nil
}

private func unpacked(_ rgba: Data, _ side: Int) -> UIImage? {
    guard let provider = CGDataProvider(data: rgba as CFData), let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
    return CGImage(width: side, height: side, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: side * 4, space: space,
                   bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue), provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent).map { UIImage(cgImage: $0) }
}

// The middle square, drawn upright and as large as a screen needs.
private func half(_ image: UIImage, made: Bool = false) -> ThemeHalf? {
    let side = min(image.size.width, image.size.height)
    let out = min(side * image.scale, 2560)
    guard out >= 1 else { return nil }
    let format = UIGraphicsImageRendererFormat()
    (format.scale, format.opaque) = (1, true)
    let k = out / side
    let square = UIGraphicsImageRenderer(size: CGSize(width: out, height: out), format: format).image { _ in
        image.draw(in: CGRect(x: (side - image.size.width) / 2 * k, y: (side - image.size.height) / 2 * k, width: image.size.width * k, height: image.size.height * k))
    }
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).jpg")
    guard let cg = square.cgImage, let small = rgba(cg, looked), (try? square.jpegData(compressionQuality: 0.92)?.write(to: file)) != nil else { return nil }
    return ThemeHalf(file: file, small: small, shown: square, made: made)
}

extension Shell {
    func addThemePicture(_ item: PhotosPickerItem, _ mode: ColorScheme) {
        guard making?.busy == false else { return }
        making?.busy = true
        Task {
            let data = try? await item.loadTransferable(type: Data.self)
            let new = await Task.detached { data.flatMap(UIImage.init(data:)).flatMap { half($0) } }.value
            guard let new else {
                making?.busy = false
                return show(tr("That picture couldn\u{2019}t be read."))
            }
            making?[mode] = new
            making?.pick = 0
            let other: ColorScheme = mode == .dark ? .light : .dark
            guard making?[other]?.made ?? true else { return lookAtTheme() }
            let raw = FileManager.default.temporaryDirectory.appendingPathComponent("\(other == .dark ? "dark" : "light")-\(UUID().uuidString)")
            let written = await Task.detached { new.shown.cgImage.flatMap { rgba($0, turnedSide) }.map { (try? $0.write(to: raw)) != nil } ?? false }.value
            if written { try? you?.send(.themeTurn(path: raw.path, dark: other == .dark)) } else { making?.busy = false }
        }
    }

    // The missing picture came back made from the other one.
    func themeTurned(_ path: String, _ ok: Bool) {
        let file = URL(fileURLWithPath: path)
        let mode: ColorScheme = file.lastPathComponent.hasPrefix("dark") ? .dark : .light
        Task {
            let new = await Task.detached { () -> ThemeHalf? in
                defer { try? FileManager.default.removeItem(at: file) }
                return ok ? (try? Data(contentsOf: file)).flatMap { unpacked($0, turnedSide) }.flatMap { half($0, made: true) } : nil
            }.value
            making?[mode] = new
            lookAtTheme()
        }
    }

    func lookAtTheme() {
        making?.busy = false
        guard let making, let pair = making.pair else { return }
        try? you?.send(.themeMake(pair, pick: making.pick))
    }

    // The chat behind the sheet wears it straight away, with the pictures still only on this phone.
    func themeMade(_ theme: DmTheme?, _ leads: [[String]], _ error: String?) {
        guard making != nil else { return }
        if let error { return show(error) }
        making?.leads = leads
        dmDraft?.theme = theme
    }

    func wearTheme() {
        guard let making, !making.busy, let draft = dmDraft else { return }
        guard let pair = making.pair else { return show(tr("Add a picture first")) }
        self.making?.busy = true
        connections[draft.target.host]?.ask(.themeWear(conversationId: draft.target.id, pair, pick: making.pick))
    }

    func themeWorn(_ error: String?) {
        making?.busy = false
        if let error { show(error) } else { dmDraft = nil }
    }

    func stopMaking() {
        making = nil
        dmDraft?.theme = dmDraft?.before
    }
}

struct ThemeMakerTile: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        Button { shell.making = ThemeMaking() } label: {
            VStack(alignment: .leading, spacing: 5) {
                RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.muted, style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                    .aspectRatio(0.6, contentMode: .fit).overlay { IconView(.imageFill, size: 24, color: Theme.muted) }.contentShape(Rectangle())
                Text(tr("Pictures")).font(Theme.font(12, 500)).foregroundStyle(Theme.text).lineLimit(1)
            }
        }
        .buttonStyle(PressScale())
        .accessibilityLabel(tr("Make a theme from pictures"))
    }
}

struct ThemeMaker: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        let making = shell.making ?? ThemeMaking()
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HStack(spacing: 10) {
                    Button { shell.stopMaking() } label: { IconView(.caretLeftBold, size: 18, color: Theme.text).frame(width: 36, height: 36).background(Theme.surfaceRaised, in: Circle()) }.accessibilityLabel(tr("Back"))
                    Text(tr("Make a theme")).font(Theme.font(20, 700)).foregroundStyle(Theme.text)
                }
                HStack(spacing: 12) {
                    ThemeWell(label: tr("Light picture"), mode: .light, half: making.light)
                    ThemeWell(label: tr("Dark picture"), mode: .dark, half: making.dark)
                }
                HStack(spacing: 6) {
                    if making.leads.isEmpty { note(tr("One picture is enough. The other one is made from it.")) }
                    ForEach(Array(making.leads.enumerated()), id: \.offset) { at, lead in dot(lead, at, on: at == making.pick) }
                    Spacer(minLength: 0)
                    GrytButton(title: making.busy ? tr("One moment\u{2026}") : tr("Use this theme")) { shell.wearTheme() }
                }
                Rectangle().fill(Theme.border).frame(height: 1)
                HStack {
                    Text(tr("Let an AI draw them")).font(Theme.font(15, 700)).foregroundStyle(Theme.text)
                    Spacer()
                    GrytButton(title: tr("Copy prompt"), tone: .neutral, size: .small, icon: .copy) {
                        UIPasteboard.general.string = shell.themePrompt
                        shell.show(tr("Copied"))
                    }
                }
                note(tr("Paste the prompt into an image generator and add what it should show. You get a day and a night picture to put here."))
                note(tr("Theme pictures aren\u{2019}t end-to-end encrypted."))
            }
            .padding(16).padding(.top, 8)
        }
        .background(Theme.surface.ignoresSafeArea())
    }

    private func note(_ text: String) -> some View { Text(text).font(Theme.font(13)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true) }

    // Half in each mode's colour, since the light and the dark app get their own.
    private func dot(_ lead: [String], _ at: Int, on: Bool) -> some View {
        Button {
            shell.making?.pick = at
            shell.lookAtTheme()
        } label: {
            HStack(spacing: 0) { ForEach(lead, id: \.self) { Color(uiColor: UIColor(hex: $0) ?? .gray) } }
                .frame(width: 34, height: 34).clipShape(Circle()).padding(3)
                .overlay(Circle().strokeBorder(on ? Theme.text : .clear, lineWidth: 2)).frame(width: 44, height: 44)
        }
        .accessibilityLabel(trf("Colour {number}", ["number": at + 1]))
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

private struct ThemeWell: View {
    @Environment(Shell.self) private var shell
    let label: String
    let mode: ColorScheme
    let half: ThemeHalf?
    @State private var picked: PhotosPickerItem?

    var body: some View {
        PhotosPicker(selection: $picked, matching: .images, preferredItemEncoding: .compatible) {
            VStack(alignment: .leading, spacing: 6) {
                Text(label).font(Theme.font(13, 700)).foregroundStyle(Theme.text)
                RoundedRectangle(cornerRadius: Theme.radiusMd).fill(Theme.surfaceRaised).aspectRatio(1, contentMode: .fit)
                    .overlay { if let half { Image(uiImage: half.shown).resizable().scaledToFill() } else { IconView(.imageFill, size: 24, color: Theme.muted) } }
                    .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(half == nil ? Theme.muted : Theme.border, style: StrokeStyle(lineWidth: 1, dash: half == nil ? [4, 3] : [])))
                    .overlay(alignment: .bottomLeading) {
                        if half?.made == true { Text(tr("Made for you")).font(Theme.font(12)).foregroundStyle(.white).padding(.horizontal, 10).padding(.vertical, 3).background(.black.opacity(0.7), in: Capsule()).padding(8) }
                    }
            }
        }
        .accessibilityLabel(mode == .dark ? tr("Choose the dark picture") : tr("Choose the light picture"))
        .onChange(of: picked) {
            guard let item = picked else { return }
            picked = nil
            shell.addThemePicture(item, mode)
        }
    }
}
