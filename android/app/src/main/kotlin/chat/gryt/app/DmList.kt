package chat.gryt.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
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
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import chat.gryt.core.trn
import java.time.Duration
import java.time.Instant
import kotlinx.coroutines.delay

data class DmHit(val conversation: String, val message: String, val sender: String, val text: String, val createdAt: String)

class HeldRow(val entry: DmEntry, val bounds: Rect)

val DmEntry.key get() = "$host/${conversation.id}"

fun shortAgo(iso: String?, now: Instant = Instant.now()): String {
    val at = iso?.let { runCatching { Instant.parse(it) }.getOrNull() } ?: return ""
    val minutes = Duration.between(at, now).toMinutes().coerceAtLeast(0)
    return when {
        minutes < 1 -> tr("now")
        minutes < 60 -> trf("{count}m", "count" to minutes)
        minutes < 1440 -> trf("{count}h", "count" to minutes / 60)
        minutes < 10080 -> trf("{count}d", "count" to minutes / 1440)
        else -> trf("{count}w", "count" to minutes / 10080)
    }
}

// Pins in the order they were made, and hidden ones left out until somebody writes.
fun <T> dmRows(all: List<T>, pins: List<String>, hidden: Map<String, String>, key: (T) -> String, last: (T) -> String?): List<T> {
    val shown = all.filter { e -> hidden[key(e)]?.let { it < last(e).orEmpty() } ?: true }
    return pins.mapNotNull { p -> shown.firstOrNull { key(it) == p } } + shown.filter { key(it) !in pins }
}

fun Shell.muted(e: DmEntry) = notify?.level(e.host, e.conversation.id) == "none"

fun Shell.unread(e: DmEntry) = e.key in unreadDms || (e.connection.unread[e.conversation.id] ?: 0) > 0 || inboxUnread(e.host, e.conversation.id)

val Shell.dmsWaiting get() = dmEntries(this).count { !muted(it) && unread(it) }

fun Shell.readDm(target: DmTarget) {
    val key = "${target.host}/${target.id}"
    if (key in unreadDms) markDmUnread(key, false)
    connections[target.host]?.takeIf { (it.unread[target.id] ?: 0) > 0 }?.markRead(target.id)
    readInbox(target.host, target.id)
}

@Composable
fun MessagesScreen(shell: Shell) {
    val c = colors
    val focus = LocalFocusManager.current
    var query by remember { mutableStateOf("") }
    var typing by remember { mutableStateOf(false) }
    val searching = typing || query.isNotEmpty()
    val done = { query = ""; focus.clearFocus() }
    LaunchedEffect(shell.tab) { if (shell.tab != Tab.Messages) done() }
    BackHandler(searching && shell.tab == Tab.Messages && shell.openDm == null) { done() }
    Column(Modifier.fillMaxSize().background(c.bg).padding(WindowInsets.statusBars.asPaddingValues())) {
        if (!searching) Box(Modifier.fillMaxWidth().padding(horizontal = space(4)).height(TAB_HEADER), contentAlignment = Alignment.Center) {
            Txt(shell.shownName ?: tr("Messages"), c.text, 20.sp, Modifier.padding(horizontal = 56.dp).semantics { heading() }, weight = FontWeight.W700, oneLine = true)
            HeaderButton(Icon.PlusBold, tr("New message"), Modifier.align(Alignment.CenterEnd)) {
                if (shell.server == null) shell.show(tr("Join a server first"), tr("People you can write to are on your servers.")) else shell.newMessageOpen = true
            }
        }
        Row(
            Modifier.fillMaxWidth().padding(horizontal = space(4)).padding(top = if (searching) space(2) else 0.dp, bottom = space(1.5f)),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3)),
        ) {
            SearchPill(query, tr("Search"), Modifier.weight(1f).onFocusChanged { typing = it.hasFocus }) { query = it }
            if (searching) Box(Modifier.clickable(remember { MutableInteractionSource() }, null, role = Role.Button) { done() }.padding(vertical = space(2))) { Txt(tr("Cancel"), c.text, 16.sp) }
        }
        if (searching) DmResults(shell, query.trim()) { focus.clearFocus() } else ChatList(shell)
    }
}

