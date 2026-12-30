package chat.gryt.app

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import org.json.JSONObject
import java.util.TimeZone

class Inbox(val unseen: Int = 0, val requests: InboxRequests? = null, val messageRequests: InboxRequests? = null, val groups: List<InboxGroup> = emptyList())

class InboxRequests(val kind: String, val title: String, val line: String, val people: List<Pair<String, String>>, val unread: Boolean)

class InboxGroup(val title: String, val rows: List<InboxItem>, val short: Int?)

class Spot(val conversation: String, val message: String, val thread: String?)

class InboxItem(
    val id: String, val kind: String, val badge: String, val emoji: String?, val host: String, val conversation: String?, val message: String, val thread: String?,
    val people: List<String>, val parts: List<Pair<String, Boolean>>, val age: String, val picture: MessageFile?, val read: Boolean,
)

fun inboxOf(e: JSONObject) = Inbox(
    e.getInt("unseen"),
    e.optJSONObject("requests")?.let(::inboxRequests),
    e.optJSONObject("message_requests")?.let(::inboxRequests),
    e.getJSONArray("groups").objects().map { g -> InboxGroup(g.getString("title"), g.getJSONArray("rows").objects().map(::inboxItem), g.optInt("short").takeIf { it > 0 }) },
)

private fun inboxRequests(r: JSONObject) = InboxRequests(r.getString("kind"), r.getString("title"), r.getString("line"), r.getJSONArray("people").objects().map { it.getString("host") to it.getString("id") }, r.getBoolean("unread"))

private fun inboxItem(r: JSONObject) = InboxItem(
    r.getString("id"), r.getString("kind"), r.getString("badge"), r.text("emoji"), r.getString("host"), r.text("conversation_id"), r.getString("message_id"), r.text("thread_id"),
    r.getJSONArray("people").let { a -> List(a.length()) { a.getString(it) } }, r.getJSONArray("parts").objects().map { it.getString("text") to it.getBoolean("bold") },
    r.getString("age"), r.optJSONObject("picture")?.let(::messageFile), r.getBoolean("read"),
)

private val Inbox.unread get() = groups.flatMap { it.rows }.filter { !it.read }

// The days and ages come back in this phone's own time.
fun Shell.askInbox() = tellInbox("notices", "utc_offset" to TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000, "servers" to JSONObject(servers.associate { it.host to serverName(it.host) }))

fun Shell.openedInbox() {
    askInbox()
    tellInbox("notices_seen")
}

// What lands in the conversation on screen is read already.
fun Shell.gotInbox(new: Inbox) {
    inbox = new
    if (!foreground) return
    new.unread.filter { it.conversation != null }.forEach {
        val dm = tab == Tab.Messages && openDm == DmTarget(it.host, it.conversation!!)
        if (dm || tab == Tab.Server && activeHost == it.host && channelId == it.conversation) readInbox(it.host, it.conversation!!)
    }
    if (tab == Tab.Notifications && new.unseen > 0) tellInbox("notices_seen")
}

fun Shell.inboxUnread(host: String, conversation: String) = inbox.unread.any { it.host == host && it.conversation == conversation }

fun Shell.readInbox(host: String, conversation: String) {
    if (inboxUnread(host, conversation)) tellInbox("notices_read", "host" to host, "conversation_id" to conversation)
}

fun Shell.open(item: InboxItem) {
    if (servers.none { it.host == item.host }) return show(tr("You’ve left that server"))
    val id = item.conversation
    when {
        id == null -> {
            tellInbox("notices_read", "host" to item.host, "kind" to item.kind)
            tab = Tab.You
        }
        item.kind == "channel" -> openChannel(item.host, Spot(id, item.message, item.thread))
        else -> {
            jumpTo = item.message.takeIf { item.kind in listOf("dm", "group", "reaction") }
            tab = Tab.Messages
            openDm = DmTarget(item.host, id)
        }
    }
}

fun Shell.openChannel(host: String, at: Spot) {
    select(host)
    channelId = at.conversation
    spot = at
    tab = Tab.Server
}

