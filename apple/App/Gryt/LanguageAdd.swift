import Gryt
import SwiftUI

struct LanguageAdd: View {
    @Environment(Shell.self) private var shell
    @State private var query = ""

    private var found: [LanguageOffer] {
        let typed = query.trimmingCharacters(in: .whitespaces).lowercased()
        return shell.languageOffers.filter { o in typed.isEmpty || [o.name, o.english, o.code].contains { $0.lowercased().contains(typed) } }
    }

    var body: some View {
        // Read here so the texts change with the language.
        let _ = shell.languageCame
        VStack(alignment: .leading, spacing: 14) {
            Text(tr("Add a language")).font(Theme.font(21, 700)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
            SearchPill(text: $query, label: tr("Search languages"))
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(found, id: \.code) { row($0) }
                    if found.isEmpty {
                        Text(tr("Nobody has translated Gryt into that language yet.")).font(Theme.font(15)).foregroundStyle(Theme.muted).padding(.vertical, 16)
                    }
                }
            }
            .scrollDismissesKeyboard(.interactively)
            Link(destination: URL(string: "https://github.com/Gryt-chat/languages")!) {
                Text(tr("Help translate Gryt")).font(Theme.font(13, 600)).foregroundStyle(Theme.accentText).underline()
            }
        }
        .padding(.horizontal, 20).padding(.top, 24).padding(.bottom, 12)
        .sheetLook([.large])
        .onAppear { shell.speak() }
    }

    private func row(_ offer: LanguageOffer) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(offer.name).font(Theme.font(16, 500)).foregroundStyle(Theme.text)
                Text(under(offer)).font(Theme.font(13)).foregroundStyle(Theme.muted).fixedSize(horizontal: false, vertical: true)
            }
            .accessibilityElement(children: .combine)
            Spacer(minLength: 0)
            switch offer.state {
            case .away: get(offer, tr("Download"))
            case .failed: get(offer, tr("Try again"))
            case .getting:
                Capsule().fill(Theme.surfaceRaised).frame(width: 96, height: 6)
                    .overlay(alignment: .leading) { Capsule().fill(Theme.accent).frame(width: 96 * CGFloat(max(offer.percent ?? 0, 4)) / 100) }
                    .accessibilityElement().accessibilityLabel(tr("Downloading…")).accessibilityValue("\(offer.percent ?? 0) %")
            case .here:
                IconView(.checkCircleFill, size: 22, color: Theme.success)
                Button { shell.removeLanguage(offer.code) } label: {
                    IconView(.trashSimpleFill, size: 20, color: Theme.muted).frame(width: 44, height: 44).contentShape(Rectangle())
                }
                .buttonStyle(PressScale()).accessibilityLabel(trf("Delete {language}", ["language": offer.name]))
            }
        }
        .frame(minHeight: 60)
    }

    private func under(_ offer: LanguageOffer) -> String {
        if offer.state == .failed { return tr("Couldn't download it. Check your connection and try again.") }
        return offer.english.isEmpty || offer.english == offer.name ? offer.size : "\(offer.english) · \(offer.size)"
    }

    private func get(_ offer: LanguageOffer, _ title: String) -> some View {
        GrytButton(title: title, size: .small) { shell.language = offer.code }
            .accessibilityLabel(trf("Download {language}", ["language": offer.name]))
    }
}
