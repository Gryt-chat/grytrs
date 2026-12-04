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
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

data class ThreadSummary(
    val threadId: String,
    val rootMessageId: String,
    val conversationId: String?,
    val title: String?,
    val createdBy: String?,
    val status: String?,
    val replies: Int,
    val locked: Boolean,
    val lastMessageAt: String?,
    val recentRepliers: List<String>,
    val tags: List<String> = emptyList(),
    val answer: String? = null,
) {
    // What chat:send checks before it takes a reply.
    val takesReplies get() = status != "closed" && !locked
}

data class OpenThread(
    val summary: ThreadSummary,
    val root: ChatMessage? = null,
    val replies: List<ChatMessage> = emptyList(),
    val loading: Boolean = true,
    val hasOlder: Boolean = false,
    val error: String? = null,
    val gone: String? = null,
)

fun threadSummary(j: JSONObject) = ThreadSummary(
    j.getString("thread_id"), j.optString("root_message_id"), j.text("conversation_id"), j.text("title"), j.text("created_by"), j.text("status"),
    j.optInt("reply_count"), j.optBoolean("locked"), j.text("last_message_at"), j.optJSONArray("recent_repliers")?.let { a -> (0 until a.length()).map(a::getString) }.orEmpty(),
    j.optJSONArray("tags")?.let { a -> (0 until a.length()).map(a::getString) }.orEmpty(), j.text("answer_message_id"),
)

fun repliesLabel(n: Int) = "$n ${if (n == 1) "reply" else "replies"}"

private fun ServerConnection.conversationOf(t: ThreadSummary) = t.conversationId ?: joined.orEmpty()

fun ServerConnection.openThread(t: ThreadSummary) {
    thread = OpenThread(t)
    ask(JSONObject(mapOf("type" to "thread_fetch", "conversation_id" to conversationOf(t), "thread_id" to t.threadId)))
}

// Opens the thread on this message, starting it first when there is none.
fun ServerConnection.startThread(m: ChatMessage) {
    threads[m.id]?.let { return openThread(it) }
    if (!online) return onToast("Not connected to this server")
    pendingRoot = m.id
    ask(JSONObject(mapOf("type" to "thread_start", "conversation_id" to m.conversation, "root_message_id" to m.id)))
}

fun ServerConnection.olderReplies() {
    val t = thread?.takeIf { it.hasOlder } ?: return
    val first = t.replies.firstOrNull() ?: return
    thread = t.copy(hasOlder = false)
    ask(JSONObject(mapOf("type" to "thread_fetch", "conversation_id" to conversationOf(t.summary), "thread_id" to t.summary.threadId, "before" to first.id)))
}

fun ServerConnection.setThreadStatus(status: String, answer: String? = null) {
    val t = thread?.summary ?: return
    ask(JSONObject(mapOf("type" to "thread_status", "conversation_id" to conversationOf(t), "thread_id" to t.threadId, "status" to status, "answer_message_id" to answer)))
}

fun ServerConnection.setThreadTags(tags: List<String>) {
    val t = thread?.summary ?: return
    ask(JSONObject().put("type", "thread_tags").put("conversation_id", conversationOf(t)).put("thread_id", t.threadId).put("tag_ids", org.json.JSONArray(tags)))
}

fun ServerConnection.threadsChanged(kind: String, list: List<ThreadSummary>) {
    for (t in list) {
        val open = thread?.takeIf { it.summary.threadId == t.threadId }
        if (kind == "deleted") {
            threads.remove(t.rootMessageId)
            open?.let { thread = it.copy(gone = "This thread was deleted.") }
            continue
        }
        threads[t.rootMessageId] = t
        open?.let { thread = it.copy(summary = t) }
        if (kind == "created" && pendingRoot == t.rootMessageId) {
            pendingRoot = null
            openThread(t)
        } else if (kind == "created" && forum?.creating == true && t.createdBy == me) openThread(t)
    }
}

fun ServerConnection.threadError(said: String) {
    val t = thread
    when {
        pendingRoot != null -> { pendingRoot = null; onToast(said) }
        t != null && t.loading -> thread = t.copy(loading = false, error = said)
        t != null -> onToast(said)
    }
}

