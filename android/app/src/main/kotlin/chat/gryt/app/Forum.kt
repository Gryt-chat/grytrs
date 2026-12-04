package chat.gryt.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONArray
import org.json.JSONObject

data class ForumTag(val id: String, val name: String, val emoji: String?, val color: String?) {
    val label get() = listOfNotNull(emoji, name).joinToString(" ")
}

data class ForumFilter(val key: String, val label: String, val count: Int, val on: Boolean)

data class ForumTopic(val summary: ThreadSummary, val title: String, val preview: String?, val tags: List<String>, val by: String, val line: String?, val time: String?)

data class ForumView(val conversationId: String?, val loading: Boolean, val empty: Boolean, val filters: List<ForumFilter>, val picked: List<String>, val topics: List<ForumTopic>, val creating: Boolean, val error: String?)

private fun JSONObject.list(key: String) = optJSONArray(key)?.let { a -> (0 until a.length()).map(a::getString) }.orEmpty()

fun forumTag(j: JSONObject) = ForumTag(j.getString("id"), j.optString("name"), j.text("emoji"), j.text("color"))

fun forumView(j: JSONObject) = ForumView(
    j.text("conversation_id"), j.optBoolean("loading"), j.optBoolean("empty"),
    j.optJSONArray("filters")?.objects()?.map { ForumFilter(it.getString("key"), it.getString("label"), it.optInt("count"), it.optBoolean("on")) }.orEmpty(),
    j.list("picked"),
    j.optJSONArray("topics")?.objects()?.map { ForumTopic(threadSummary(it), it.optString("title"), it.text("preview"), it.list("tags"), it.optString("by"), it.text("line"), it.text("when")) }.orEmpty(),
    j.optBoolean("creating"), j.text("error"),
)

fun ServerConnection.forumFilter(filter: String? = null, tags: List<String>? = null) =
    ask(JSONObject().put("type", "forum_filter").apply { filter?.let { put("filter", it) }; tags?.let { put("tags", JSONArray(it)) } })

@Composable
private fun ToggleChip(label: String, on: Boolean, small: Boolean = false, color: String? = null, onClick: (() -> Unit)?) {
    val c = colors
    Row(
        Modifier.height(if (small) 26.dp else 32.dp).clip(CircleShape).background(if (on) c.surfaceRaised else c.bg)
            .border(1.dp, if (on) c.muted.copy(alpha = 0.5f) else c.border, CircleShape)
            .semantics { selected = on }.then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier).padding(horizontal = if (small) 10.dp else 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (small) Box(Modifier.size(7.dp).clip(RoundedCornerShape(2.dp)).background(color?.let(::parseHex) ?: c.accent))
        Txt(label, if (on) c.text else c.muted, if (small) 12.sp else 13.sp, weight = FontWeight.W600, oneLine = true)
    }
}

@Composable
fun TagRow(palette: List<ForumTag>, picked: List<String>, toggle: ((String) -> Unit)?) {
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = space(3), vertical = space(2)),
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        palette.forEach { tag -> ToggleChip(tag.label, tag.id in picked, small = true, color = tag.color, onClick = toggle?.let { { it(tag.id) } }) }
    }
}

private fun Modifier.underline(c: GrytColors) = drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }

// A forum's topics rather than a timeline, filtered the way the desktop's ForumView is.
@Composable
fun ForumTopics(connection: ServerConnection, channel: Channel, modifier: Modifier) {
    val c = colors
    val f = connection.forum?.takeIf { it.conversationId == channel.id && !it.loading }
    if (f == null) return Box(modifier, contentAlignment = Alignment.Center) { Spinner(c.muted) }
    Column(modifier) {
        Row(
            Modifier.fillMaxWidth().underline(c).horizontalScroll(rememberScrollState()).padding(horizontal = space(4), vertical = space(3)),
            horizontalArrangement = Arrangement.spacedBy(space(2)),
        ) {
            f.filters.forEach { x -> ToggleChip("${x.label}  ${x.count}", x.on) { connection.forumFilter(filter = x.key) } }
        }
        if (channel.tags.isNotEmpty()) Box(Modifier.underline(c)) {
            TagRow(channel.tags, f.picked) { id -> connection.forumFilter(tags = if (id in f.picked) f.picked - id else f.picked + id) }
        }
        if (f.topics.isEmpty()) Column(Modifier.fillMaxWidth().padding(space(10)), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(space(2))) {
            IconView(Icon.ChatsTeardropFill, 28.dp, c.muted)
            Txt(if (f.empty) "No topics yet. Start the first one." else "Nothing matches this filter.", c.muted, 14.sp, align = TextAlign.Center)
        } else LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(horizontal = space(4), vertical = space(2.5f)), verticalArrangement = Arrangement.spacedBy(space(2.5f))) {
            val byId = channel.tags.associateBy { it.id }
            items(f.topics, key = { it.summary.threadId }) { TopicRow(it, byId, connection.threadUnread[it.summary.threadId] ?: 0, connection.threadMentions[it.summary.threadId] ?: 0) { connection.openThread(it.summary) } }
        }
    }
}

