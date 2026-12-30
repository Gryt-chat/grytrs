import Gryt
import SwiftUI

func tagLabel(_ tag: ForumTag) -> String { "\(tag.emoji.map { "\($0) " } ?? "")\(tag.name)" }

private struct Swatch: View {
    let color: String?
    var body: some View {
        RoundedRectangle(cornerRadius: 2).fill(color.flatMap(UIColor.init(hex:)).map(Color.init(uiColor:)) ?? Theme.accent).frame(width: 7, height: 7)
    }
}

private struct ToggleChip<Label: View>: View {
    let on: Bool
    var small = false
    let action: () -> Void
    @ViewBuilder let label: Label

    var body: some View {
        Button(action: action) {
            label.padding(.horizontal, small ? 10 : 12).frame(height: small ? 26 : 32)
                .background(on ? Theme.surfaceRaised : .clear, in: Capsule())
                .overlay(Capsule().strokeBorder(on ? Theme.muted.opacity(0.5) : Theme.border))
        }
        .buttonStyle(PressScale())
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

struct TagRow: View {
    let palette: [ForumTag]
    let picked: Set<String>
    var toggle: ((String) -> Void)?

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(palette) { tag in
                    ToggleChip(on: picked.contains(tag.id), small: true, action: { toggle?(tag.id) }) {
                        HStack(spacing: 6) {
                            Swatch(color: tag.color)
                            Text(tagLabel(tag)).font(Theme.font(12, 600)).foregroundStyle(picked.contains(tag.id) ? Theme.text : Theme.muted)
                        }
                    }
                    .accessibilityLabel(tag.name)
                }
            }
            .padding(.horizontal, 12).padding(.vertical, 8)
        }
        .allowsHitTesting(toggle != nil)
        .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
    }
}

// A forum's topics rather than a timeline, filtered the way the desktop's ForumView is.
struct ForumTopics: View {
    let connection: ServerConnection
    let channel: Channel

    var body: some View {
        if let f = connection.forum, f.conversationId == channel.id, !f.loading {
            let palette = channel.tags ?? []
            let byId = Dictionary(palette.map { ($0.id, $0) }) { first, _ in first }
            VStack(spacing: 0) {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(f.filters) { x in
                            ToggleChip(on: x.on, action: { connection.ask(.forumFilter(filter: x.key)) }) {
                                Text("\(x.label)  \(x.count)").font(Theme.font(13, 600)).foregroundStyle(x.on ? Theme.text : Theme.muted)
                            }
                            .accessibilityLabel("\(x.label), \(x.count)")
                        }
                    }
                    .padding(.horizontal, 16).padding(.vertical, 12)
                }
                .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
                if !palette.isEmpty {
                    let picked = Set(f.picked)
                    TagRow(palette: palette, picked: picked) { id in
                        connection.ask(.forumFilter(tags: picked.contains(id) ? f.picked.filter { $0 != id } : f.picked + [id]))
                    }
                }
                if f.topics.isEmpty {
                    VStack(spacing: 8) {
                        IconView(.chatsTeardropFill, size: 28, color: Theme.muted)
                        Text(f.empty ? tr("No topics yet. Start the first one.") : tr("Nothing matches this filter."))
                            .font(Theme.font(14)).foregroundStyle(Theme.muted).multilineTextAlignment(.center)
                    }
                    .padding(40).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                } else {
                    ScrollView {
                        LazyVStack(spacing: 10) {
                            ForEach(f.topics) { TopicRow(topic: $0, tags: byId, unread: connection.threadUnread[$0.threadId] ?? 0, mentions: connection.unread.threadMentions[$0.threadId] ?? 0) { connection.openThread($0) } }
                        }
                        .padding(.horizontal, 16).padding(.vertical, 10)
                    }
                }
            }
        } else {
            ProgressView().tint(Theme.muted).frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

private struct TopicRow: View {
    let topic: ForumView.Topic
    let tags: [String: ForumTag]
    let unread: Int
    let mentions: Int
    let open: (ThreadSummary) -> Void

    var body: some View {
        Button { open(topic.summary) } label: {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    EmojiText(topic.title, size: 16).font(Theme.font(16, unread + mentions > 0 ? 700 : 600)).foregroundStyle(Theme.text).lineLimit(2).multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    UnreadPill(count: unread, mentions: mentions)
                }
                if let preview = topic.preview {
                    EmojiText(preview, size: 14).font(Theme.font(14)).lineSpacing(3).foregroundStyle(Theme.muted).lineLimit(2).multilineTextAlignment(.leading)
                }
                let shown = topic.tags.compactMap { tags[$0] }
                if !shown.isEmpty || topic.status != "open" {
                    HStack(spacing: 6) {
                        ForEach(shown) { chip(tagLabel($0), Theme.text, Theme.surfaceRaised) }
                        if topic.status == "solved" {
                            HStack(spacing: 4) {
                                IconView(.checkBold, size: 12, color: Theme.success)
                                Text(tr("Solved")).font(Theme.font(12, 700)).foregroundStyle(Theme.success)
                            }
                            .padding(.horizontal, 8).frame(height: 22).background(Theme.success.opacity(0.15), in: Capsule())
                        }
                        if topic.status == "closed" { chip(tr("Closed"), Theme.text, Theme.surfaceRaised) }
                    }
                }
                HStack(spacing: 8) {
                    Text([topic.by, topic.when].compactMap { $0 }.joined(separator: " · ")).font(Theme.font(12.5)).foregroundStyle(Theme.muted).lineLimit(1)
                    Spacer(minLength: 0)
                    IconView(.chatsTeardropFill, size: 14, color: Theme.muted)
                    Text("\(topic.replyCount)").font(Theme.font(12.5)).foregroundStyle(Theme.muted)
                }
            }
            .padding(.horizontal, 16).padding(.vertical, 14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: Theme.radiusLg))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusLg).strokeBorder(Theme.border))
        }
        .buttonStyle(PressScale())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(topic.title). \([topic.line, topic.when].compactMap { $0 }.joined(separator: " · "))")
        .accessibilityAddTraits(.isButton)
    }

    private func chip(_ label: String, _ fg: Color, _ bg: Color) -> some View {
        Text(label).font(Theme.font(12, 600)).foregroundStyle(fg).padding(.horizontal, 8).frame(height: 22).background(bg, in: Capsule())
    }
}

