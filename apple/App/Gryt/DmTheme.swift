import Gryt
import SwiftUI

struct DmDraft: Equatable {
    let target: DmTarget
    let before: DmTheme?
    var theme: DmTheme?
    var trying = false
    // Where the sheet was, for coming back to it after a no.
    var place: CGFloat = 0
    var size = PresentationDetent.fraction(0.45)
}

extension EnvironmentValues {
    @Entry var dmLook: DmLook?
    @Entry var bubbleInk: Color?
}

private func paint(_ hex: String) -> Color { Color(uiColor: UIColor(hex: hex) ?? .gray) }

extension DmTheme {
    func look(_ scheme: ColorScheme) -> DmLook { scheme == .dark ? dark : light }
}

extension Shell {
    // What the open DM wears: the pick while the sheet is open, else its stored theme unless themes are switched off.
    var worn: DmTheme? {
        guard tab == .messages, let target = openDm else { return nil }
        if let dmDraft, dmDraft.target == target { return dmDraft.theme }
        guard showDmThemes else { return nil }
        return connections[target.host]?.conversations.first { $0.id == target.id }?.theme
    }

    func openDmThemes(_ target: DmTarget, _ theme: DmTheme?) {
        dmDraft = DmDraft(target: target, before: theme, theme: theme)
        if dmThemes.isEmpty { try? you?.send(.dmThemes) }
    }

    // The sheet steps aside and the chat wears the pick until you say yes or no.
    func tryDmTheme(_ theme: DmTheme?) {
        guard theme?.id != dmDraft?.before?.id else { return dmDraft = nil }
        dmDraft?.theme = theme
        dmDraft?.trying = true
    }

    // Only a yes is sent, since each change is a line in the chat for everybody. A no goes back to the sheet.
    func settleDmTheme(_ yes: Bool) {
        guard let draft = dmDraft else { return }
        if yes { connections[draft.target.host]?.ask(.dmThemeSet(conversationId: draft.target.id, id: draft.theme?.id)) }
        dmDraft = yes ? nil : DmDraft(target: draft.target, before: draft.before, theme: draft.before, place: draft.place, size: draft.size)
    }

    func dmArt(_ key: String, _ size: CGSize) -> UIImage? {
        let scale = UIScreen.main.scale
        let id = DmArtId(key: key, width: Int((size.width * scale).rounded()), height: Int((size.height * scale).rounded()))
        guard id.width > 0, id.height > 0 else { return nil }
        if dmPictures[id] == nil, dmAsked.insert(id).inserted {
            // Somebody else's theme comes from the server it was met on, and not at all with Low Data Mode on.
            let host = worn.flatMap { t in [t.light, t.dark].contains { $0.backdrop == key || $0.tile == key } ? openDm?.host : nil }
            try? you?.send(.dmArt(key: key, width: id.width, height: id.height, host: host, saving: host != nil && dmDraft == nil && network.currentPath.isConstrained))
        }
        return dmPictures[id]
    }

    // A screen-sized picture is about 12 MB unpacked, so only the latest few stay.
    func gotDmArt(_ id: DmArtId, _ image: UIImage) {
        dmPictures[id] = image
        guard id.fills else { return }
        dmLarge.append(id)
        if dmLarge.count > 3 {
            let old = dmLarge.removeFirst()
            dmPictures[old] = nil
            dmAsked.remove(old)
        }
    }
}

struct DmArtId: Hashable {
    let key: String
    let width: Int
    let height: Int
    // A whole screen, which takes a few frames to unpack.
    var fills: Bool { height > 1000 }
}

// The bubble shows its slice of one gradient as tall as the chat, so the colours stay put while messages scroll through them.
struct BubbleFill: View {
    let look: DmLook
    let mine: Bool

    var body: some View {
        let colours = look.sent.map(paint)
        if !mine {
            paint(look.received)
        } else if look.screen {
            GeometryReader { geo in
                let chat = geo.bounds(of: .named(DmBackdrop.space)) ?? CGRect(x: 0, y: -geo.frame(in: .global).minY, width: 0, height: UIScreen.main.bounds.height)
                LinearGradient(colors: colours, startPoint: .top, endPoint: .bottom)
                    .frame(width: geo.size.width, height: chat.height).offset(y: chat.minY)
            }
        } else {
            LinearGradient(colors: colours, startPoint: .topLeading, endPoint: .bottomTrailing)
        }
    }
}

