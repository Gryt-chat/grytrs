package chat.gryt.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.runtime.derivedStateOf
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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.GrytSession
import chat.gryt.core.tr
import chat.gryt.core.trf
import chat.gryt.core.trn
import org.json.JSONArray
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
    // Put together on the phone out of a chain of replies, so there's nothing of it on the server.
    val chained: Boolean = false,
)

// The message somebody held with everything it answers and everything that answers it.
data class ReplyChain(val conversation: String, val ids: List<String>) {
    val key get() = "$conversation/${ids[0]}"
}

// A chat's own message box, inside a chain: its draft is kept apart, and it answers the newest message unless told otherwise.
class ChainBox(val key: String, val newest: String?)

fun threadSummary(j: JSONObject) = ThreadSummary(
    j.getString("thread_id"), j.optString("root_message_id"), j.text("conversation_id"), j.text("title"), j.text("created_by"), j.text("status"),
    j.optInt("reply_count"), j.optBoolean("locked"), j.text("last_message_at"), j.optJSONArray("recent_repliers")?.let { a -> (0 until a.length()).map(a::getString) }.orEmpty(),
    j.optJSONArray("tags")?.let { a -> (0 until a.length()).map(a::getString) }.orEmpty(), j.text("answer_message_id"),
)

fun repliesLabel(n: Int) = trn(n, "{count} reply", "{count} replies")

private fun ServerConnection.conversationOf(t: ThreadSummary) = t.conversationId ?: joined.orEmpty()

// The loaded messages in the chain with the first of these that's still here.
private fun ServerConnection.inChain(ids: List<String>, conversation: String): List<ChatMessage> {
    val list = dms[conversation] ?: messages[conversation].orEmpty()
    val id = ids.firstOrNull { id -> list.any { it.id == id } } ?: return emptyList()
    val links = JSONArray(list.map { JSONArray(listOf(it.id, it.replyTo)) })
    val at = GrytSession.ask(JSONObject().put("type", "reply_chain").put("id", id).put("links", links))?.optJSONArray("at") ?: return emptyList()
    return (0 until at.length()).map { list[at.getInt(it)] }
}

@Composable
fun openChain(connection: ServerConnection?, conversation: String?): OpenThread? = remember(connection, conversation) {
    derivedStateOf {
        val chain = connection?.chain?.takeIf { it.conversation == conversation } ?: return@derivedStateOf null
        val list = connection.inChain(chain.ids, chain.conversation)
        val summary = ThreadSummary(chain.ids[0], chain.ids[0], conversation, null, null, null, maxOf(list.size - 1, 0), false, null, emptyList())
        OpenThread(summary, list.firstOrNull(), list.drop(1), loading = false, gone = tr("These messages are gone.").takeIf { list.isEmpty() }, chained = true)
    }
}.value

// Its own thread, or else the chain it's in when there's more in it.
fun ServerConnection.threadAction(m: ChatMessage): Action? {
    threads[m.id]?.let { t -> return Action(if (t.replies > 0) trf("Open thread ({count})", "count" to t.replies) else tr("Open thread"), Icon.ChatsTeardropFill) { openThread(t) } }
    if (chain != null) return null
    val ids = inChain(listOf(m.id), m.conversation).map { it.id }
    return if (ids.size > 1) Action(tr("View thread"), Icon.ChatsTeardropFill) { chain = ReplyChain(m.conversation, ids) } else null
}

fun ServerConnection.openThread(t: ThreadSummary) {
    thread = OpenThread(t)
    ask(JSONObject(mapOf("type" to "thread_fetch", "conversation_id" to conversationOf(t), "thread_id" to t.threadId)))
}

