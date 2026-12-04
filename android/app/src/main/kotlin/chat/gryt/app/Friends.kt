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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private class FriendEntry(val host: String, val connection: ServerConnection, val person: Person, val name: String)

private val STATUS_LABEL = mapOf("in_voice" to "In Voice", "online" to "Online", "afk" to "AFK", "offline" to "Offline")

@Composable
fun FriendsList(shell: Shell, needle: String) {
    val c = colors
    fun each(list: (ServerConnection) -> List<Person>) = shell.servers.mapNotNull { s -> shell.connections[s.host]?.let { s.host to it } }.flatMap { (host, conn) ->
        list(conn).map { p -> FriendEntry(host, conn, p, p.nickname ?: conn.members.firstOrNull { it.id == p.id }?.name ?: "Somebody") }
    }.filter { needle.isEmpty() || it.name.lowercase().contains(needle) }
    val incoming = each { it.incoming }
    val unconfirmed = each { it.unconfirmed }
    val friends = each { it.friends }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = Bar.space() + space(6))) {
        if (incoming.isNotEmpty() || unconfirmed.isNotEmpty()) item { SectionLabel("Requests", incoming.size + unconfirmed.size) }
        items(incoming, key = { "in/${it.host}/${it.person.id}" }) { f ->
            Request(shell, f, "Wants to be friends") {
                GrytButton("Accept", size = ButtonSize.Small) { f.connection.friend("accept", f.person.id) }
                GrytButton("Decline", Tone.Neutral, size = ButtonSize.Small) { f.connection.friend("decline", f.person.id) }
            }
        }
        items(unconfirmed, key = { "un/${it.host}/${it.person.id}" }) { f ->
            Request(shell, f, "The server says you’re friends. Until you add them here, they can’t call you on this phone.") {
                GrytButton("Add", size = ButtonSize.Small) { f.connection.confirmFriend(f.person.id) }
                GrytButton("Remove", Tone.Neutral, size = ButtonSize.Small) { f.connection.friend("remove", f.person.id) }
            }
        }
        if (friends.isNotEmpty()) item { SectionLabel("Friends", friends.size) }
        items(friends, key = { "${it.host}/${it.person.id}" }) { Friend(shell, it) }
        if (incoming.isEmpty() && unconfirmed.isEmpty() && friends.isEmpty()) {
            item { Txt("No friends yet. Hold somebody’s name in a member list to add them.", c.muted, 14.sp, Modifier.padding(space(4))) }
        }
    }
}

@Composable
private fun Request(shell: Shell, f: FriendEntry, line: String, actions: @Composable () -> Unit) {
    val c = colors
    Column(Modifier.fillMaxWidth().padding(horizontal = space(4), vertical = space(2)), verticalArrangement = Arrangement.spacedBy(space(1.5f))) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3))) {
            Avatar(40.dp, picture = shell.picture(f.connection, f.person.id))
            Column(Modifier.weight(1f)) {
                Txt(f.name, c.text, 15.sp, weight = FontWeight.W600, oneLine = true)
                Txt(shell.serverName(f.host), c.muted, 13.sp, oneLine = true)
            }
        }
        Txt(line, c.muted, 13.sp, Modifier.padding(start = 52.dp))
        Row(Modifier.padding(start = 52.dp), horizontalArrangement = Arrangement.spacedBy(space(2))) { actions() }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Friend(shell: Shell, f: FriendEntry) {
    val c = colors
    val presence = f.connection.members.firstOrNull { it.id == f.person.id }?.presence
    Row(
        Modifier.fillMaxWidth().padding(horizontal = space(4), vertical = space(2)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        Avatar(40.dp, picture = shell.picture(f.connection, f.person.id))
        Column(Modifier.weight(1f)) {
            Txt(f.name, c.text, 15.sp, weight = FontWeight.W600, oneLine = true)
            Txt(presence?.let { STATUS_LABEL[it] } ?: shell.serverName(f.host), c.muted, 13.sp, oneLine = true)
        }
        Box(
            Modifier.size(36.dp).clip(CircleShape).background(c.surfaceRaised).semantics { contentDescription = "Message ${f.name}" }
                .combinedClickable(
                    role = Role.Button,
                    onLongClick = { shell.sheet = Sheet(f.name, null, listOf(SheetOption("Remove friend", destructive = true) { f.connection.friend("remove", f.person.id) })) },
                ) { f.connection.startDm(f.person.id) },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.ChatTeardropText, 16.dp, c.text) }
    }
}

fun memberSheet(shell: Shell, member: Member): Sheet? {
    val conn = shell.connection ?: return null
    if (member.id == conn.me) return null
    val message = SheetOption("Message") {
        shell.membersOpen = false
        conn.startDm(member.id)
    }
    val friend = when {
        conn.incoming.any { it.id == member.id } -> listOf(SheetOption("Accept") { conn.friend("accept", member.id) }, SheetOption("Decline") { conn.friend("decline", member.id) })
        (conn.friends + conn.unconfirmed).any { it.id == member.id } -> listOf(SheetOption("Remove friend", destructive = true) { conn.friend("remove", member.id) })
        else -> listOf(SheetOption("Add friend") { conn.friend("request", member.id) })
    }
    return Sheet(member.name, null, listOf(message) + friend + moderationOptions(shell, conn, member))
}
