package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.Duration
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

// Consecutive messages from one person inside this window share a header.
private val GROUP_WINDOW = Duration.ofMinutes(5)
private val TIME = DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT)
private val WEEKDAY = DateTimeFormatter.ofPattern("EEEE")
private val DAY_MONTH = DateTimeFormatter.ofPattern("d MMMM")
private val DAY_MONTH_YEAR = DateTimeFormatter.ofPattern("d MMMM yyyy")

fun messageInstant(iso: String?): Instant = iso?.let { runCatching { Instant.parse(it) }.getOrNull() } ?: Instant.now()

fun messageTime(iso: String?): String? = iso?.let { TIME.format(messageInstant(it).atZone(ZoneId.systemDefault())) }

fun dayLabel(at: Instant, now: Instant = Instant.now()): String {
    val zone = ZoneId.systemDefault()
    val day = at.atZone(zone).toLocalDate()
    val today = now.atZone(zone).toLocalDate()
    return when {
        day == today -> "Today"
        day == today.minusDays(1) -> "Yesterday"
        Duration.between(at, now) < Duration.ofDays(7) -> WEEKDAY.format(day)
        day.year == today.year -> DAY_MONTH.format(day)
        else -> DAY_MONTH_YEAR.format(day)
    }
}

data class MessagePlace(val day: String?, val header: Boolean)

// Oldest first. A header shows on a change of sender, a gap over the window, or a new day.
fun messagePlaces(list: List<ChatMessage>, now: Instant = Instant.now()): List<MessagePlace> {
    val zone = ZoneId.systemDefault()
    val at = list.map { messageInstant(it.createdAt) }
    val days: List<LocalDate> = at.map { it.atZone(zone).toLocalDate() }
    return list.indices.map { i ->
        if (i == 0) return@map MessagePlace(dayLabel(at[0], now), true)
        val newDay = days[i] != days[i - 1]
        val header = newDay || list[i - 1].sender != list[i].sender || list[i - 1].sender == "system" || Duration.between(at[i - 1], at[i]) > GROUP_WINDOW
        MessagePlace(if (newDay) dayLabel(at[i], now) else null, header)
    }
}

@Composable
fun DayDivider(label: String, discord: Boolean = false) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().padding(start = space(4), end = space(4), top = space(4), bottom = space(1)).semantics { heading() },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        Spacer(Modifier.weight(1f).height(1.dp).background(c.border))
        Txt(label, c.muted, 12.sp, weight = FontWeight.W600)
        if (discord) Txt("Discord", c.muted, 11.sp, Modifier.border(1.dp, c.border, RoundedCornerShape(Radius.full)).padding(horizontal = 6.dp), weight = FontWeight.W700)
        Spacer(Modifier.weight(1f).height(1.dp).background(c.border))
    }
}
