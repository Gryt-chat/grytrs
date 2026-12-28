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
import chat.gryt.core.tr
import chat.gryt.core.trf
import java.time.Duration
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

// Consecutive messages from one person inside this window share a header.
private val GROUP_WINDOW = Duration.ofMinutes(5)
// A pause this long gets its own time in the middle of the chat.
private val PAUSE = Duration.ofHours(1)
// Made each time: the app's language can change.
private val TIME get() = DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT)
private val MONTH get() = DateTimeFormatter.ofPattern("MMMM")
private val WEEKDAY get() = DateTimeFormatter.ofPattern("EEEE")

fun messageInstant(iso: String?): Instant = iso?.let { runCatching { Instant.parse(it) }.getOrNull() } ?: Instant.now()

fun messageTime(iso: String?): String? = iso?.let { TIME.format(messageInstant(it).atZone(ZoneId.systemDefault())) }

fun dayLabel(at: Instant, now: Instant = Instant.now()): String {
    val zone = ZoneId.systemDefault()
    val day = at.atZone(zone).toLocalDate()
    val today = now.atZone(zone).toLocalDate()
    return when {
        day == today -> tr("Today")
        day == today.minusDays(1) -> tr("Yesterday")
        Duration.between(at, now) < Duration.ofDays(7) -> WEEKDAY.format(day)
        day.year == today.year -> trf("{day} {month}", "day" to day.dayOfMonth, "month" to MONTH.format(day))
        else -> trf("{day} {month} {year}", "day" to day.dayOfMonth, "month" to MONTH.format(day), "year" to day.year)
    }
}

// The day a message starts, the time Bubbles shows above it, and where it sits in a run from one person.
data class MessagePlace(val day: String?, val time: String?, val first: Boolean, val last: Boolean)

// Oldest first. A run ends on a change of sender, a gap over the window, or a new day.
fun messagePlaces(list: List<ChatMessage>, now: Instant = Instant.now()): List<MessagePlace> {
    val at = list.map { messageInstant(it.createdAt) }
    val days = at.map { it.atZone(ZoneId.systemDefault()).toLocalDate() }
    val fresh = list.indices.map { it == 0 || days[it] != days[it - 1] }
    val starts = list.indices.map { fresh[it] || list[it - 1].sender != list[it].sender || list[it].sender == "system" || Duration.between(at[it - 1], at[it]) > GROUP_WINDOW }
    return list.indices.map { i ->
        val apart = fresh[i] || Duration.between(at[i - 1], at[i]) > PAUSE
        val day = if (apart) dayLabel(at[i], now) else null
        MessagePlace(day.takeIf { fresh[i] }, day?.let { "$it ${messageTime(at[i].toString())}" }, starts[i], i == list.lastIndex || starts[i + 1])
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
        Txt(label, c.muted, 12.sp, Modifier.onPill(), weight = FontWeight.W600)
        if (discord) Txt("Discord", c.muted, 11.sp, Modifier.border(1.dp, c.border, RoundedCornerShape(Radius.full)).padding(horizontal = 6.dp), weight = FontWeight.W700)
        Spacer(Modifier.weight(1f).height(1.dp).background(c.border))
    }
}
