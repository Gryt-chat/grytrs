import Gryt
import SwiftUI

struct ThemeEditorScreen: View {
    @Environment(Shell.self) private var shell
    @Environment(\.colorScheme) private var scheme
    @State private var field: ThemeEditor.Row?

    private var appearance: String {
        shell.appearance == "system" ? (scheme == .light ? "light" : "dark") : shell.appearance
    }

    var body: some View {
        VStack(spacing: 0) {
            YouHeader(title: tr("Edit colours"))
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let editor = shell.themeEditor {
                        Text(editor.appearance == "dark" ? trf("Editing the dark half of {name}. A change here saves right away.", ["name": editor.name]) : trf("Editing the light half of {name}. A change here saves right away.", ["name": editor.name]))
                            .font(Theme.font(15)).foregroundStyle(Theme.muted).lineSpacing(4)
                        ForEach(editor.groups, id: \.title) { group in
                            VStack(alignment: .leading, spacing: 8) {
                                Text(group.title.uppercased()).font(Theme.font(13, 700)).tracking(0.4).foregroundStyle(Theme.muted)
                                VStack(spacing: 0) {
                                    ForEach(Array(group.rows.enumerated()), id: \.element.id) { index, row in
                                        if index > 0 { Theme.border.frame(height: 1) }
                                        ColourRow(row: row) { field = row }
                                    }
                                }
                                .padding(.horizontal, 12)
                                .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                                .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                            }
                        }
                    }
                }
                .padding(16)
                .padding(.bottom, TabBar.space + 40)
            }
        }
        .background(Theme.bg.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .onAppear { shell.openThemeEditor(appearance) }
        .sheet(item: $field) { row in
            ColourSheet(label: row.label, value: row.value) { shell.editColour(row, $0, appearance: appearance) }
        }
    }
}

private struct ColourRow: View {
    let row: ThemeEditor.Row
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Swatch(hex: row.value, size: 28)
                Text(row.label).font(Theme.font(15, 500)).foregroundStyle(Theme.text)
                Spacer(minLength: 0)
                Text(row.value ?? "").font(.system(size: 13, design: .monospaced)).foregroundStyle(Theme.muted)
            }
            .padding(.vertical, 12)
            .contentShape(Rectangle())
        }
        .buttonStyle(PressScale())
        .accessibilityLabel(trf("{label}, colour picker", ["label": row.label]))
    }
}

private struct Swatch: View {
    let hex: String?
    let size: CGFloat

    var body: some View {
        RoundedRectangle(cornerRadius: 6)
            .fill(Color(uiColor: hex.flatMap(UIColor.init(hex:)) ?? .clear))
            .frame(width: size, height: size)
            .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Theme.border))
    }
}

struct ColourSheet: View {
    let label: String
    let value: String?
    let set: (String) -> Void
    @State private var hsv = HSV(h: 0, s: 0, v: 0)
    @State private var text = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(label).font(Theme.font(19, 700)).foregroundStyle(Theme.text)
            SvSquare(hsv: $hsv, moved: { text = hsv.hex }, done: commit)
            HueStrip(hsv: $hsv, moved: { text = hsv.hex }, done: commit)
            HStack(spacing: 12) {
                Swatch(hex: hsv.hex, size: 36)
                TextField("", text: $text)
                    .font(.system(size: 15, design: .monospaced))
                    .foregroundStyle(Theme.text)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .padding(10)
                    .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                    .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
                    .accessibilityLabel(tr("Hex value"))
                    .onChange(of: text) {
                        guard let typed = HSV(hex: text), typed.hex != hsv.hex else { return }
                        hsv = typed
                        commit()
                    }
            }
            Spacer(minLength: 0)
        }
        .padding(20).padding(.top, 8)
        .sheetLook([.medium])
        .onAppear {
            hsv = HSV(hex: value ?? "") ?? hsv
            text = hsv.hex
        }
    }

    private func commit() { set(hsv.hex) }
}

private struct SvSquare: View {
    @Binding var hsv: HSV
    let moved: () -> Void
    let done: () -> Void

    var body: some View {
        GeometryReader { geo in
            ZStack {
                Color(hue: hsv.h, saturation: 1, brightness: 1)
                LinearGradient(colors: [.white, .white.opacity(0)], startPoint: .leading, endPoint: .trailing)
                LinearGradient(colors: [.black.opacity(0), .black], startPoint: .top, endPoint: .bottom)
                Thumb().position(x: hsv.s * geo.size.width, y: (1 - hsv.v) * geo.size.height)
            }
            .clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { g in
                    hsv.s = unit(g.location.x / geo.size.width)
                    hsv.v = 1 - unit(g.location.y / geo.size.height)
                    moved()
                }
                .onEnded { _ in done() })
        }
        .frame(height: 160)
        .accessibilityLabel(tr("Saturation and brightness"))
    }
}

private struct HueStrip: View {
    @Binding var hsv: HSV
    let moved: () -> Void
    let done: () -> Void

    var body: some View {
        GeometryReader { geo in
            ZStack {
                LinearGradient(colors: stride(from: 0.0, through: 1.0, by: 1.0 / 6).map { Color(hue: $0, saturation: 1, brightness: 1) }, startPoint: .leading, endPoint: .trailing)
                Thumb().position(x: hsv.h * geo.size.width, y: geo.size.height / 2)
            }
            .clipShape(Capsule())
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { g in
                    hsv.h = min(unit(g.location.x / geo.size.width), 0.9999)
                    moved()
                }
                .onEnded { _ in done() })
        }
        .frame(height: 28)
        .accessibilityLabel(tr("Hue"))
    }
}

private struct Thumb: View {
    var body: some View {
        Circle().strokeBorder(.white, lineWidth: 3).frame(width: 22, height: 22).shadow(color: .black.opacity(0.4), radius: 2)
    }
}

private func unit(_ x: CGFloat) -> CGFloat { min(max(x, 0), 1) }

/// Hue, saturation and value all in 0...1, the way UIColor takes them.
struct HSV: Equatable {
    var h: CGFloat
    var s: CGFloat
    var v: CGFloat

    init(h: CGFloat, s: CGFloat, v: CGFloat) {
        (self.h, self.s, self.v) = (h, s, v)
    }

    init?(hex: String) {
        var t = hex.trimmingCharacters(in: .whitespaces).lowercased()
        if !t.hasPrefix("#") { t = "#" + t }
        if t.count == 4 { t = "#" + t.dropFirst().map { "\($0)\($0)" }.joined() }
        guard let colour = UIColor(hex: t) else { return nil }
        var (h, s, v, a): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
        colour.getHue(&h, saturation: &s, brightness: &v, alpha: &a)
        self.init(h: h, s: s, v: v)
    }

    var hex: String {
        var (r, g, b, a): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
        UIColor(hue: h, saturation: s, brightness: v, alpha: 1).getRed(&r, green: &g, blue: &b, alpha: &a)
        return String(format: "#%02x%02x%02x", Int((r * 255).rounded()), Int((g * 255).rounded()), Int((b * 255).rounded()))
    }
}