@Composable
private fun ChatList(shell: Shell) {
    val c = colors
    val all = dmEntries(shell).filter { it.conversation.kind == "group" || it.conversation.lastMessageAt != null }
    val rows = dmRows(all, shell.pinnedDms, shell.hiddenDms, { it.key }, { it.conversation.lastMessageAt })
    val clashes = all.filter { it.conversation.kind != "group" }.groupBy { it.conversation.title }.filterValues { it.size > 1 }.keys
    val friends = shell.friendsWithout(rows)
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = Bar.space() + space(6))) {
        if (rows.isNotEmpty() || friends.isEmpty() || shell.messagesAsked + shell.friendsAsked > 0) item { ListTitle(tr("Messages")) }
        item { AskEntries(shell) }
        if (rows.isEmpty() && friends.isEmpty()) item { Txt(tr("No conversations yet."), c.muted, 14.sp, Modifier.padding(space(4))) }
        items(rows, key = { it.key }) { e ->
            WithServerEmoji(shell, e.connection) {
                ChatRow(shell, e, e.conversation.title in clashes, e.key in shell.pinnedDms, Modifier.animateItem(), hold = { shell.heldDm = HeldRow(e, it) }) { shell.openDm = DmTarget(e.host, e.conversation.id) }
            }
        }
        if (friends.isNotEmpty()) item { ListTitle(tr("Friends")) }
        items(friends, key = { "friend/${it.host}/${it.person.id}" }) { f ->
            FriendRow(shell, f, f.name in clashes || friends.count { it.name == f.name } > 1, Modifier.animateItem())
        }
    }
}

// One row of the list: a face, a name with a line under it, and what's marked at the end.
@Composable
fun ListLine(modifier: Modifier, title: String, server: String? = null, line: String = "", ago: String = "", unread: Boolean = false, tail: @Composable () -> Unit = {}, face: @Composable () -> Unit) {
    val c = colors
    Row(
        modifier.fillMaxWidth().padding(horizontal = space(4), vertical = space(2)),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        face()
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(3.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Txt(title, c.text, 16.sp, Modifier.weight(1f, fill = false), weight = if (unread) FontWeight.W700 else FontWeight.W500, oneLine = true)
                server?.let { Txt("· $it", c.muted, 14.sp, oneLine = true) }
            }
            if (line.isNotEmpty() || ago.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                if (line.isNotEmpty()) Txt(line, if (unread) c.text else c.muted, 14.5.sp, Modifier.weight(1f, fill = false), weight = if (unread) FontWeight.W600 else FontWeight.W400, oneLine = true)
                if (ago.isNotEmpty()) Txt(if (line.isEmpty()) ago else "· $ago", c.muted, 14.5.sp, oneLine = true)
            }
        }
        tail()
    }
}

@Composable
fun SearchPill(value: String, label: String, modifier: Modifier = Modifier, onChange: (String) -> Unit) {
    val c = colors
    BasicTextField(
        value, onChange,
        modifier.fillMaxWidth().semantics { contentDescription = label },
        textStyle = TextStyle(color = c.text, fontSize = 16.sp, fontFamily = Atkinson),
        singleLine = true,
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        cursorBrush = SolidColor(c.accent),
        decorationBox = { inner ->
            Row(
                Modifier.fillMaxWidth().height(44.dp).clip(CircleShape).background(c.text.copy(alpha = 0.07f)).padding(horizontal = space(4)),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                IconView(Icon.MagnifyingGlassBold, 18.dp, c.muted)
                Box(Modifier.weight(1f)) {
                    if (value.isEmpty()) Txt(label, c.muted, 16.sp, oneLine = true)
                    inner()
                }
            }
        },
    )
}

