package chat.gryt.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trn
import kotlinx.coroutines.delay
import org.json.JSONObject
import java.time.ZoneId
import chat.gryt.core.trf
import java.time.format.DateTimeFormatter


// TS ChannelSheet: what a channel is for and what can be done with it, from a tap on its name.
fun channelSheet(shell: Shell, connection: ServerConnection, channel: Channel) = Sheet(
    channel.name, channel.description?.trim(),
    listOf(
        SheetOption(tr("Pinned messages")) { connection.pins.remove(channel.id); connection.fetchPins(channel.id); shell.pinsOpen = true },
        SheetOption(tr("Search this channel")) { connection.searchAnswer = null; shell.searchingChannel = true },
        SheetOption(tr("Notifications")) { connection.ask(JSONObject(mapOf("type" to "notify_menu", "conversation_id" to channel.id))) },
        SheetOption(tr("Mark as read")) { connection.markRead(channel.id) },
    ),
)

@Composable
fun NotifyMenu(shell: Shell, connection: ServerConnection) {
    val menu = connection.notifyMenu ?: return
    LaunchedEffect(menu) {
        connection.notifyMenu = null
        val host = menu.getString("host")
        val id = menu.getString("conversation_id")
        val choices = menu.getJSONArray("choices").objects()
        shell.sheet = Sheet(tr("Notifications"), menu.getString("message"), choices.map { ch ->
            val level = ch.optString("level").takeIf { !ch.isNull("level") }
            SheetOption(ch.getString("label")) { shell.setNotify(mapOf("host" to host, "conversation_id" to id) + (level?.let { mapOf("level" to it) } ?: emptyMap())) }
        })
    }
}

// TS ChannelSearchScreen: messages in one channel that match, newest first. A tap goes back to the channel at that message.
@Composable
fun ChannelSearch(shell: Shell, connection: ServerConnection, channel: Channel) {
    val c = colors
    var query by rememberSaveable { mutableStateOf("") }
    var asked by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    val term = query.trim()
    val close = { shell.searchingChannel = false }
    BackHandler(onBack = close)
    LaunchedEffect(Unit) { focus.requestFocus() }
    LaunchedEffect(term) {
        if (term.isEmpty()) return@LaunchedEffect
        // Asked once typing pauses: the server rate-limits search.
        delay(300)
        asked = term
        connection.search(term, channel.id)
    }
    val answer = connection.searchAnswer?.takeIf { term.isNotEmpty() && asked == term && !it.optBoolean("loading") }
    val hits = answer?.optJSONArray("hits")?.objects().orEmpty()
    Column(Modifier.fillMaxSize().background(c.bg).padding(WindowInsets.statusBars.asPaddingValues()).imePadding()) {
        Row(Modifier.padding(start = space(2), end = space(4), top = space(1), bottom = space(2)), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
            Box(
                Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
                    .semantics { contentDescription = tr("Back") }.clickable(role = Role.Button, onClick = close),
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.CaretLeftBold, 20.dp, c.text) }
            val field = RoundedCornerShape(Radius.md)
            BasicTextField(
                query, { query = it }, Modifier.weight(1f).height(44.dp).focusRequester(focus).semantics { contentDescription = tr("Search this channel") },
                textStyle = TextStyle(color = c.text, fontSize = 16.sp, fontFamily = Atkinson),
                singleLine = true,
                cursorBrush = SolidColor(c.accent),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = ImeAction.Search),
                decorationBox = { inner ->
                    Box(Modifier.fillMaxSize().clip(field).background(c.bg).border(1.dp, c.accent, field).padding(horizontal = 14.dp), contentAlignment = Alignment.CenterStart) {
                        if (query.isEmpty()) Txt(trf("Search #{channel}", "channel" to channel.name), c.muted, 16.sp, oneLine = true)
                        inner()
                    }
                },
            )
        }
        if (hits.isNotEmpty()) {
            val total = answer?.optInt("total") ?: 0
            Txt(trn(total, "{count} result in #{channel}", "{count} results in #{channel}", "channel" to channel.name), c.muted, 13.sp, Modifier.padding(start = 20.dp, end = 20.dp, bottom = space(2)))
        }
        when {
            term.isEmpty() -> {}
            answer == null -> Txt(tr("Loading…"), c.muted, 15.sp, Modifier.fillMaxWidth().padding(top = space(6)), align = TextAlign.Center)
            hits.isEmpty() -> Txt(
                if (answer.isNull("error")) tr("Nothing here matches.") else tr("Search didn’t work this time. Try again in a moment."),
                c.muted, 14.sp, Modifier.fillMaxWidth().padding(32.dp), align = TextAlign.Center,
            )
        }
        LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(start = space(4), end = space(4), bottom = space(4)), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            items(hits, key = { it.getString("message_id") }) { hit -> HitRow(shell, connection, hit) }
        }
    }
}

@Composable
private fun HitRow(shell: Shell, connection: ServerConnection, hit: JSONObject) {
    val c = colors
    val sender = hit.optString("sender_id")
    val name = connection.member(sender)?.name ?: hit.optString("name").ifEmpty { tr("Someone") }
    val at = messageInstant(hit.optString("created_at").ifEmpty { null }).atZone(ZoneId.systemDefault())
    val shape = RoundedCornerShape(16.dp)
    Row(
        Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape)
            .clickable(role = Role.Button) { open(shell, connection, hit.getString("conversation_id"), hit.getString("message_id")) }.padding(12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Avatar(36.dp, picture = shell.picture(connection, sender))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Txt(name, c.text, 15.sp, Modifier.weight(1f, fill = false), weight = FontWeight.W700, oneLine = true)
                Txt("${trf("{day} {mon}", "day" to at.dayOfMonth, "mon" to DateTimeFormatter.ofPattern("MMM").format(at))}, ${messageTime(hit.optString("created_at"))}", c.muted, 12.sp, oneLine = true)
            }
            Txt(snippet(hit.optString("snippet"), c.accent), c.text, 15.sp, lineHeight = 21.sp, maxLines = 3)
        }
    }
}

private fun open(shell: Shell, connection: ServerConnection, conversation: String, id: String) {
    shell.searchingChannel = false
    connection.jumpTo(conversation, id) { shell.jumpTo = it }
}

// The server marks a hit with \u0002 before it and \u0003 after.
private fun snippet(text: String, accent: androidx.compose.ui.graphics.Color): AnnotatedString {
    if (text.isEmpty()) return AnnotatedString(tr("Attachment"))
    return buildAnnotatedString {
        var hit = false
        val run = StringBuilder()
        fun flush() {
            if (run.isEmpty()) return
            if (hit) withStyle(SpanStyle(color = accent, fontWeight = FontWeight.W700, background = accent.copy(alpha = 0.16f))) { append(run) } else append(run)
            run.clear()
        }
        for (ch in text) {
            if (ch == '\u0002' || ch == '\u0003') { flush(); hit = ch == '\u0002' } else run.append(ch)
        }
        flush()
    }
}