@Composable
fun InboxScreen(shell: Shell) {
    val c = colors
    val inbox = shell.inbox
    var all by remember { mutableStateOf(false) }
    LaunchedEffect(shell.tab) { if (shell.tab == Tab.Notifications) shell.openedInbox() }
    Column(Modifier.fillMaxSize().background(c.bg).padding(WindowInsets.statusBars.asPaddingValues())) {
        Row(Modifier.fillMaxWidth().padding(start = space(4), end = space(4), top = space(2), bottom = space(1)), verticalAlignment = Alignment.CenterVertically) {
            Txt(tr("Notifications"), c.text, 28.sp, Modifier.weight(1f).semantics { heading() }, weight = FontWeight.W700)
            if (inbox.groups.isNotEmpty()) Box(Modifier.clickable(remember { MutableInteractionSource() }, null, role = Role.Button) { shell.tellInbox("notices_clear") }.padding(vertical = space(2))) { Txt(tr("Clear"), c.muted, 15.sp, weight = FontWeight.W600) }
        }
        if (inbox.groups.isEmpty() && inbox.requests == null && inbox.messageRequests == null) return@Column Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.spacedBy(space(3), Alignment.CenterVertically), horizontalAlignment = Alignment.CenterHorizontally) {
            IconView(Icon.BellFill, 40.dp, c.muted)
            Txt(tr("Nothing yet"), c.text, 17.sp, weight = FontWeight.W600)
        }
        Box(Modifier.fillMaxSize()) {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = Bar.space() + space(6))) {
                // Always there, or a row that turns up later lands above the top of the list.
                item("requests") {
                    Column(Modifier.padding(top = space(1))) {
                        inbox.requests?.let { RequestsRow(shell, it) { shell.requestsOpen = true } }
                        inbox.messageRequests?.let { RequestsRow(shell, it) { shell.messageRequestsOpen = true } }
                    }
                }
                inbox.groups.forEach { group ->
                    item(group.title) { Box(Modifier.padding(top = space(2))) { ListTitle(group.title) } }
                    items(if (all) group.rows else group.rows.take(group.short ?: Int.MAX_VALUE), key = { it.id }) { WithServerEmoji(shell, shell.connections[it.host]) { InboxRow(shell, it) } }
                    if (group.short != null && !all) item("more") {
                        Row(Modifier.fillMaxWidth().clickable(role = Role.Button) { all = true }.height(48.dp), Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
                            Txt(tr("Show more"), c.muted, 15.sp, weight = FontWeight.W600)
                            IconView(Icon.CaretDownBold, 14.dp, c.muted)
                        }
                    }
                }
            }
            Box(Modifier.fillMaxWidth().height(20.dp).background(Brush.verticalGradient(listOf(c.bg, c.bg.copy(alpha = 0f)))))
        }
    }
}

@Composable
private fun Dot() = Box(Modifier.size(9.dp).background(colors.accent, CircleShape).semantics { contentDescription = tr("Unread") })

@Composable
private fun RequestsRow(shell: Shell, requests: InboxRequests, open: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button) {
            open()
            if (requests.unread) shell.tellInbox("notices_read", "kind" to requests.kind)
        }.padding(horizontal = space(4), vertical = 10.dp),
        Arrangement.spacedBy(space(3)), Alignment.CenterVertically,
    ) {
        Faces(requests.people.map { (host, id) -> shell.picture(shell.connections[host], id) })
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            Txt(requests.title, c.text, 16.sp, weight = FontWeight.W700)
            Txt(requests.line, c.muted, 15.sp, oneLine = true)
        }
        if (requests.unread) Dot()
        IconView(Icon.CaretRightBold, 16.dp, c.muted)
    }
}

@Composable
private fun InboxRow(shell: Shell, item: InboxItem) {
    val c = colors
    val conn = shell.connections[item.host]
    Row(Modifier.fillMaxWidth().clickable(role = Role.Button) { shell.open(item) }.padding(horizontal = space(4), vertical = 9.dp), Arrangement.spacedBy(space(3)), Alignment.CenterVertically) {
        when (item.badge) {
            "security" -> Disc(Icon.WarningFill, c.danger, c.onDanger)
            "device" -> Disc(Icon.DevicesFill, c.surfaceHover, c.text)
            else -> Box {
                Faces(item.people.map { shell.picture(conn, it) })
                Badge(shell, conn, item, Modifier.align(Alignment.BottomEnd).offset(4.dp, 4.dp))
            }
        }
        val line = buildAnnotatedString {
            item.parts.forEach { (text, bold) -> if (bold) withStyle(SpanStyle(fontWeight = FontWeight.W700)) { append(text) } else append(text) }
            withStyle(SpanStyle(color = c.muted)) { append(" " + item.age) }
        }
        Txt(line, c.text, 15.5.sp, Modifier.weight(1f))
        item.picture?.let { file ->
            // Asked for once the server is there, since a kept link has lapsed and needs a new one.
            val url = conn?.takeIf { it.status == ConnectionStatus.Ready }?.opened(listOf(file), shell.sealedDir)?.first()?.url
            Box(Modifier.size(44.dp, 56.dp).clip(RoundedCornerShape(8.dp)).background(c.surfaceHover)) {
                shell.image(url, PICTURE)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
            }
        }
        if (!item.read) Dot()
    }
}

@Composable
private fun Disc(icon: Icon, fill: Color, ink: Color) = Box(Modifier.size(56.dp).background(fill, CircleShape), Alignment.Center) { IconView(icon, 26.dp, ink) }

@Composable
private fun Badge(shell: Shell, conn: ServerConnection?, item: InboxItem, modifier: Modifier) {
    val c = colors
    val (icon, fill, ink) = when (item.badge) {
        "reaction" -> if (item.emoji != null) Triple(null, c.surfaceRaised, c.text) else Triple(Icon.HeartFill, c.danger, c.onDanger)
        "mention" -> Triple(Icon.AtBold, c.accent, c.onAccent)
        "reply" -> Triple(Icon.ArrowBendUpLeftBold, c.accent, c.onAccent)
        "thread" -> Triple(Icon.ChatsTeardropFill, c.accent, c.onAccent)
        "invite" -> Triple(Icon.LinkFill, c.accent, c.onAccent)
        "call" -> Triple(Icon.PhoneFill, c.danger, c.onDanger)
        else -> return
    }
    Box(modifier.background(c.bg, CircleShape).padding(2.dp).size(22.dp).background(fill, CircleShape), Alignment.Center) {
        if (icon != null) IconView(icon, 13.dp, ink) else item.emoji?.let { EmojiGlyph(it, 14, shell.image(conn?.emojiPicture(it))) }
    }
}