struct NewTopicButton: View {
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                IconView(.plusBold, size: 16, color: Theme.onAccent)
                Text(tr("New topic")).font(Theme.font(14, 600)).foregroundStyle(Theme.onAccent)
            }
            .padding(.horizontal, 14).frame(height: 36).background(Theme.accent, in: Capsule())
        }
        .buttonStyle(PressScale())
    }
}

// Nothing is cleared on Post: the sheet closes when the server takes the topic, so a refusal keeps what was typed.
struct NewTopicSheet: View {
    let connection: ServerConnection
    let palette: [ForumTag]
    @State private var title = ""
    @State private var text = ""
    @State private var tags: [String] = []
    @State private var posted = false
    @FocusState private var focus: Int?

    var body: some View {
        let f = connection.forum
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text(tr("New topic")).font(Theme.font(20, 700)).foregroundStyle(Theme.text)
                    Spacer()
                    Button { connection.composingTopic = false } label: { IconView(.xBold, size: 18, color: Theme.muted).frame(width: 34, height: 34) }
                        .accessibilityLabel(tr("Close"))
                }
                field(0, TextField("", text: $title, prompt: Text(tr("Title")).foregroundStyle(Theme.muted)).onChange(of: title) { _, t in if t.count > 200 { title = String(t.prefix(200)) } })
                if !palette.isEmpty {
                    Text(tr("Tags")).font(Theme.font(14, 600)).foregroundStyle(Theme.text)
                    TagRow(palette: palette, picked: Set(tags)) { id in tags = tags.contains(id) ? tags.filter { $0 != id } : tags + [id] }
                }
                field(1, TextField("", text: $text, prompt: Text(tr("What’s going on?")).foregroundStyle(Theme.muted), axis: .vertical).lineLimit(4...12))
                if posted, let error = f?.error {
                    Text(error).font(Theme.font(14)).foregroundStyle(Theme.danger).padding(12).frame(maxWidth: .infinity, alignment: .leading)
                        .background(Theme.danger.opacity(0.12), in: RoundedRectangle(cornerRadius: Theme.radiusMd))
                }
                GrytButton(title: f?.creating == true ? tr("Posting…") : tr("Post topic"), size: .large, wide: true) {
                    posted = true
                    connection.ask(.forumCreate(title: title, text: text, tagIds: tags))
                }
            }
            .padding(20).padding(.top, 8)
        }
        .sheetLook([.large])
    }

    private func field(_ tag: Int, _ input: some View) -> some View {
        input.focused($focus, equals: tag).font(Theme.font(15)).foregroundStyle(Theme.text)
            .padding(.horizontal, 12).padding(.vertical, 11)
            .contentShape(Rectangle()).onTapGesture { focus = tag }
            .background(Theme.surfaceRaised, in: RoundedRectangle(cornerRadius: Theme.radiusMd))
            .overlay(RoundedRectangle(cornerRadius: Theme.radiusMd).strokeBorder(Theme.border))
    }
}
