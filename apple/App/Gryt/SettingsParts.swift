import Gryt
import SwiftUI

struct SettingsLabel: View {
    let text: String
    var value = ""

    var body: some View {
        HStack {
            Text(text).font(Theme.font(13, 600)).foregroundStyle(Theme.text)
            Spacer(minLength: 0)
            if !value.isEmpty { Text(value).font(Theme.font(13)).monospacedDigit().foregroundStyle(Theme.muted) }
        }
    }
}

private struct Tick: View {
    var body: some View {
        IconView(.checkBold, size: 12, color: Theme.onAccent).frame(width: 22, height: 22).background(Theme.accent, in: Circle())
            .overlay(Circle().strokeBorder(Theme.bg, lineWidth: 2))
    }
}

struct SettingsChips: View {
    let part: SettingsForm.Part
    let pick: (String) -> Void

    var body: some View {
        ScrollViewReader { scroll in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(part.options ?? [], id: \.value) { o in
                        let on = o.value == part.value
                        Button { pick(o.value) } label: {
                            HStack(spacing: 8) {
                                if let glyph = o.glyph { IconShape(data: glyph).fill(on ? Theme.onAccent : Theme.muted).frame(width: 18, height: 18) }
                                Text(o.label).font(Theme.font(14, 600)).foregroundStyle(on ? Theme.onAccent : Theme.muted)
                            }
                            .padding(.horizontal, 16).frame(minHeight: 44)
                            .background(on ? Theme.accent : Theme.surface, in: Capsule())
                        }
                        .buttonStyle(PressScale()).accessibilityAddTraits(on ? .isSelected : []).id(o.value)
                    }
                }
            }
            .scrollClipDisabled()
            .onAppear { scroll.scrollTo(part.value, anchor: .center) }
        }
    }
}

struct SettingsTiles: View {
    let connection: ServerConnection
    let part: SettingsForm.Part
    let pick: (String) -> Void
    @State private var more = false

    var body: some View {
        let options = part.options ?? []
        VStack(alignment: .leading, spacing: 8) {
            if let label = part.label, options.contains(where: { $0.emoji != nil }) { SettingsLabel(text: label) }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: part.columns ?? 3), spacing: 8) {
                ForEach(options, id: \.value) { tile($0) }
                if part.more != nil {
                    Button { connection.ask(.emojiPicker); more = true } label: { box(on: false) { IconView(.plusBold, size: 18, color: Theme.text) } }
                        .buttonStyle(PressScale()).accessibilityLabel("More emoji")
                }
            }
        }
        .sheet(isPresented: $more) { EmojiPicker(connection: connection, title: msg("Emoji"), pick: pick) }
    }

    private func box(on: Bool, @ViewBuilder _ inside: () -> some View) -> some View {
        RoundedRectangle(cornerRadius: Theme.radiusMd).fill(on ? Theme.accent : Theme.surfaceRaised).aspectRatio(1, contentMode: .fit).overlay { inside() }
    }

    private func tile(_ o: SettingsForm.Option) -> some View {
        let on = o.value == part.value
        return Button { pick(o.value) } label: {
            if let glyph = o.glyph {
                box(on: on) { IconShape(data: glyph).fill(on ? Theme.onAccent : Theme.text).frame(width: 22, height: 22) }
            } else if let emoji = o.emoji {
                box(on: on) { EmojiGlyph(src: emoji, size: 22, picture: connection.emojiPicture(emoji)) }
            } else {
                VStack(spacing: 4) {
                    SettingsArt(png: o.png, picture: o.picture)
                        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
                        .overlay { if on { RoundedRectangle(cornerRadius: Theme.radiusMd + 3).strokeBorder(Theme.accent, lineWidth: 2).padding(-4) } }
                        .overlay(alignment: .topTrailing) { if on { Tick().offset(x: 6, y: -6) } }
                    Text(o.label).font(Theme.font(12)).foregroundStyle(on ? Theme.text : Theme.muted).lineLimit(1)
                }
                .padding(4)
            }
        }
        .buttonStyle(PressScale()).accessibilityLabel(o.label).accessibilityAddTraits(on ? .isSelected : [])
    }
}

private struct SettingsArt: View {
    let png: String?
    let picture: String?
    @State private var drawn: UIImage?

    var body: some View {
        Color.clear.overlay {
            if let drawn {
                Image(uiImage: drawn).resizable().scaledToFill()
            } else if let url = picture.flatMap(URL.init(string:)) {
                ServerImage(url: url) { $0.resizable().scaledToFill() } waiting: { _ in Theme.surfaceRaised }
            }
        }
        .aspectRatio(png == nil ? 1 : 110 / 68, contentMode: .fit)
        .task(id: png) { drawn = png.flatMap { Data(base64Encoded: $0) }.flatMap(UIImage.init(data:)) }
    }
}

struct SettingsColours: View {
    let part: SettingsForm.Part
    let pick: (String) -> Void
    @State private var choosing = false