struct Ground: View {
    let look: DmLook

    var body: some View {
        if !look.background.isEmpty { LinearGradient(colors: look.background.map(paint), startPoint: .topLeading, endPoint: .bottomTrailing) }
    }
}

// Behind the messages. Drawn at the screen's size from the top, so the keyboard coming up doesn't move it.
struct DmBackdrop: View {
    static let space = "dm-messages"
    @Environment(Shell.self) private var shell
    @Environment(\.dmLook) private var look
    let bubbles: Bool

    // What the header and the lower half of the message box cover, so a painted theme fits between them.
    private static var bars: (CGFloat, CGFloat) {
        let safe = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first?.safeAreaInsets ?? .zero
        return (safe.top + 53, safe.bottom + 29.5)
    }

    private func melt(_ color: Color, from: UnitPoint, to: UnitPoint) -> some View {
        LinearGradient(colors: [0, 0.1, 0.35, 0.7, 1].map { color.opacity($0) }, startPoint: from, endPoint: to)
    }

    var body: some View {
        if let look {
            let screen = UIScreen.main.bounds.size
            // A clear box holds the picture, which would otherwise grow past the chat.
            Color.clear.overlay(alignment: .top) { ZStack(alignment: .top) {
                Ground(look: look)
                if let picture = look.picture {
                    ServerImage(url: picture) { $0.resizable().scaledToFill() } waiting: { _ in Color.clear }
                        .frame(width: screen.width, height: screen.height).clipped()
                    paint(look.surface).opacity(look.art && !bubbles ? 0.85 : look.wash)
                } else if let key = look.backdrop {
                    let image = shell.dmArt(key, screen)
                    let (top, bottom) = look.art ? DmBackdrop.bars : (0, 0)
                    // The preview stays under the picture while that fades in.
                    ForEach([look.tile == key ? nil : look.tile.flatMap { shell.dmArt($0, CGSize(width: 100, height: 100)) }, image].compactMap(\.self), id: \.self) {
                        Image(uiImage: $0).resizable().scaledToFill().frame(width: screen.width, height: screen.height - top - bottom).clipped().padding(.top, top).transition(.opacity)
                    }
                    // Melts into the header above and the solid strip under the message box.
                    if look.art {
                        VStack(spacing: 0) {
                            melt(Theme.bg, from: .bottom, to: .top).frame(height: 56)
                            Spacer(minLength: 0)
                            melt(Theme.surface, from: .top, to: .bottom).frame(height: 96)
                        }
                        .frame(width: screen.width, height: screen.height - top - bottom).padding(.top, top)
                    }
                    // Cozy and Compact write straight on the picture, so there it stays faint.
                    if look.art, !bubbles { paint(look.surface).opacity(0.85) }
                }
            } }
            .clipped()
            .animation(.easeOut(duration: 0.2), value: look.backdrop.flatMap { shell.dmArt($0, screen) })
            .accessibilityHidden(true)
            .allowsHitTesting(false)
        }
    }
}

// A chat in its colours with its picture behind: a DM, a channel or a thread. No other screen shows the picture.
private struct ChatGround: ViewModifier {
    @Environment(Shell.self) private var shell
    @Environment(\.colorScheme) private var scheme

    func body(content: Content) -> some View {
        content
            .coordinateSpace(.named(DmBackdrop.space))
            .background { DmBackdrop(bubbles: shell.messageLayout == "bubbles").ignoresSafeArea() }
            .environment(\.dmLook, (Palette.shared.worn ?? Palette.shared.chat)?.look(scheme))
            .background(Theme.bg.ignoresSafeArea())
    }
}

// Keeps text with no bubble readable on a pattern or a picture.
private struct Pill: ViewModifier {
    @Environment(\.dmLook) private var look
    let always: Bool

    func body(content: Content) -> some View {
        if let look, let pill = look.pill, always || look.art {
            content.padding(.horizontal, 10).padding(.vertical, 2).background(paint(pill.color).opacity(pill.alpha), in: Capsule())
        } else {
            content
        }
    }
}