// Opens the thread on this message, starting it first when there is none.
fun ServerConnection.startThread(m: ChatMessage) {
    threads[m.id]?.let { return openThread(it) }
    if (!online) return onToast(tr("Not connected to this server"))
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
            open?.let { thread = it.copy(gone = tr("This thread was deleted.")) }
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
            .semantics(mergeDescendants = true) { contentDescription = listOfNotNull(repliesLabel(t.replies), if (mentions > 0) trf("{count} naming you", "count" to mentions) else if (unread > 0) trf("{count} new", "count" to unread) else null).joinToString(", ") + ". " + tr("Open thread") }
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

// The message it hangs off, then its replies, then the composer. Over its chat, which is a channel or a DM.
@Composable
fun ThreadScreen(shell: Shell, connection: ServerConnection, channel: Channel?, open: OpenThread, beside: Boolean, conversation: Conversation? = null) {
    val c = colors
    val key = "${channel?.id ?: conversation?.id}/${open.summary.threadId}"
    val close = { if (open.chained) connection.chain = null else connection.thread = null }
    BackHandler(beside, close)
    ChatGround(shell, if (beside) Modifier.clickable(remember { MutableInteractionSource() }, null) {} else Modifier) { Column(Modifier.fillMaxSize()) {
        ThreadHeader(shell, connection, channel, open, close)
        if (channel != null && channel.tags.isNotEmpty() && !open.chained && open.gone == null) Box(Modifier.fillMaxWidth().background(c.bg).drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }) {
            val picked = open.summary.tags
            TagRow(channel.tags, picked, if (moderates(connection, channel, open)) { id -> connection.setThreadTags(if (id in picked) picked - id else picked + id) } else null)
        }
        OverComposer(Modifier.weight(1f).fillMaxWidth(), {
            if (open.gone == null) {
                offered(connection, channel, open)?.let { SolvedOffer(connection, it) }
                if (open.summary.takesReplies) {
                    TypingLine(connection.threadTypingLine?.takeIf { it.first == open.summary.threadId }?.second)
                    // One still on its way can't be answered yet.
                    val box = if (open.chained) ChainBox(key, (open.replies.lastOrNull { canReplyTo(it) && connection.acknowledged(it.id) } ?: open.root)?.id) else null
                    if (conversation != null) DmComposer(shell, connection, conversation, box)
                    else if (channel != null && connection.canWrite(channel, key)) Composer(shell, connection, channel, beside, open.summary.threadId.takeIf { box == null }, box) else ReadOnlyLine(beside)
                }
                else Txt(
                    tr("This thread is closed, so you can’t reply to it. Nothing is deleted, and the author or a moderator can open it again."), c.muted, 13.sp,
                    Modifier.fillMaxWidth().background(c.bg).padding(WindowInsets.navigationBars.asPaddingValues()).padding(horizontal = space(6), vertical = space(3)).padding(bottom = if (beside) Bar.space() else 0.dp), align = TextAlign.Center,
                )
            }
        }) { below ->
            val center = Modifier.align(Alignment.Center).padding(space(8))
            when {
                open.gone != null -> Column(center, horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(space(4))) {
                    Txt(open.gone, c.muted, 15.sp, Modifier.onPill(), lineHeight = 21.sp, align = TextAlign.Center)
                    GrytButton(tr("Back to the conversation"), Tone.Neutral, onClick = close)
                }
                open.error != null -> Txt(open.error, c.dangerText, 15.sp, center.onPill(), align = TextAlign.Center)
                open.loading -> Box(center) { Spinner(c.muted) }
                else -> ThreadList(shell, connection, open, conversation, below)
            }
        }
    } }
}

private fun moderates(connection: ServerConnection, channel: Channel?, open: OpenThread) =
    channel != null && !open.chained && (open.summary.createdBy == connection.me || connection.may(channel.id, "manage_messages"))

// The newest reply from someone else, offered as the answer while the topic is open.
private fun offered(connection: ServerConnection, channel: Channel?, open: OpenThread) =
    if (channel?.forum != true || !moderates(connection, channel, open) || open.summary.status != "open") null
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
        Txt(m.name.takeIf { it.isNotEmpty() }?.let { trf("Did {name}’s reply answer it?", "name" to it) } ?: tr("Did the last reply answer it?"), c.text, 14.sp, Modifier.weight(1f), lineHeight = 19.sp, maxLines = 2)
        GrytButton(tr("Mark solved"), size = ButtonSize.Small, icon = { IconView(Icon.CheckBold, 14.dp, c.onAccent) }) { connection.setThreadStatus("solved", m.id) }
    }
}

