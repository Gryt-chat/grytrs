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
import androidx.compose.ui.draw.clip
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

private class FriendEntry(val host: String, val connection: ServerConnection, val person: Person, val name: String)

private val STATUS_LABEL = mapOf("in_voice" to msg("In Voice"), "online" to msg("Online"), "afk" to msg("AFK"), "offline" to msg("Offline"))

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

@Composable
fun FriendsScreen(shell: Shell) {
    // Starting a chat from here opens it under this page.
    LaunchedEffect(shell.openDm) { if (shell.openDm != null) shell.friendsOpen = false }
    val friends = shell.friendEntries { it.friends }
    FriendsPage(tr("Friends"), if (friends.isEmpty()) tr("No friends yet. Hold somebody’s name in a member list to add them.") else null, { shell.friendsOpen = false }) {
        items(friends, key = { "${it.host}/${it.person.id}" }) { Friend(shell, it) }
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

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Friend(shell: Shell, f: FriendEntry) {
    val c = colors
    val presence = f.connection.member(f.person.id)?.presence
    Row(
        Modifier.fillMaxWidth().padding(horizontal = space(4), vertical = space(2)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        FriendFace(shell, f, presence?.let { STATUS_LABEL[it]?.let(::tr) } ?: shell.serverName(f.host), Modifier.weight(1f))
        Box(
            Modifier.size(36.dp).clip(CircleShape).background(c.surfaceRaised).semantics { contentDescription = trf("Message {name}", "name" to f.name) }
                .combinedClickable(
                    role = Role.Button,
                    onLongClick = { shell.sheet = Sheet(f.name, null, listOf(SheetOption(tr("Remove friend"), destructive = true) { f.connection.friend("remove", f.person.id) })) },
                ) { f.connection.startDm(f.person.id) },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.ChatTeardropText, 16.dp, c.text) }
    }
}

fun memberSheet(shell: Shell, member: Member, conn: ServerConnection): Sheet? {
    if (member.id == conn.me) return null
    val message = SheetOption(tr("Message")) {
        shell.membersOpen = false
        conn.startDm(member.id)
    }
    val friend = when {
        conn.incoming.any { it.id == member.id } -> listOf(SheetOption(tr("Accept")) { conn.friend("accept", member.id) }, SheetOption(tr("Decline")) { conn.friend("decline", member.id) })
        (conn.friends + conn.unconfirmed).any { it.id == member.id } -> listOf(SheetOption(tr("Remove friend"), destructive = true) { conn.friend("remove", member.id) })
        else -> listOf(SheetOption(tr("Add friend")) { conn.friend("request", member.id) })
    }
    val block = if (conn.blocked.any { it.id == member.id }) SheetOption(tr("Unblock")) { conn.block(member.id, false) } else SheetOption(tr("Block"), destructive = true) { conn.block(member.id) }
    val talking = shell.openDm?.let { t -> conn.conversations.firstOrNull { it.id == t.id && it.kind != "group" } }?.other?.id == member.id
    return Sheet(member.name, null, listOfNotNull(message.takeIf { !talking }) + friend + block + moderationOptions(shell, conn, member))
}
