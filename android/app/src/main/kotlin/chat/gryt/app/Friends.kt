package chat.gryt.app

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.msg
import chat.gryt.core.tr
import chat.gryt.core.trf

class FriendEntry(val host: String, val connection: ServerConnection, val person: Person, val name: String) {
    val presence get() = connection.member(person.id)?.presence
}

val STATUS_LABEL = mapOf("in_voice" to msg("In Voice"), "online" to msg("Online"), "afk" to msg("AFK"), "offline" to msg("Offline"))

private fun Shell.friendEntries(list: (ServerConnection) -> List<Person>) = servers.mapNotNull { s -> connections[s.host]?.let { s.host to it } }.flatMap { (host, conn) ->
    list(conn).map { p -> FriendEntry(host, conn, p, p.nickname ?: conn.member(p.id)?.name ?: tr("Somebody")) }
}

@Composable
fun RequestsScreen(shell: Shell) {
    val incoming = shell.friendEntries { it.incoming }
    val unconfirmed = shell.friendEntries { it.unconfirmed }
    FriendsPage(tr("Friend requests"), if (incoming.isEmpty() && unconfirmed.isEmpty()) tr("No friend requests.") else null, { shell.requestsOpen = false }) {
        items(incoming, key = { "in/${it.host}/${it.person.id}" }) { f ->
            Request(shell, f, tr("Wants to be friends")) {
                GrytButton(tr("Accept"), size = ButtonSize.Small) { f.connection.friend("accept", f.person.id) }
                GrytButton(tr("Decline"), Tone.Neutral, size = ButtonSize.Small) { f.connection.friend("decline", f.person.id) }
            }
        }
        items(unconfirmed, key = { "un/${it.host}/${it.person.id}" }) { f ->
            Request(shell, f, tr("The server says you’re friends. Until you add them here, they can’t call you on this phone.")) {
                GrytButton(tr("Add"), size = ButtonSize.Small) { f.connection.confirmFriend(f.person.id) }
                GrytButton(tr("Remove"), Tone.Neutral, size = ButtonSize.Small) { f.connection.friend("remove", f.person.id) }
            }
        }
    }
}

@Composable
fun MessageRequestsScreen(shell: Shell) {
    LaunchedEffect(shell.openDm) { if (shell.openDm != null) shell.messageRequestsOpen = false }
    val waiting = shell.servers.mapNotNull { s -> shell.connections[s.host]?.let { s.host to it } }.flatMap { (host, conn) ->
        conn.messageRequests.map { FriendEntry(host, conn, it.person, it.person.nickname ?: tr("Somebody")) to it }
    }
    FriendsPage(tr("Message requests"), if (waiting.isEmpty()) tr("No message requests.") else null, { shell.messageRequestsOpen = false }) {
        items(waiting, key = { (f, request) -> "${f.host}/${request.id}" }) { (f, request) ->
            val options = listOfNotNull(
                SheetOption(tr("Accept")) { f.connection.answer(request, true) },
                SheetOption(tr("Delete")) { f.connection.answer(request, false) },
                SheetOption(tr("Block"), destructive = true) { f.connection.block(f.person.id) }.takeIf { !request.group },
            )
            Request(shell, f, request.text, colors.text, { shell.sheet = Sheet(f.name, null, options) }) {
                GrytButton(tr("Accept"), size = ButtonSize.Small) { f.connection.answer(request, true) }
                GrytButton(tr("Delete"), Tone.Neutral, size = ButtonSize.Small) { f.connection.answer(request, false) }
            }
        }
    }
}

// Who you've blocked, on every server you're on.
@Composable
fun BlockedPeople(shell: Shell) {
    val blocked = shell.friendEntries { it.blocked }
    if (blocked.isEmpty()) return
    YouGroup(tr("Blocked")) {
        blocked.forEach { b ->
            Row(Modifier.fillMaxWidth().padding(horizontal = space(4), vertical = space(2.5f)), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3))) {
                FriendFace(shell, b, shell.serverName(b.host), Modifier.weight(1f))
                GrytButton(tr("Unblock"), Tone.Neutral, size = ButtonSize.Small) { b.connection.block(b.person.id, false) }
            }
        }
    }
}

val Shell.messagesAsked get() = connections.values.sumOf { it.messageRequests.size }
val Shell.friendsAsked get() = connections.values.sumOf { it.incoming.size + it.unconfirmed.size }

// The rows over your chats while somebody waits for an answer.
@Composable
fun AskEntries(shell: Shell) = Column {
    AskEntry(Icon.ChatsTeardropFill, tr("Message requests"), shell.messagesAsked) { shell.messageRequestsOpen = true }
    AskEntry(Icon.UserPlusFill, tr("Friend requests"), shell.friendsAsked) { shell.requestsOpen = true }
}

@Composable
private fun AskEntry(icon: Icon, title: String, count: Int, open: () -> Unit) {
    val c = colors
    if (count > 0) ListLine(
        Modifier.clickable(role = Role.Button, onClick = open).semantics(mergeDescendants = true) {}, title,
        tail = { Box(Modifier.background(c.text.copy(alpha = 0.07f), CircleShape).padding(horizontal = 8.dp, vertical = 2.dp)) { Txt("$count", c.text, 13.sp, weight = FontWeight.W700) } },
    ) { Box(Modifier.size(56.dp).background(c.text.copy(alpha = 0.07f), CircleShape), contentAlignment = Alignment.Center) { IconView(icon, 22.dp, c.muted) } }
}