@Composable
private fun ThreadHeader(shell: Shell, connection: ServerConnection, channel: Channel?, open: OpenThread, close: () -> Unit) {
    val c = colors
    val t = open.summary
    val moderate = moderates(connection, channel, open)
    Row(
        Modifier.fillMaxWidth().background(c.bg).drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }
            .padding(WindowInsets.statusBars.asPaddingValues()).padding(top = space(1), bottom = space(2), start = space(2), end = space(4)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        Box(
            Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
                .semantics { contentDescription = tr("Back to the conversation") }.clickable(role = Role.Button, onClick = close),
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.CaretLeftBold, 20.dp, c.text) }
        Row(Modifier.weight(1f).semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2.5f))) {
            Box(Modifier.size(32.dp).clip(RoundedCornerShape(10.dp)).background(c.surfaceRaised), contentAlignment = Alignment.Center) {
                IconView(Icon.ChatsTeardropFill, 16.dp, c.muted)
            }
            Column(Modifier.weight(1f)) {
                Txt(t.title ?: tr("Thread"), c.text, 17.sp, weight = FontWeight.W700, oneLine = true)
                Row {
                    Txt(if (open.chained) repliesLabel(t.replies) else trf("Thread in #{channel}", "channel" to channel?.name.orEmpty()), c.muted, 12.sp, Modifier.weight(1f, fill = false), oneLine = true)
                    if (t.status == "solved") Txt(" · " + tr("Solved"), c.success, 12.sp, weight = FontWeight.W600)
                    if (!t.takesReplies) Txt(" · " + tr("Closed"), c.muted, 12.sp)
                }
            }
        }
        if (moderate && open.gone == null) Box(
            Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).semantics { contentDescription = tr("More for this topic") }.clickable(role = Role.Button) {
                val options = listOfNotNull(
                    if (t.status == null || t.status == "open") SheetOption(tr("Mark solved")) { connection.setThreadStatus("solved") } else SheetOption(tr("Reopen")) { connection.setThreadStatus("open") },
                    SheetOption(tr("Close topic")) { connection.setThreadStatus("closed") }.takeIf { t.status != "closed" },
                )
                shell.sheet = Sheet(t.title ?: tr("Thread"), tr("Nothing is deleted, and you can open it again."), options)
            },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.DotsThreeVerticalBold, 20.dp, c.text) }
    }
}

@Composable
private fun ThreadList(shell: Shell, connection: ServerConnection, open: OpenThread, conversation: Conversation?, below: Dp) {
    val c = colors
    val replies = remember(open.replies, connection.blocked) { connection.unblocked(open.replies) }
    val newestFirst = replies.asReversed()
    val list = rememberLazyListState()
    val follow = remember(list) { Follow(list) }
    LaunchedEffect(newestFirst.firstOrNull()?.id) { follow.arrived(newestFirst.firstOrNull()?.sender == connection.me) }
    val lit = lit(shell, list, open.root != null || replies.isNotEmpty()) { id -> newestFirst.indexOfFirst { it.id == id }.takeIf { it >= 0 } ?: if (id == open.root?.id) newestFirst.size + 1 else -1 }
    val byId = remember(open.root, replies) { (replies + listOfNotNull(open.root)).associateBy { it.id } }
    val pinned = if (open.chained) pinnedIn(connection, open.summary.conversationId) else emptySet()
    val row: @Composable (ChatMessage, MessagePlace, Boolean) -> Unit = { m, place, replies ->
        val named = @Composable { it: ChatMessage -> if (conversation == null) it else connection.named(it, conversation) }
        val shown = named(m)
        MessageView(
            shell, connection, shown, place, parent = byId[m.replyTo]?.let { named(it) }, named = conversation == null || conversation.kind == "group", pinned = m.id in pinned, threads = replies, answer = m.id == open.summary.answer, lit = lit == m.id,
            jump = m.replyTo?.takeIf { it in byId }?.let { id -> { shell.jumpTo = id } },
            reply = ({ connection.replying["${m.conversation}/${open.summary.threadId}"] = shown }).takeIf { replies && canReplyTo(m) && connection.dmStates[m.id] == null && connection.may(m.conversation, "send_messages") },
        )
    }
    val places = remember(replies) { messagePlaces(replies) }
    LazyColumn(Modifier.fillMaxSize(), list, reverseLayout = true, contentPadding = PaddingValues(top = space(3), bottom = below + space(3))) {
        itemsIndexed(newestFirst, key = { _, m -> m.id }) { i, m ->
            row(m, places[replies.lastIndex - i], true)
        }
        item(key = "count") {
            if (open.chained) Unit else if (open.summary.replies > 0) Txt(repliesLabel(open.summary.replies), c.muted, 12.sp, Modifier.padding(start = space(4), top = space(3)), weight = FontWeight.W600)
            else if (replies.isEmpty() && open.root != null) Txt(tr("No replies yet. Start the conversation."), c.muted, 14.sp, Modifier.padding(space(4)))
        }
        item(key = "root") {
            val shape = RoundedCornerShape(18.dp)
            Box(Modifier.padding(horizontal = space(3)).fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape).padding(vertical = space(2))) {
                open.root?.let { row(it, MessagePlace(null, null, first = true, last = true), open.chained) } ?: Txt(tr("The message this thread started from is gone."), c.muted, 14.sp, Modifier.padding(space(4)))
            }
        }
        if (open.hasOlder) item(key = "older") {
            Box(Modifier.fillMaxWidth().padding(space(4)), contentAlignment = Alignment.Center) { Spinner(c.muted) }
            LaunchedEffect(Unit) { connection.olderReplies() }
        }
    }
}
