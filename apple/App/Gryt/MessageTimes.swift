import Foundation
import Gryt
import SwiftUI

enum MessageTimes {
    // Consecutive messages from one person inside this window share a header.
    static let groupWindow: TimeInterval = 5 * 60

    private static let fractional = Date.ISO8601FormatStyle(includingFractionalSeconds: true)
    private static let whole = Date.ISO8601FormatStyle()

    static func date(_ iso: String?) -> Date {
        iso.flatMap { (try? fractional.parse($0)) ?? (try? whole.parse($0)) } ?? .now
    }

    static func time(_ date: Date) -> String {
        date.formatted(.dateTime.hour(.twoDigits(amPM: .abbreviated)).minute(.twoDigits))
    }

    static func dayLabel(_ date: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        if calendar.isDate(date, inSameDayAs: now) { return "Today" }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) { return "Yesterday" }
        if now.timeIntervalSince(date) < 7 * 86_400 { return date.formatted(.dateTime.weekday(.wide)) }
        let sameYear = calendar.component(.year, from: date) == calendar.component(.year, from: now)
        return sameYear ? date.formatted(.dateTime.day().month(.wide)) : date.formatted(.dateTime.day().month(.wide).year())
    }

    // A header shows on a change of sender, a gap over the window, or a new day.
    static func rows(_ list: [Message], now: Date = .now) -> [(day: String?, header: Bool)] {
        let dates = list.map { date($0.createdAt) }
        return list.indices.map { i in
            guard i > 0 else { return (dayLabel(dates[i], now: now), true) }
            let newDay = !Calendar.current.isDate(dates[i - 1], inSameDayAs: dates[i])
            let header = newDay || list[i - 1].senderId != list[i].senderId || dates[i].timeIntervalSince(dates[i - 1]) > groupWindow
            return (newDay ? dayLabel(dates[i], now: now) : nil, header)
        }
    }
}

struct DayDivider: View {
    let label: String
    var discord = false

    var body: some View {
        HStack(spacing: 12) {
            Rectangle().fill(Theme.border).frame(height: 1)
            Text(label).font(Theme.font(12, 600)).foregroundStyle(Theme.muted).fixedSize()
            if discord {
                Text("Discord").font(Theme.font(11, 700)).foregroundStyle(Theme.muted).fixedSize()
                    .padding(.horizontal, 6).overlay(Capsule().strokeBorder(Theme.border))
            }
            Rectangle().fill(Theme.border).frame(height: 1)
        }
        .padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 4)
        .accessibilityAddTraits(.isHeader)
    }
}