extension View {
    func chatGround() -> some View { modifier(ChatGround()) }
    func onPill(always: Bool = true) -> some View { modifier(Pill(always: always)) }
}

struct DmThemeSwatch: View {
    let look: DmLook?

    var body: some View {
        Group {
            if let look { LinearGradient(colors: look.sent.map(paint), startPoint: .top, endPoint: .bottom) } else { Theme.accent }
        }
        .frame(width: 16, height: 16).clipShape(Circle())
    }
}

struct DmThemeSheet: View {
    @Environment(Shell.self) private var shell
    @Environment(\.colorScheme) private var scheme
    @State private var glide = Glide()

    var body: some View {
        if shell.making != nil { ThemeMaker() } else { themes }
    }

    private func pick(_ theme: DmTheme?) {
        shell.dmDraft?.place = glide.place
        shell.tryDmTheme(theme)
    }

    private var themes: some View {
        let picked = shell.dmDraft?.theme
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 10) {
                Text(tr("Theme")).font(Theme.font(20, 700)).foregroundStyle(Theme.text)
                if shell.dmThemes.isEmpty { grid { tile(tr("Default"), nil, on: picked == nil) { pick(nil) } } }
                ForEach(shell.dmThemes) { section in
                    if let over = section.over { Text(over).font(Theme.font(16, 700)).foregroundStyle(Theme.text).padding(.top, 12) }
                    Text(section.title).font(Theme.font(13, 700)).foregroundStyle(Theme.muted).padding(.top, 6)
                    if let note = section.note { Text(note).font(Theme.font(13)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true) }
                    grid {
                        if section.id == shell.dmThemes.first?.id {
                            tile(tr("Default"), nil, on: picked == nil) { pick(nil) }
                            if let picked, picked.name == "Custom" { tile(tr("Custom"), picked.look(scheme), on: true) {} }
                            ThemeMakerTile()
                        }
                        ForEach(section.themes) { theme in
                            tile(theme.name, theme.look(scheme), on: picked?.id == theme.id) { pick(theme) }
                        }
                    }
                }
            }
            .padding(16).padding(.top, 12)
            .background { GlideFinder(glide: glide) }
        }
        .task {
            guard let y = shell.dmDraft?.place, y > 0 else { return }
            // The list is only as long as what's been drawn, so it takes a few goes.
            for _ in 0..<5 {
                try? await Task.sleep(for: .milliseconds(40))
                glide.go(to: y)
            }
        }
    }

    private func grid(@ViewBuilder _ tiles: () -> some View) -> some View { DmThemeGrid(tiles: tiles) }

    private func tile(_ name: String, _ look: DmLook?, on: Bool, pick: @escaping () -> Void) -> some View { DmThemeChoice(name: name, look: look, on: on, pick: pick) }
}

struct DmThemeGrid<Tiles: View>: View {
    @ViewBuilder let tiles: Tiles
    var body: some View { LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 12), count: 3), spacing: 16) { tiles } }
}

struct DmThemeChoice: View {
    let name: String
    let look: DmLook?
    let on: Bool
    let pick: () -> Void

    var body: some View {
        Button(action: pick) {
            VStack(alignment: .leading, spacing: 5) {
                DmThemeTile(look: look)
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(on ? Theme.text : Theme.border, lineWidth: on ? 2.5 : 1))
                    .overlay(alignment: .topTrailing) {
                        if on { IconView(.checkBold, size: 11, color: Theme.bg).frame(width: 18, height: 18).background(Theme.text, in: Circle()).padding(6) }
                    }
                Text(name).font(Theme.font(12, on ? 700 : 500)).foregroundStyle(Theme.text).lineLimit(1)
            }
        }
        .buttonStyle(PressScale())
        .accessibilityLabel(name)
        .accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
    }
}

// While a theme is tried on, the chat shrinks to a picture of itself that can't be used.
struct ThemeTrial: ViewModifier {
    let on: Bool
    let name: String

    // Off, it cuts nothing: the chat's ground runs past the safe area.
    private struct Card: Shape {
        let on: Bool
        func path(in rect: CGRect) -> Path { on ? RoundedRectangle(cornerRadius: 40).path(in: rect) : Path(rect.insetBy(dx: -300, dy: -300)) }
    }