// Friends with no chat in the list, who's around first. A chat you hid counts as none.
fun Shell.friendsWithout(listed: List<DmEntry>): List<FriendEntry> {
    val written = listed.filter { it.conversation.kind != "group" }.map { "${it.host}/${it.conversation.other?.id}" }.toSet()
    val rank = listOf("in_voice", "online", "afk")
    return friendEntries { it.friends }.filter { "${it.host}/${it.person.id}" !in written }
        .sortedWith(compareBy({ rank.indexOf(it.presence).let { i -> if (i < 0) rank.size else i } }, { it.name.lowercase() }, { it.host }))
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun FriendRow(shell: Shell, f: FriendEntry, server: Boolean, modifier: Modifier = Modifier) {
    val status = f.presence?.let { STATUS_LABEL[it] }?.let(::tr) ?: shell.serverName(f.host)
    val remove = { shell.sheet = Sheet(f.name, null, listOf(SheetOption(tr("Remove friend"), destructive = true) { f.connection.friend("remove", f.person.id) })) }
    ListLine(
        modifier.combinedClickable(role = Role.Button, onLongClickLabel = tr("Remove friend"), onLongClick = remove) { f.connection.startDm(f.person.id) }
            .semantics(mergeDescendants = true) { contentDescription = "${f.name}, $status" },
        f.name, if (server) shell.serverName(f.host) else null, status,
    ) { WithPresence(f.presence) { Avatar(56.dp, picture = shell.picture(f.connection, f.person.id)) } }
}

@Composable
fun WithPresence(presence: String?, face: @Composable () -> Unit) = Box {
    face()
    presence?.let { Box(Modifier.align(Alignment.BottomEnd).offset(1.dp, 1.dp).background(colors.bg, CircleShape).padding(3.dp).size(10.dp).background(if (it == "offline") colors.muted else presenceColor(it), CircleShape)) }
}

class FriendStep(val icon: Icon, val label: String, val run: () -> Unit)

// What you can do about being friends with somebody who isn't yet.
fun ServerConnection.friendSteps(id: String): List<FriendStep> {
    fun List<Person>.has() = any { it.id == id }
    return when {
        friends.has() -> emptyList()
        unconfirmed.has() -> listOf(FriendStep(Icon.UserPlusFill, tr("Add friend")) { confirmFriend(id) })
        outgoing.has() -> listOf(FriendStep(Icon.ClockFill, tr("Cancel friend request")) { friend("cancel", id) })
        incoming.has() -> listOf(FriendStep(Icon.CheckBold, tr("Accept friend request")) { friend("accept", id) }, FriendStep(Icon.XBold, tr("Decline friend request")) { friend("decline", id) })
        else -> listOf(FriendStep(Icon.UserPlusFill, tr("Add friend")) { friend("request", id) })
    }
}

@Composable
private fun FriendsPage(title: String, empty: String?, back: () -> Unit, rows: LazyListScope.() -> Unit) = Page(title, back) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = Bar.space() + space(6))) {
        rows()
        empty?.let { item { Txt(it, colors.muted, 14.sp, Modifier.padding(space(4))) } }
    }
}

@Composable
private fun FriendFace(shell: Shell, f: FriendEntry, line: String, modifier: Modifier = Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3))) {
        Avatar(40.dp, picture = shell.picture(f.connection, f.person.id))
        Column(Modifier.weight(1f)) {
            Txt(f.name, colors.text, 15.sp, weight = FontWeight.W600, oneLine = true)
            Txt(line, colors.muted, 13.sp, oneLine = true)
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Request(shell: Shell, f: FriendEntry, line: String?, ink: Color = colors.muted, held: (() -> Unit)? = null, actions: @Composable () -> Unit) {
    val hold = if (held == null) Modifier else Modifier.combinedClickable(onLongClickLabel = tr("More"), onLongClick = held) {}
    Column(Modifier.fillMaxWidth().then(hold).padding(horizontal = space(4), vertical = space(2)), verticalArrangement = Arrangement.spacedBy(space(1.5f))) {
        FriendFace(shell, f, shell.serverName(f.host))
        line?.let { Txt(it, ink, if (held == null) 13.sp else 15.sp, Modifier.padding(start = 52.dp), maxLines = 8) }
        Row(Modifier.padding(start = 52.dp), horizontalArrangement = Arrangement.spacedBy(space(2))) { actions() }
    }
}

fun memberSheet(shell: Shell, member: Member, conn: ServerConnection): Sheet? {
    if (member.id == conn.me) return null
    val message = SheetOption(tr("Message")) {
        shell.membersOpen = false
        conn.startDm(member.id)
    }
    val remove = SheetOption(tr("Remove friend"), destructive = true) { conn.friend("remove", member.id) }.takeIf { (conn.friends + conn.unconfirmed).any { it.id == member.id } }
    val friend = conn.friendSteps(member.id).map { step -> SheetOption(step.label) { step.run() } } + listOfNotNull(remove)
    val block = if (conn.blocked.any { it.id == member.id }) SheetOption(tr("Unblock")) { conn.block(member.id, false) } else SheetOption(tr("Block"), destructive = true) { conn.block(member.id) }
    val talking = shell.openDm?.let { t -> conn.conversations.firstOrNull { it.id == t.id && it.kind != "group" } }?.other?.id == member.id
    return Sheet(member.name, null, listOfNotNull(message.takeIf { !talking }) + friend + block + moderationOptions(shell, conn, member))
}
