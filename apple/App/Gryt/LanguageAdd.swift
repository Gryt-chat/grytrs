import Gryt
import SwiftUI

struct LanguageAdd: View {
    @Environment(Shell.self) private var shell
    @State private var query = ""

    fileprivate static let guide = URL(string: "https://github.com/Gryt-chat/languages")!

    // The phone's own language first, then by name.
    private var found: [LanguageOffer] {
        let typed = query.trimmingCharacters(in: .whitespaces).lowercased()
        let place = { (o: LanguageOffer) in (o.code == Lang.spoken ? 0 : 1, o.english.lowercased()) }
        return shell.languageOffers.filter { o in typed.isEmpty || [o.name, o.english, o.code].contains { $0.lowercased().contains(typed) } }.sorted { place($0) < place($1) }
    }

    var body: some View {
        // Read here so the texts change with the language.
        let _ = shell.languageCame
        let found = found
        VStack(alignment: .leading, spacing: 0) {
            Text(tr("Add a language")).font(Theme.font(21, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader).padding(.horizontal, 20)
            SearchPill(text: $query, label: tr("Search languages")).padding(.horizontal, 20).padding(.top, 16).padding(.bottom, 12)
            if found.isEmpty {
                nothing
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 2) {
                        let ready = found.filter { $0.state != .wanted }, wanted = found.filter { $0.state == .wanted }
                        ForEach(ready, id: \.code) { LanguageRow(offer: $0) }
                        if !wanted.isEmpty {
                            Text(tr("Needs translators")).font(Theme.font(13, 600)).foregroundStyle(Theme.muted).accessibilityAddTraits(.isHeader)
                                .padding(.horizontal, 12).padding(.top, ready.isEmpty ? 4 : 16).padding(.bottom, 4)
                        }
                        ForEach(wanted, id: \.code) { LanguageRow(offer: $0) }
                    }
                    .padding(.horizontal, 8)
                }
                // A new search starts at the top of its list.
                .id(query)
                .scrollDismissesKeyboard(.interactively)
                Theme.border.frame(height: 1).padding(.horizontal, 20)
                HStack(spacing: 6) {
                    Text(tr("Yours isn't here?")).font(Theme.font(14)).foregroundStyle(Theme.muted)
                    help(tr("Help translate Gryt"))
                }
                .padding(.horizontal, 20).padding(.vertical, 6)
            }
        }
        .padding(.top, 28)
        .sheetLook([.large])
        .onAppear { shell.speak() }
    }

    private var nothing: some View {
        VStack(spacing: 16) {
            Image(uiImage: UIImage(named: "logo") ?? UIImage()).resizable().frame(width: 72, height: 72).clipShape(Circle()).accessibilityHidden(true)
            VStack(spacing: 0) {
                Text(tr("Not translated yet")).font(Theme.font(16, 600)).foregroundStyle(Theme.text)
                help(tr("Be the one who translates it"))
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func help(_ label: String) -> some View {
        Link(destination: Self.guide) {
            Text(label).font(Theme.font(14)).foregroundStyle(Theme.accentText).underline().frame(minHeight: 44).contentShape(Rectangle())
        }
    }
}

private struct LanguageRow: View {
    @Environment(Shell.self) private var shell
    @Environment(\.openURL) private var openURL
    let offer: LanguageOffer

    private var wanted: Bool { offer.state == .wanted }
    private var used: Bool { Lang.code == offer.code }

    var body: some View {
        Button { if wanted { openURL(LanguageAdd.guide) } else { shell.language = offer.code } } label: {
            HStack(spacing: 12) {
                hello
                VStack(alignment: .leading, spacing: 2) {
                    Text(offer.name).font(Theme.font(16, 600)).foregroundStyle(Theme.text).lineLimit(1)
                    under
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if offer.state == .here {
                    Color.clear.frame(width: 44, height: 44)
                } else if !wanted {
                    Text(offer.state == .getting ? trf("{percent}%", ["percent": offer.percent ?? 0]) : offer.size).font(Theme.font(13)).foregroundStyle(Theme.muted).monospacedDigit().fixedSize()
                }
                glyph
            }
            .padding(.horizontal, 12).padding(.vertical, 8).frame(minHeight: 64)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowPress()).clipShape(RoundedRectangle(cornerRadius: Theme.radiusMd))
        .accessibilityLabel(offer.state == .here ? trf("Use {language}", ["language": offer.name]) : wanted ? trf("Help translate Gryt into {language}", ["language": offer.english]) : trf("Download {language}, {size}", ["language": offer.name, "size": offer.size]))
        .accessibilityValue(offer.state == .getting ? trf("{percent}%", ["percent": offer.percent ?? 0]) : "")
        .accessibilityAddTraits(used ? .isSelected : [])
        .overlay(alignment: .trailing) {
            if offer.state == .here {
                Button { shell.removeLanguage(offer.code) } label: {
                    IconView(.trashFill, size: 20, color: Theme.muted).frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .buttonStyle(PressScale()).accessibilityLabel(trf("Delete {language}", ["language": offer.name]))
                .padding(.trailing, 48)
            }
        }
    }

    // A chat bubble from the language itself. It's yours, and coloured like yours, once you use it.
    private var hello: some View {
        let mine = used || (shell.language == offer.code && offer.state == .getting)
        return Text(offer.hello.isEmpty ? offer.code : offer.hello)
            .font(Theme.font(14, 600)).foregroundStyle(mine ? Theme.onAccent : wanted ? Theme.muted : Theme.text).lineLimit(1).minimumScaleFactor(0.7)
            .padding(.horizontal, 6).frame(width: 72, height: 36)
            .background(mine ? Theme.accent : wanted ? Theme.surfaceRaised : Theme.surfaceHover, in: UnevenRoundedRectangle(topLeadingRadius: 16, bottomLeadingRadius: mine ? 16 : 4, bottomTrailingRadius: mine ? 4 : 16, topTrailingRadius: 16))
    }

    @ViewBuilder private var under: some View {
        switch offer.state {
        case .getting:
            GeometryReader { g in
                Capsule().fill(Theme.surfaceHover)
                    .overlay(alignment: .leading) { Capsule().fill(Theme.accent).frame(width: g.size.width * CGFloat(max(offer.percent ?? 0, 3)) / 100) }
            }
            .frame(height: 6).padding(.vertical, 6)
        case .failed: line(tr("Couldn't download it. Try again."), Theme.dangerText)
        default:
            if used { line(trf("{language} · In use", ["language": offer.english]), Theme.accentText) }
            else { line(offer.done < 100 ? trf("{language} · {percent}% translated", ["language": offer.english, "percent": offer.done]) : offer.english, Theme.muted) }
        }
    }

    private func line(_ text: String, _ colour: Color) -> some View {
        Text(text).font(Theme.font(13)).foregroundStyle(colour).multilineTextAlignment(.leading).lineLimit(2)
    }

    private var glyph: some View {
        let (icon, colour): (Icon, Color) = switch offer.state {
        case .here: (.checkCircleFill, Theme.success)
        case .getting: (.arrowCircleDownFill, Theme.accentText)
        case .failed: (.warningCircleFill, Theme.dangerText)
        case .wanted: (.arrowCircleUpRightFill, Theme.muted)
        case .away: (.arrowCircleDownFill, Theme.muted)
        }
        return IconView(icon, size: 24, color: colour)
    }
}