    func body(content: Content) -> some View {
        content
            .allowsHitTesting(!on).accessibilityHidden(on)
            .clipShape(Card(on: on))
            .overlay { if on { RoundedRectangle(cornerRadius: 40).strokeBorder(Theme.unworn { Theme.border }, lineWidth: 2) } }
            .scaleEffect(on ? 0.78 : 1)
            .background { if on { Theme.unworn { Theme.bg }.ignoresSafeArea() } }
            .overlay(alignment: .top) {
                if on {
                    VStack(spacing: 2) {
                        Text(tr("Theme preview")).font(Theme.font(13, 600)).foregroundStyle(Theme.unworn { Theme.muted })
                        Text(name).font(Theme.font(20, 700)).foregroundStyle(Theme.unworn { Theme.text })
                    }
                    .padding(.top, 12).accessibilityElement(children: .combine).accessibilityAddTraits(.isHeader)
                }
            }
            .overlay(alignment: .bottom) { if on { DmThemeAsk() } }
            .animation(.spring(duration: 0.35), value: on)
            .onChange(of: on) { _, on in if on { UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) } }
    }
}

struct DmThemeAsk: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        HStack(spacing: 8) {
            Text(tr("Use this theme?")).font(Theme.font(16, 700)).foregroundStyle(Theme.text).frame(maxWidth: .infinity, alignment: .leading)
            GrytButton(title: tr("No"), tone: .neutral) { shell.settleDmTheme(false) }
            GrytButton(title: tr("Yes")) { shell.settleDmTheme(true) }
        }
        .padding(.leading, 20).padding(8)
        .background(Theme.surface, in: Capsule()).overlay(Capsule().strokeBorder(Theme.border))
        .padding(.horizontal, 12).padding(.bottom, 8)
    }
}

private struct DmThemeTile: View {
    @Environment(Shell.self) private var shell
    let look: DmLook?

    var body: some View {
        GeometryReader { geo in
            ZStack {
                if let look {
                    Ground(look: look)
                    if let picture = look.picture {
                        ServerImage(url: picture) { $0.resizable().scaledToFill() } waiting: { _ in Color.clear }.frame(width: geo.size.width, height: geo.size.height).clipped()
                    } else if let key = look.tile, let image = shell.dmArt(key, geo.size) { Image(uiImage: image).resizable().scaledToFill().frame(width: geo.size.width, height: geo.size.height).clipped() }
                }
                // A picture speaks for itself; a theme that's only colours needs bubbles to show them.
                if look?.art != true { chat(geo.size) }
            }
            .frame(width: geo.size.width, height: geo.size.height)
        }
        .aspectRatio(0.6, contentMode: .fit)
        .background(Theme.unworn { Theme.bg })
        .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
    }

    // A small chat without words: whose bubble, how wide, and whether it starts a new group. The desktop draws the same one.
    private static let bubbles: [(mine: Bool, wide: CGFloat, apart: Bool)] = [
        (false, 0.58, false), (false, 0.4, false), (true, 0.62, true), (true, 0.46, false), (false, 0.5, true),
        (true, 0.66, true), (true, 0.52, false), (true, 0.36, false), (false, 0.44, true),
    ]

    private func chat(_ size: CGSize) -> some View {
        Canvas { ctx, _ in
            let own = look?.sent.map(paint) ?? [Theme.unworn { Theme.accent }.opacity(0.4)]
            let theirs = look.map { paint($0.received) } ?? Theme.unworn { Theme.surfaceRaised }
            var y = size.height * 0.06
            for b in Self.bubbles {
                y += size.height * (b.apart ? 0.04 : 0.018)
                let wide = size.width * 0.88 * b.wide
                let box = CGRect(x: b.mine ? size.width * 0.94 - wide : size.width * 0.06, y: y, width: wide, height: size.height * 0.07)
                y = box.maxY
                // One gradient runs down the whole chat, so each bubble shows the part it sits on.
                let run = look?.screen == true ? CGRect(origin: .zero, size: size) : box
                ctx.fill(Path(roundedRect: box, cornerRadius: box.height / 2), with: b.mine ? .linearGradient(Gradient(colors: own), startPoint: run.origin, endPoint: CGPoint(x: look?.screen == true ? 0 : run.maxX, y: run.maxY)) : .color(theirs))
            }
        }
    }
}