@Composable
fun RepliesLine(shell: Shell, connection: ServerConnection, t: ThreadSummary) {
    val c = colors
    val faces = t.recentRepliers.take(3).filter { id -> connection.members.any { it.id == id } }
    val unread = connection.threadUnread[t.threadId] ?: 0
    val mentions = connection.threadMentions[t.threadId] ?: 0
    val tint = if (unread + mentions > 0) c.accent else c.text
    Row(
        Modifier.padding(top = space(2)).height(32.dp).clip(CircleShape).background(c.surface).border(1.dp, c.border, CircleShape)
            .semantics(mergeDescendants = true) { contentDescription = "${repliesLabel(t.replies)}${if (mentions > 0) ", $mentions naming you" else if (unread > 0) ", $unread new" else ""}. Open thread" }
            .clickable(role = Role.Button) { connection.openThread(t) }.padding(start = 10.dp, end = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        if (faces.isEmpty()) IconView(Icon.ChatsTeardropFill, 15.dp, tint)
        else Row(horizontalArrangement = Arrangement.spacedBy((-6).dp)) {
            faces.forEach { Avatar(20.dp, Modifier.border(1.5.dp, c.surface, CircleShape), picture = shell.picture(connection, it)) }
        }
        Txt(repliesLabel(t.replies), tint, 13.sp, weight = FontWeight.W600)
        messageTime(t.lastMessageAt)?.let { Txt("· $it", c.muted, 13.sp) }
        UnreadPill(unread, mentions)
    }
}

// The message it hangs off, then its replies, then the composer. Shown in place of the channel.
@Composable
fun ThreadScreen(shell: Shell, connection: ServerConnection, channel: Channel, open: OpenThread, beside: Boolean) {
    val c = colors
    BackHandler { connection.thread = null }
    Column(Modifier.fillMaxSize().background(c.bg)) {
        ThreadHeader(shell, connection, channel, open)
        if (channel.tags.isNotEmpty() && open.gone == null) Box(Modifier.drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }) {
            val picked = open.summary.tags
            TagRow(channel.tags, picked, if (moderates(connection, channel, open)) { id -> connection.setThreadTags(if (id in picked) picked - id else picked + id) } else null)
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            val center = Modifier.align(Alignment.Center).padding(space(8))
            when {
                open.gone != null -> Column(center, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(space(4))) {
                    Txt(open.gone, c.muted, 15.sp, lineHeight = 21.sp, align = TextAlign.Center)
                    GrytButton("Back to the conversation", Tone.Neutral) { connection.thread = null }
                }
                open.error != null -> Txt(open.error, c.danger, 15.sp, center, align = TextAlign.Center)
                open.loading -> Box(center) { Spinner(c.muted) }
                else -> ThreadList(shell, connection, open)
            }
        }
        if (open.gone == null) {
            offered(connection, channel, open)?.let { SolvedOffer(connection, it) }
            if (open.summary.takesReplies) {
                TypingLine(connection.threadTypingLine?.takeIf { it.first == open.summary.threadId }?.second)
                Composer(shell, connection, channel, beside, open.summary.threadId)
            }
            else Txt(
                "This thread is closed, so you can’t reply to it. Nothing is deleted, and the author or a moderator can open it again.", c.muted, 13.sp,
                Modifier.fillMaxWidth().padding(WindowInsets.navigationBars.asPaddingValues()).padding(horizontal = space(6), vertical = space(3)).padding(bottom = if (beside) Bar.space() else 0.dp), align = TextAlign.Center,
            )
        }
    }
}

private fun moderates(connection: ServerConnection, channel: Channel, open: OpenThread) =
    open.summary.createdBy == connection.me || connection.may(channel.id, "manage_messages")

// The newest reply from someone else, offered as the answer while the topic is open.
private fun offered(connection: ServerConnection, channel: Channel, open: OpenThread) =
    if (!channel.forum || !moderates(connection, channel, open) || open.summary.status != "open") null
    else open.replies.lastOrNull { it.sender != connection.me && it.id != open.root?.id }

@Composable
private fun SolvedOffer(connection: ServerConnection, m: ChatMessage) {
    val c = colors
    val shape = RoundedCornerShape(18.dp)
    Row(
        Modifier.fillMaxWidth().padding(horizontal = space(4)).padding(bottom = space(2)).clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape)
            .padding(start = space(4), end = space(2.5f), top = space(2.5f), bottom = space(2.5f)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        Txt(m.name.takeIf { it.isNotEmpty() }?.let { "Did $it’s reply answer it?" } ?: "Did the last reply answer it?", c.text, 14.sp, Modifier.weight(1f), lineHeight = 19.sp, maxLines = 2)
        GrytButton("Mark solved", size = ButtonSize.Small, icon = { IconView(Icon.CheckBold, 14.dp, c.onAccent) }) { connection.setThreadStatus("solved", m.id) }
    }
}

