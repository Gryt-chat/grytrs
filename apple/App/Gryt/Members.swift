import Gryt
import SwiftUI

struct MembersDrawer: View {
    @Environment(Shell.self) private var shell

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .trailing) {
                if shell.membersOpen {
                    Theme.scrim.ignoresSafeArea()
                        .onTapGesture { shell.membersOpen = false }
                        .transition(.opacity)
                        .accessibilityLabel(tr("Close"))
                    MembersList(members: shell.connection?.members ?? [])
                        .frame(width: geo.size.width * min(0.84, 380 / geo.size.width))
                        .background(Theme.surface.ignoresSafeArea())
                        .overlay(alignment: .leading) { Rectangle().fill(Theme.border).frame(width: 1).ignoresSafeArea() }
                        .transition(.move(edge: .trailing))
                        .gesture(DragGesture().onEnded { if $0.translation.width > 60 { shell.membersOpen = false } })
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing)
            .animation(.easeOut(duration: 0.25), value: shell.membersOpen)
        }
    }
}

struct MembersList: View {
    @Environment(Shell.self) private var shell
    let members: [Member]
    var inline = false
    @State private var held: Member?

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text(tr("Members")).font(Theme.font(19, 700)).foregroundStyle(Theme.text)
                Spacer(minLength: 0)
                Text("\(members.count)").font(Theme.font(13)).foregroundStyle(Theme.muted)
                if !inline {
                    Button { shell.membersOpen = false } label: {
                        IconView(.xBold, size: 20, color: Theme.muted).frame(width: 40, height: 40)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(tr("Close"))
                }
            }
            .padding(.horizontal, 16)
            .frame(height: inline ? 53 : nil)
            .padding(.top, inline ? 4 : 8)
            .padding(.bottom, inline ? 0 : 4)
            .overlay(alignment: .bottom) { Rectangle().fill(Theme.border).frame(height: 1) }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if members.isEmpty {
                        Text(tr("Waiting for the member list."))
                            .font(Theme.font(15)).foregroundStyle(Theme.muted)
                            .frame(maxWidth: .infinity).padding(32)
                    }
                    ForEach(members, id: \.id) { member in
                        MemberRow(member: member)
                            .contentShape(Rectangle())
                            .onTapGesture { if let host = shell.activeHost { shell.card = CardOpen(host: host, member: member) } }
                            .holds { held = member }
                            .accessibilityAction(named: tr("Actions")) { held = member }
                    }
                }
                .padding(.bottom, 24)
            }
        }
        .modifier(MemberMenu(held: $held))
    }
}

private struct MemberRow: View {
    let member: Member

    var body: some View {
        HStack(spacing: 12) {
            Avatar(size: 32, picture: member.picture.flatMap(URL.init(string:))).overlay(alignment: .bottomTrailing) {
                Circle().fill(dot).frame(width: 11, height: 11)
                    .overlay(Circle().strokeBorder(Theme.surface, lineWidth: 2))
                    .offset(x: 1, y: 1)
            }
            EmojiText(member.name, size: 15).font(Theme.font(15, 500)).foregroundStyle(Theme.text).lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .padding(.horizontal, 8)
        .padding(.vertical, 3)
        .opacity(member.presence == "offline" ? 0.55 : 1)
        .accessibilityElement(children: .combine)
    }

    private var dot: Color {
        switch member.presence {
        case "in_voice": Theme.accent
        case "afk", "away", "idle": Theme.warning
        case "offline": Theme.border
        default: Theme.success
        }
    }
}