@Composable
fun DmFace(shell: Shell, connection: ServerConnection, conversation: Conversation, size: Dp = 56.dp) {
    val people = if (conversation.kind == "group" && conversation.members.size > 1) conversation.members.take(2).map { it.id } else listOf(conversation.other?.id ?: conversation.members.firstOrNull()?.id)
    Faces(people.map { shell.picture(connection, it) }, size)
}

// One person's picture, or two overlapping.
@Composable
fun Faces(pictures: List<ImageBitmap?>, size: Dp = 56.dp) {
    if (pictures.size > 1) Box(Modifier.size(size)) {
        Avatar(size * 0.68f, picture = pictures[0])
        Box(Modifier.align(Alignment.BottomEnd).background(colors.bg, CircleShape).padding(2.dp)) { Avatar(size * 0.68f, picture = pictures[1]) }
    } else Avatar(size, picture = pictures.firstOrNull())
}

@Composable
fun ChatRow(shell: Shell, entry: DmEntry, server: Boolean, pinned: Boolean, modifier: Modifier = Modifier, hold: ((Rect) -> Unit)? = null, open: () -> Unit) {
    val c = colors
    val conversation = entry.conversation
    val muted = shell.muted(entry)
    val unread = !muted && shell.unread(entry)
    val line = conversation.preview?.replace(MENTION, "$1") ?: if (conversation.kind == "group") trn(conversation.members.size + 1, "{count} person", "{count} people") else ""
    val ago = shortAgo(conversation.lastMessageAt)
    val bounds = remember { arrayOf(Rect.Zero) }
    val presence = if (conversation.kind == "group") null else entry.connection.member(conversation.other?.id)?.presence
    val said = listOfNotNull(conversation.title, if (unread) tr("unread") else null, presence?.let { STATUS_LABEL[it] }?.let(::tr), line, ago).filter { it.isNotEmpty() }.joinToString(", ")
    ListLine(
        modifier.fillMaxWidth().onGloballyPositioned { bounds[0] = it.boundsInRoot() }
            .then(if (hold != null) Modifier.onHold(entry.key) { hold(bounds[0]) } else Modifier)
            .clickable(role = Role.Button, onClick = open).semantics(mergeDescendants = true) { contentDescription = said },
        conversation.title, if (server) shell.serverName(entry.host) else null, line, ago, unread,
        tail = {
            if (muted) IconView(Icon.BellSlashFill, 16.dp, c.muted)
            if (pinned) IconView(Icon.PushPinFill, 16.dp, c.muted)
            if (unread) Box(Modifier.size(9.dp).background(c.accent, CircleShape))
        },
    ) { WithPresence(presence) { DmFace(shell, entry.connection, conversation) } }
}

// The held chat lifts off the list, with what you can do under it.
@Composable
fun ChatRowMenu(shell: Shell, held: HeldRow) {
    val c = colors
    val e = held.entry
    val close = { shell.heldDm = null }
    val unread = shell.unread(e)
    val pinned = e.key in shell.pinnedDms
    val muted = shell.muted(e)
    val target = DmTarget(e.host, e.conversation.id)
    val actions = listOfNotNull(
        if (unread) Action(tr("Mark as read"), Icon.CheckCircleFill) { shell.readDm(target) } else Action(tr("Mark as unread"), Icon.ChatCircleDotsFill) { shell.markDmUnread(e.key, true) },
        Action(if (pinned) tr("Unpin") else tr("Pin"), if (pinned) Icon.PushPinSlashFill else Icon.PushPinFill) { shell.pinDm(e.key, !pinned) },
        Action(if (muted) tr("Unmute") else tr("Mute"), if (muted) Icon.BellFill else Icon.BellSlashFill) {
            shell.setNotify(mapOf("host" to e.host, "conversation_id" to e.conversation.id) + if (muted) emptyMap() else mapOf("level" to "none"))
        },
        if (e.conversation.kind == "group") Action(tr("Group settings"), Icon.UsersThreeFill) { shell.groupSettings = target } else null,
        Action(tr("Hide"), Icon.EyeSlashFill, danger = true) {
            shell.hideDm(e.key, e.conversation.lastMessageAt)
            shell.show(tr("Hidden on this phone"), tr("It comes back when either of you writes. Search finds it too."))
        },
    )
    HoldLift(held.bounds, actions, close) {
        Box(Modifier.padding(horizontal = 10.dp).background(c.surface, RoundedCornerShape(18.dp))) { WithServerEmoji(shell, e.connection) { ChatRow(shell, e, false, pinned, open = close) } }
    }
}