@Composable
private fun ThreadHeader(shell: Shell, connection: ServerConnection, channel: Channel, open: OpenThread) {
    val c = colors
    val t = open.summary
    val moderate = moderates(connection, channel, open)
    Row(
        Modifier.fillMaxWidth().drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }
            .padding(WindowInsets.statusBars.asPaddingValues()).padding(top = space(1), bottom = space(2), start = space(2), end = space(4)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        Box(
            Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
                .semantics { contentDescription = "Back to the conversation" }.clickable(role = Role.Button) { connection.thread = null },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.CaretLeftBold, 20.dp, c.text) }
        Row(Modifier.weight(1f).semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2.5f))) {
            Box(Modifier.size(32.dp).clip(RoundedCornerShape(10.dp)).background(c.surfaceRaised), contentAlignment = Alignment.Center) {
                IconView(Icon.ChatsTeardropFill, 16.dp, c.muted)
            }
            Column(Modifier.weight(1f)) {
                Txt(t.title ?: "Thread", c.text, 17.sp, weight = FontWeight.W700, oneLine = true)
                Row {
                    Txt("Thread in #${channel.name}", c.muted, 12.sp, Modifier.weight(1f, fill = false), oneLine = true)
                    if (t.status == "solved") Txt(" · Solved", c.success, 12.sp, weight = FontWeight.W600)
                    if (!t.takesReplies) Txt(" · Closed", c.muted, 12.sp)
                }
            }
        }
        if (moderate && open.gone == null) Box(
            Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).semantics { contentDescription = "More for this topic" }.clickable(role = Role.Button) {
                val options = listOfNotNull(
                    if (t.status == null || t.status == "open") SheetOption("Mark solved") { connection.setThreadStatus("solved") } else SheetOption("Reopen") { connection.setThreadStatus("open") },
                    SheetOption("Close topic") { connection.setThreadStatus("closed") }.takeIf { t.status != "closed" },
                )
                shell.sheet = Sheet(t.title ?: "Thread", "Nothing is deleted, and you can open it again.", options)
            },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.DotsThreeVerticalBold, 20.dp, c.text) }
    }
}

@Composable
private fun ThreadList(shell: Shell, connection: ServerConnection, open: OpenThread) {
    val c = colors
    val replies = open.replies
    val newestFirst = replies.asReversed()
    val list = rememberLazyListState()
    LaunchedEffect(newestFirst.firstOrNull()?.id) { if (list.firstVisibleItemIndex <= 1) list.animateScrollToItem(0) }
    LaunchedEffect(shell.jumpTo) {
        val id = shell.jumpTo ?: return@LaunchedEffect
        val at = newestFirst.indexOfFirst { it.id == id }.takeIf { it >= 0 } ?: if (id == open.root?.id) newestFirst.size + 1 else -1
        if (at >= 0) list.animateScrollToItem(at)
        shell.jumpTo = null
    }
    val byId = remember(open.root, replies) { (replies + listOfNotNull(open.root)).associateBy { it.id } }
    val row = @Composable { m: ChatMessage, header: Boolean, stub: Boolean ->
        MessageRow(
            m, showHeader = header, pinned = false, picture = shell.picture(connection, m.sender), layout = shell.messageLayout, side = shell.ownSide, mine = m.sender == connection.me,
            cards = { LinkCards(shell, connection, m.links, m.conversation) }, files = { Attachments(shell, m.files) }, reactions = { ReactionChips(shell, connection, m) }, links = shell.channelLinks(connection.server.host),
            nameColor = connection.nameColor(m.sender, c.bg.luminance() < 0.5f), reply = m.replyTo?.takeIf { stub }?.let { id -> @Composable { ReplyStub(byId[id], byId[id]?.let { { shell.jumpTo = id } }) } }, answer = m.id == open.summary.answer, onVote = { connection.vote(m, it) },
            onOpen = connection.members.firstOrNull { it.id == m.sender }?.let { mem -> { shell.card = CardOpen(connection.server.host, mem) } },
        ) { shell.held = Held(m, it) }
    }
    LazyColumn(Modifier.fillMaxSize(), list, reverseLayout = true, contentPadding = PaddingValues(vertical = space(3))) {
        val places = messagePlaces(replies)
        itemsIndexed(newestFirst, key = { _, m -> m.id }) { i, m ->
            val place = places[replies.lastIndex - i]
            Column {
                place.day?.let { DayDivider(it) }
                val key = "${m.conversation}/${open.summary.threadId}"
                SwipeToReply(canReplyTo(m) && connection.may(m.conversation, "send_messages"), { connection.replying[key] = m }) { row(m, place.header, true) }
            }
        }
        item(key = "count") {
            if (open.summary.replies > 0) Txt(repliesLabel(open.summary.replies), c.muted, 12.sp, Modifier.padding(start = space(4), top = space(3)), weight = FontWeight.W600)
            else if (replies.isEmpty() && open.root != null) Txt("No replies yet. Start the conversation.", c.muted, 14.sp, Modifier.padding(space(4)))
        }
        item(key = "root") {
            val shape = RoundedCornerShape(18.dp)
            Box(Modifier.padding(horizontal = space(3)).fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape).padding(vertical = space(2))) {
                open.root?.let { row(it, true, false) } ?: Txt("The message this thread started from is gone.", c.muted, 14.sp, Modifier.padding(space(4)))
            }
        }
        if (open.hasOlder) item(key = "older") {
            Box(Modifier.fillMaxWidth().padding(space(4)), contentAlignment = Alignment.Center) { Spinner(c.muted) }
            LaunchedEffect(Unit) { connection.olderReplies() }
        }
    }
}