    var body: some View {
        let options = part.options ?? [], value = part.value ?? ""
        let own = !value.isEmpty && !options.contains { $0.value == value }
        VStack(alignment: .leading, spacing: 10) {
            if let label = part.label, !label.isEmpty { SettingsLabel(text: label) }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 0), count: 6), spacing: 10) {
                if let none = part.none { dot(none, fill: Theme.surfaceHover, on: value.isEmpty, icon: .xBold) { pick("") } }
                ForEach(options, id: \.value) { o in dot(o.label, fill: Color(hexed: o.value) ?? .clear, on: o.value == value) { pick(o.value) } }
                dot("Any other colour", fill: own ? Color(hexed: value) ?? Theme.surfaceHover : Theme.surfaceHover, on: own, icon: own ? nil : .plusBold) { choosing = true }
            }
        }
        .sheet(isPresented: $choosing) { ColourSheet(label: part.label.flatMap { $0.isEmpty ? nil : $0 } ?? "Colour", value: value.isEmpty ? options.first?.value : value, set: pick) }
    }

    private func dot(_ label: String, fill: Color, on: Bool, icon: Icon? = nil, act: @escaping () -> Void) -> some View {
        Button(action: act) {
            Circle().fill(fill).frame(width: 38, height: 38)
                .overlay { if let icon { IconView(icon, size: 15, color: Theme.text) } else if on { IconView(.checkBold, size: 15, color: .black) } }
                .overlay { if on { Circle().strokeBorder(Theme.text, lineWidth: 2).padding(-4) } }
                .frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .buttonStyle(PressScale()).accessibilityLabel(label).accessibilityAddTraits(on ? .isSelected : [])
    }
}

// Shows its number while it's dragged and is sent when it's let go.
struct SettingsRange: View {
    let part: SettingsForm.Part
    let set: (String) -> Void
    @State private var dragged: Double?

    var body: some View {
        let value = dragged ?? Double(part.value ?? "") ?? 0
        VStack(spacing: 4) {
            SettingsLabel(text: part.label ?? "", value: "\(Int(value))\(part.unit ?? "")")
            Slider(value: Binding(get: { value }, set: { dragged = $0 }), in: Double(part.min ?? 0) ... Double(part.max ?? 100), step: Double(part.step ?? 1)) { on in
                if !on, let dragged { set("\(Int(dragged))") }
            }
            .tint(Theme.accent).accessibilityLabel(part.label ?? "")
        }
        .onChange(of: part.value) { dragged = nil }
    }
}

struct SettingsLink: View {
    let part: SettingsForm.Part
    let act: () -> Void

    var body: some View {
        Button(action: act) {
            HStack(spacing: 12) {
                if let emoji = part.emoji { EmojiGlyph(src: emoji, size: 20) }
                if let picture = part.picture { SettingsArt(png: nil, picture: picture).frame(width: 40, height: 40).clipShape(RoundedRectangle(cornerRadius: 10)) }
                VStack(alignment: .leading, spacing: 2) {
                    Text(part.label ?? "").font(Theme.font(15, 600)).foregroundStyle(Theme.text).lineLimit(1)
                    if let text = part.text { Text(text).font(Theme.font(12)).foregroundStyle(Theme.muted) }
                }
                Spacer(minLength: 0)
                if let dot = Color(hexed: part.dot) { Circle().fill(dot).frame(width: 12, height: 12) }
                IconView(.caretRightBold, size: 14, color: Theme.muted)
            }
            .frame(minHeight: 36).contentShape(Rectangle())
        }
        .buttonStyle(RowPress())
    }
}

struct SettingsPreview: View {
    @Environment(Shell.self) private var shell
    let connection: ServerConnection
    let preview: SettingsForm.Preview

    var body: some View {
        let channel = connection.channels.first { $0.id == preview.id }
        switch preview.kind {
        case "channels":
            AdminCard { ForEach(around, id: \.id) { c in
                HStack(spacing: 12) {
                    ChannelGlyph(channel: c, size: 20)
                    EmojiText(c.name, size: 15).font(Theme.font(15, c.id == preview.id ? 600 : 400)).foregroundStyle(c.id == preview.id ? Theme.text : Theme.muted)
                }
            } }
        case "poster":
            if let channel, let server = shell.server {
                Group {
                    if let poster = connection.poster(channel) { PosterView(channel: channel, poster: poster, connection: connection).padding(.horizontal, -16).padding(.bottom, -16) } else {
                        Text(preview.text ?? "").font(Theme.font(14)).foregroundStyle(Theme.muted).frame(maxWidth: .infinity, minHeight: 60)
                    }
                }
                .modifier(AskPoster(channel: channel, server: server, connection: connection))
            }
        default: EmptyView()
        }
    }

    // The channel between its neighbours, the way the list has it.
    private var around: [Channel] {
        guard let at = connection.channels.firstIndex(where: { $0.id == preview.id }) else { return [] }
        let from = max(0, min(at - 1, connection.channels.count - 3))
        return Array(connection.channels[from ..< min(from + 3, connection.channels.count)])
    }
}