@Composable
private fun TopicRow(topic: ForumTopic, tags: Map<String, ForumTag>, unread: Int, mentions: Int, open: () -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.lg)
    val chip = @Composable { label: String -> Txt(label, c.text, 12.sp, Modifier.clip(CircleShape).background(c.surfaceRaised).padding(horizontal = space(2), vertical = 3.dp), weight = FontWeight.W600) }
    Column(
        Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape)
            .semantics(mergeDescendants = true) { contentDescription = "${topic.title}. ${listOfNotNull(topic.line, topic.time).joinToString(" · ")}" }
            .clickable(role = Role.Button, onClick = open).padding(horizontal = space(4), vertical = space(3.5f)),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
            Txt(topic.title, c.text, 16.sp, Modifier.weight(1f), weight = if (unread + mentions > 0) FontWeight.W700 else FontWeight.W600, maxLines = 2)
            UnreadPill(unread, mentions)
        }
        topic.preview?.let { Txt(it, c.muted, 14.sp, lineHeight = 19.sp, maxLines = 2) }
        val shown = topic.tags.mapNotNull { tags[it] }
        if (shown.isNotEmpty() || topic.summary.status != "open") Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            shown.forEach { chip(it.label) }
            if (topic.summary.status == "solved") Row(
                Modifier.clip(CircleShape).background(c.success.copy(alpha = 0.15f)).padding(horizontal = space(2), vertical = 3.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                IconView(Icon.CheckBold, 12.dp, c.success)
                Txt("Solved", c.success, 12.sp, weight = FontWeight.W700)
            }
            if (topic.summary.status == "closed") chip("Closed")
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
            Txt(listOfNotNull(topic.by, topic.time).joinToString(" · "), c.muted, 12.5.sp, Modifier.weight(1f), oneLine = true)
            IconView(Icon.ChatsTeardropFill, 14.dp, c.muted)
            Txt("${topic.summary.replies}", c.muted, 12.5.sp)
        }
    }
}

@Composable
fun NewTopicButton(onClick: () -> Unit) {
    val c = colors
    GrytButton("New topic", size = ButtonSize.Small, icon = { IconView(Icon.PlusBold, 16.dp, c.onAccent) }, onClick = onClick)
}

// Nothing is cleared on Post: the sheet closes when the server takes the topic, so a refusal keeps what was typed.
@Composable
fun NewTopicSheet(connection: ServerConnection, palette: List<ForumTag>) {
    val c = colors
    var title by remember { mutableStateOf("") }
    var text by remember { mutableStateOf("") }
    var tags by remember { mutableStateOf(listOf<String>()) }
    var posted by remember { mutableStateOf(false) }
    val close = { connection.composingTopic = false }
    BackHandler(onBack = close)
    val f = connection.forum
    val card = RoundedCornerShape(26.dp)
    Column(
        Modifier.fillMaxSize().background(Scrim).clickable(remember { MutableInteractionSource() }, null, onClick = close)
            .padding(WindowInsets.systemBars.union(WindowInsets.ime).asPaddingValues()).padding(space(3.5f)),
        verticalArrangement = Arrangement.Bottom,
    ) {
        Column(
            Modifier.fillMaxWidth().clip(card).background(c.surface).border(1.dp, c.border, card)
                .clickable(remember { MutableInteractionSource() }, null) {}.verticalScroll(rememberScrollState()).padding(space(5)),
            verticalArrangement = Arrangement.spacedBy(space(3)),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Txt("New topic", c.text, 21.sp, Modifier.weight(1f), weight = FontWeight.W700)
                Box(Modifier.size(34.dp).semantics { contentDescription = "Close" }.clickable(role = Role.Button, onClick = close), contentAlignment = Alignment.Center) {
                    IconView(Icon.XBold, 18.dp, c.muted)
                }
            }
            TopicField(title, "Title", single = true) { title = it.take(200) }
            if (palette.isNotEmpty()) {
                Txt("Tags", c.text, 14.sp, weight = FontWeight.W600)
                TagRow(palette, tags) { id -> tags = if (id in tags) tags - id else tags + id }
            }
            TopicField(text, "What’s going on?", single = false) { text = it }
            if (posted) f?.error?.let { Txt(it, c.danger, 14.sp, Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md)).background(c.danger.copy(alpha = 0.12f)).padding(space(3))) }
            GrytButton(if (f?.creating == true) "Posting…" else "Post topic", modifier = Modifier.fillMaxWidth()) {
                posted = true
                connection.ask(JSONObject().put("type", "forum_create").put("title", title).put("text", text).put("tag_ids", JSONArray(tags)))
            }
        }
    }
}

@Composable
private fun TopicField(value: String, placeholder: String, single: Boolean, onChange: (String) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    BasicTextField(
        value, onChange,
        Modifier.fillMaxWidth().heightIn(min = if (single) 44.dp else 110.dp).clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape).semantics { contentDescription = placeholder },
        textStyle = TextStyle(color = c.text, fontSize = 15.sp, fontFamily = Atkinson),
        singleLine = single,
        cursorBrush = SolidColor(c.accent),
        decorationBox = { inner ->
            Box(Modifier.padding(horizontal = space(3), vertical = 11.dp)) {
                if (value.isEmpty()) Txt(placeholder, c.muted, 15.sp, oneLine = true)
                inner()
            }
        },
    )
}

@Composable
fun ForumBody(shell: Shell, connection: ServerConnection, channel: Channel, modifier: Modifier) {
    Column(modifier) {
        ForumTopics(connection, channel, Modifier.weight(1f).fillMaxWidth())
        if (!connection.may(channel.id, "send_messages")) Txt(
            "You can read here, but not post.", colors.muted, 15.sp,
            Modifier.fillMaxWidth().padding(WindowInsets.navigationBars.asPaddingValues()).padding(space(3)).padding(bottom = if (twoPane(shell)) Bar.space() else 0.dp), align = TextAlign.Center,
        )
    }
}
