import Gryt
import SwiftUI

// Asked once before the first post, and again when the terms change. The words are Android's.
struct TermsPrompt: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(tr("Before you post")).font(Theme.font(18, 600)).foregroundStyle(Theme.text).accessibilityAddTraits(.isHeader)
            Text(Self.agree).tint(Theme.accent)
            Text(tr("Abusive content and abusive people aren’t tolerated. You can report both, and block anyone who bothers you."))
            HStack(spacing: 8) {
                Spacer(minLength: 0)
                GrytButton(title: tr("Not now"), tone: .ghost) { shell.termsWaiting = nil }
                GrytButton(title: tr("Agree")) { shell.agreeToTerms() }
            }
            .padding(.top, 4)
        }
        .font(Theme.font(15)).lineSpacing(3).foregroundStyle(Theme.muted)
        .padding(20)
        .sheetLook()
    }

    private static var agree: AttributedString {
        var words = (try? AttributedString(markdown: trf("Please agree to the {terms} and the {guidelines}.", ["terms": "[\(tr("Terms of Use"))](https://gryt.chat/terms)", "guidelines": "[\(tr("Community Guidelines"))](https://gryt.chat/community-guidelines)"]))) ?? AttributedString("")
        for run in words.runs where run.link != nil { words[run.range].underlineStyle = .single }
        return words
    }
}