class PersonPick(val host: String, val connection: ServerConnection, val id: String, val name: String) {
    val key get() = "$host/$id"
}

// Everybody you can write to: friends first, then the ones you've written with, then the rest by name.
fun Shell.people(): List<PersonPick> {
    val written = dmEntries(this).filter { it.conversation.kind != "group" }.mapIndexedNotNull { i, e -> e.conversation.other?.let { "${e.host}/${it.id}" to i } }.toMap()
    return servers.mapNotNull { s -> connections[s.host]?.let { s.host to it } }.flatMap { (host, conn) ->
        val friends = conn.friends.map { it.id }.toSet()
        conn.members.filter { conn.me != null && it.id != conn.me && (conn.reachable?.contains(it.id) != false || it.id in friends) }
            .map { Triple(if (it.id in friends) 0 else 1, written["$host/${it.id}"] ?: Int.MAX_VALUE, PersonPick(host, conn, it.id, it.name)) }
    }.sortedWith(compareBy({ it.first }, { it.second }, { it.third.name.lowercase() }, { it.third.host })).map { it.third }
}

fun Shell.askReachable() = connections.values.filter { it.status == ConnectionStatus.Ready }.forEach { it.askReachable() }

@Composable
fun PersonRow(shell: Shell, person: PersonPick, picked: Boolean? = null, onClick: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().clickable(role = if (picked == null) Role.Button else Role.Checkbox, onClick = onClick)
            .semantics(mergeDescendants = true) { contentDescription = trf("{name} on {server}", "name" to person.name, "server" to shell.serverName(person.host)) + if (picked == true) ", " + tr("picked") else "" }
            .padding(horizontal = space(4), vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Avatar(46.dp, picture = shell.picture(person.connection, person.id))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
            Txt(person.name, c.text, 16.sp, weight = FontWeight.W600, oneLine = true)
            Txt(shell.serverName(person.host), c.muted, 14.sp, oneLine = true)
        }
        picked?.let { PickMark(it) }
    }
}

@Composable
fun ListTitle(title: String) = Txt(title, colors.text, 17.sp, Modifier.padding(start = space(4), end = space(4), top = space(4), bottom = space(1.5f)).semantics { heading() }, weight = FontWeight.W700)

// A message in a chat on this phone, or in a channel on one of the servers.
private class Hit(val host: String, val connection: ServerConnection, val spot: Spot, val title: String, val sender: String?, val text: String, val at: String, val chat: DmEntry? = null)

private fun found(connection: ServerConnection, host: String, query: String, chats: Map<String, DmEntry>): List<Hit> {
    fun name(id: String, known: String? = null) = if (id == connection.me) tr("You") else connection.member(id)?.name ?: known
    val direct = connection.dmHits.takeIf { it.first == query }?.second.orEmpty().mapNotNull { h ->
        val chat = chats["$host/${h.conversation}"] ?: return@mapNotNull null
        val sender = if (h.sender == connection.me || chat.conversation.kind == "group") name(h.sender) else null
        Hit(host, connection, Spot(h.conversation, h.message, null), chat.conversation.title, sender, h.text, h.createdAt, chat)
    }
    val answer = connection.searchAnswer?.takeIf { connection.searched == query }?.optJSONArray("hits")?.objects().orEmpty()
    return direct + answer.mapNotNull { h ->
        val sender = h.optString("sender_id")
        val channel = connection.channels.firstOrNull { it.id == h.getString("conversation_id") } ?: return@mapNotNull null
        if (sender == "system" || connection.blocked.any { it.id == sender }) return@mapNotNull null
        Hit(host, connection, Spot(channel.id, h.getString("message_id"), h.text("thread_id")), channel.name, name(sender, h.text("name")), h.optString("snippet").ifEmpty { tr("Attachment") }, h.optString("created_at"))
    }
}

