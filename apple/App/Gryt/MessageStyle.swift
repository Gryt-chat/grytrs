import Gryt
import SwiftUI

enum MessageStyle {
    static let layouts = [
        (value: "cozy", label: msg("Cozy"), hint: msg("Avatars, and a run of messages from one person grouped under one name.")),
        (value: "compact", label: msg("Compact"), hint: msg("No avatars. More room for the words, and more of them on screen.")),
        (value: "bubbles", label: msg("Bubbles"), hint: msg("Each message in its own bubble.")),
    ]
    static let sides = [
        (value: "left", label: msg("On the left"), hint: msg("With everyone else's.")),
        (value: "right", label: msg("On the right"), hint: msg("Easier to spot what you said.")),
    ]
}

struct MessageStylePreview: View {
    let layout: String
    let side: String

    private static let rows: [(color: Color, width: CGFloat, mine: Bool)] = [
        (Color(red: 0.898, green: 0.541, blue: 0.659), 44, false),
        (Color(red: 0.910, green: 0.663, blue: 0.420), 32, true),
        (Color(red: 0.549, green: 0.753, blue: 0.918), 52, false),
    ]

    var body: some View {
        VStack(spacing: layout == "compact" ? 7 : 8) {
            ForEach(Self.rows.indices, id: \.self) { i in
                let r = Self.rows[i]
                let right = r.mine && side == "right"
                HStack(alignment: layout == "cozy" ? .top : .center, spacing: layout == "compact" ? 3 : 4) {
                    if right { Spacer(minLength: 0) }
                    switch layout {
                    case "compact":
                        bar(6, Theme.border, 3)
                        bar(10, r.color)
                        bar(r.width - 10, Theme.muted)
                    case "bubbles":
                        if !right { Circle().fill(r.color).frame(width: 10, height: 10) }
                        RoundedRectangle(cornerRadius: 5).fill(r.mine ? Theme.accent : Theme.border).frame(width: r.width, height: 10)
                    default:
                        if right { lines(r.width, right) }
                        Circle().fill(r.color).frame(width: 10, height: 10)
                        if !right { lines(r.width, right) }
                    }
                    if !right { Spacer(minLength: 0) }
                }
            }
        }
        .padding(8)
        .frame(width: 96)
        .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
        .accessibilityHidden(true)
    }

    private func bar(_ width: CGFloat, _ color: Color, _ height: CGFloat = 4) -> some View {
        Capsule().fill(color).frame(width: width, height: height)
    }

    private func lines(_ width: CGFloat, _ right: Bool) -> some View {
        VStack(alignment: right ? .trailing : .leading, spacing: 3) {
            bar(14, Theme.border)
            bar(width, Theme.muted)
        }
    }
}