// Friends and the people you write with before you type, then chats, people and the messages on this phone.
@Composable
private fun DmResults(shell: Shell, query: String, done: () -> Unit) {
    val c = colors
    LaunchedEffect(Unit) { shell.askReachable() }
    LaunchedEffect(query) {
        delay(200)
        shell.connections.values.forEach { it.findDms(query); it.search(query) }
    }
    val needle = query.lowercase()
    val all = dmEntries(shell)
    val chats = if (needle.isEmpty()) emptyList() else all.filter { it.conversation.title.lowercase().contains(needle) }
    val written = chats.mapNotNull { e -> e.conversation.other?.let { "${e.host}/${it.id}" } }.toSet()
    val people = shell.people().filter { needle.isEmpty() || it.name.lowercase().contains(needle) && it.key !in written }
    val chatsByKey = all.associateBy { it.key }
    val hits = if (needle.isEmpty()) emptyList() else shell.connections.entries.flatMap { (host, it) -> found(it, host, query, chatsByKey) }.sortedByDescending { it.at }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = Bar.space() + space(6))) {
        if (chats.isNotEmpty()) item { ListTitle(tr("Chats")) }
        items(chats, key = { "c/${it.key}" }) { e -> WithServerEmoji(shell, e.connection) { ChatRow(shell, e, true, false) { done(); shell.openDm = DmTarget(e.host, e.conversation.id) } } }
        if (people.isNotEmpty()) item { ListTitle(if (needle.isEmpty()) tr("Suggested") else tr("People")) }
        items(people, key = { "p/${it.key}" }) { p -> WithServerEmoji(shell, p.connection) { PersonRow(shell, p) { done(); p.connection.startDm(p.id) } } }
        if (hits.isNotEmpty()) item { ListTitle(tr("Messages")) }
        items(hits, key = { "m/${it.host}/${it.spot.message}" }) { h ->
            WithServerEmoji(shell, h.connection) {
                FoundMessage(shell, h) {
                    done()
                    if (h.chat == null) return@FoundMessage shell.openChannel(h.host, h.spot)
                    shell.jumpTo = h.spot.message
                    shell.openDm = DmTarget(h.host, h.spot.conversation)
                }
            }
        }
        if (chats.isEmpty() && people.isEmpty() && hits.isEmpty()) item { Txt(if (needle.isEmpty()) tr("Search your chats, people and messages.") else trf("Nothing matches “{query}”.", "query" to query), c.muted, 14.sp, Modifier.padding(space(4))) }
    }
}

@Composable
private fun FoundMessage(shell: Shell, h: Hit, onClick: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).padding(horizontal = space(4), vertical = space(2)),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        if (h.chat != null) DmFace(shell, h.connection, h.chat.conversation, 46.dp)
        else shell.servers.firstOrNull { it.host == h.host }?.let { ServerIcon(shell, it, 46.dp) }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Txt(h.title, c.text, 16.sp, Modifier.weight(1f, fill = false), weight = FontWeight.W600, oneLine = true)
                    if (h.chat == null) Txt("· ${shell.serverName(h.host)}", c.muted, 14.sp, oneLine = true)
                }
                Txt(shortAgo(h.at), c.muted, 13.sp)
            }
            Txt(marked(h.sender?.let { "$it: " }.orEmpty(), h.text, SpanStyle(color = c.text, fontWeight = FontWeight.W700)), c.muted, 14.5.sp, maxLines = 2)
        }
    }
}

// The match sits between U+0002 and U+0003.
fun marked(from: String, text: String, style: SpanStyle) = buildAnnotatedString {
    append(from)
    val (before, rest) = text.substringBefore('\u0002') to text.substringAfter('\u0002', "")
    append(before)
    if (rest.isNotEmpty()) {
        withStyle(style) { append(rest.substringBefore('\u0003')) }
        append(rest.substringAfter('\u0003', ""))
    }
}
