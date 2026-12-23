package chat.gryt.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.Duration
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

class DmEntry(val host: String, val connection: ServerConnection, val conversation: Conversation)

fun dmEntries(shell: Shell): List<DmEntry> =
    shell.servers.flatMap { s -> shell.connections[s.host]?.let { c -> c.conversations.map { DmEntry(s.host, c, it) } }.orEmpty() }
        .sortedByDescending { it.conversation.lastMessageAt.orEmpty() }

@Composable
fun MessagesScreen(shell: Shell) {
    val c = colors
    var query by remember { mutableStateOf("") }
    Column(Modifier.fillMaxSize().background(c.bg).padding(WindowInsets.statusBars.asPaddingValues())) {
        Row(
            Modifier.fillMaxWidth().padding(start = space(4), end = space(4), top = space(2), bottom = space(3)),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Txt("Messages", c.text, 28.sp, Modifier.weight(1f), weight = FontWeight.W700)
            if (shell.server != null) {
                GrytButton("New", size = ButtonSize.Small, modifier = Modifier.semantics { contentDescription = "New message" }, icon = { IconView(Icon.Plus, 15.dp, c.onAccent) }) {
                    shell.newMessageOpen = true
                }
            }
        }
        Segments(shell, Modifier.padding(horizontal = space(4)).padding(bottom = space(2.5f)))
        SearchField(query, if (shell.friendsTab) "Find a friend" else "Find a person", Modifier.padding(horizontal = space(4)).padding(bottom = space(1))) { query = it }
        val needle = query.trim().lowercase()
        if (shell.friendsTab) return@Column FriendsList(shell, needle)
        val all = dmEntries(shell)
        if (all.isEmpty()) {
            Txt("No conversations yet. Start one with New, or from somebody in a member list.", c.muted, 14.sp, Modifier.padding(space(4)))
            return@Column
        }
        val shown = all.filter { needle.isEmpty() || it.conversation.title.lowercase().contains(needle) || shell.serverName(it.host).lowercase().contains(needle) }
        val clashes = all.filter { it.conversation.kind != "group" }.groupBy { it.conversation.title }.filterValues { it.size > 1 }.keys
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = Bar.space() + space(6))) {
            item { SectionLabel("Messages") }
            items(shown, key = { "${it.host}/${it.conversation.id}" }) { ConversationRow(shell, it, if (it.conversation.title in clashes) shell.serverName(it.host) else null) }
        }
    }
}

@Composable
fun SectionLabel(title: String, count: Int? = null) {
    val c = colors
    Row(Modifier.fillMaxWidth().padding(start = space(4), end = space(4), top = space(4), bottom = space(1.5f))) {
        Txt(title, c.muted, 13.sp, Modifier.weight(1f), weight = FontWeight.W600)
        count?.let { Txt("$it", c.muted, 13.sp) }
    }
}

@Composable
private fun Segments(shell: Shell, modifier: Modifier) {
    val c = colors
    val waiting = shell.connections.values.sumOf { it.incoming.size + it.unconfirmed.size }
    Row(modifier.fillMaxWidth().clip(CircleShape).background(c.surface).border(1.dp, c.border, CircleShape).padding(4.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        for ((label, friends) in listOf("Chats" to false, "Friends" to true)) {
            val selected = shell.friendsTab == friends
            val count = if (friends) waiting else 0
            Row(
                Modifier.weight(1f).heightIn(min = 34.dp).clip(CircleShape).background(if (selected) c.accent else Color.Transparent)
                    .semantics(mergeDescendants = true) { contentDescription = if (count > 0) "$label, $count waiting" else label; this.selected = selected }
                    .clickable(role = Role.Tab) { shell.friendsTab = friends },
                horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Txt(label, if (selected) c.onAccent else c.muted, 14.sp, weight = FontWeight.W500)
                if (count > 0) {
                    Box(Modifier.heightIn(min = 18.dp).clip(CircleShape).background(if (selected) c.onAccent else c.accent).padding(horizontal = 5.dp), contentAlignment = Alignment.Center) {
                        Txt("$count", if (selected) c.accent else c.onAccent, 11.sp, weight = FontWeight.W700)
                    }
                }
            }
        }
    }
}

@Composable
fun SearchField(value: String, label: String, modifier: Modifier = Modifier, onChange: (String) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(12.dp)
    Row(
        modifier.fillMaxWidth().height(42.dp).clip(shape).background(c.surface).border(1.dp, c.border, shape).padding(horizontal = space(3)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        IconView(Icon.MagnifyingGlass, 16.dp, c.muted)
        BasicTextField(
            value,
            onChange,
            Modifier.weight(1f).semantics { contentDescription = label },
            textStyle = TextStyle(color = c.text, fontSize = 15.sp, fontFamily = Atkinson),
            singleLine = true,
            cursorBrush = SolidColor(c.accent),
            decorationBox = { inner ->
                Box {
                    if (value.isEmpty()) Txt(label, c.muted, 15.sp, oneLine = true)
                    inner()
                }
            },
        )
    }
}

fun shortWhen(iso: String?): String {
    val at = iso?.let { runCatching { Instant.parse(it) }.getOrNull() } ?: return ""
    val local = at.atZone(ZoneId.systemDefault())
    val days = Duration.between(at, Instant.now()).toDays()
    return when {
        days < 1 -> local.format(DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT))
        days < 7 -> local.format(DateTimeFormatter.ofPattern("EEE"))
        else -> local.format(DateTimeFormatter.ofPattern("d MMM"))
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ConversationRow(shell: Shell, entry: DmEntry, serverName: String?) {
    val c = colors
    val conversation = entry.conversation
    Row(
        Modifier.fillMaxWidth().semantics(mergeDescendants = true) { contentDescription = conversation.title }
            .combinedClickable(
                role = Role.Button,
                onLongClick = { if (conversation.kind == "group") shell.groupSettings = DmTarget(entry.host, conversation.id) },
            ) { shell.openDm = DmTarget(entry.host, conversation.id) }
            .padding(horizontal = space(4), vertical = space(2.5f)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        Avatar(40.dp, picture = shell.picture(entry.connection, conversation.other?.id))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Txt(conversation.title, c.text, 15.sp, Modifier.weight(1f, fill = false), weight = FontWeight.W600, oneLine = true)
                    serverName?.let { Txt("· $it", c.muted, 13.sp, oneLine = true) }
                }
                Txt(shortWhen(conversation.lastMessageAt), c.muted, 12.sp)
            }
            Txt(if (conversation.kind == "group") "${conversation.members.size + 1} people" else " ", c.muted, 13.sp, oneLine = true)
        }
    }
}

private class Pick(val host: String, val connection: ServerConnection, val member: Member)

@Composable
fun NewMessageSheet(shell: Shell) {
    val c = colors
    var query by remember { mutableStateOf("") }
    var settled by remember { mutableStateOf(false) }
    var group by remember { mutableStateOf(false) }
    BackHandler { if (group) group = false else shell.newMessageOpen = false }
    LaunchedEffect(Unit) {
        shell.connections.values.filter { it.status == ConnectionStatus.Ready }.forEach { it.askReachable() }
        delay(3000)
        settled = true
    }
    val ready = shell.connections.values.filter { it.status == ConnectionStatus.Ready }
    val answered = settled || ready.all { it.reachable != null }
    val everyone = if (!answered) emptyList() else shell.servers.mapNotNull { s -> shell.connections[s.host]?.let { s.host to it } }.flatMap { (host, conn) ->
        conn.members.filter { conn.me != null && it.id != conn.me && conn.reachable?.contains(it.id) != false }.map { Pick(host, conn, it) }
    }.sortedWith(compareBy({ it.member.name.lowercase() }, { it.host }))
    val needle = query.trim().lowercase()
    val shown = everyone.filter { needle.isEmpty() || it.member.name.lowercase().contains(needle) || shell.serverName(it.host).lowercase().contains(needle) }
    val card = RoundedCornerShape(26.dp)
    Column(
        Modifier.fillMaxSize().background(Scrim).clickable(remember { MutableInteractionSource() }, null) { shell.newMessageOpen = false }
            .padding(WindowInsets.systemBars.union(WindowInsets.ime).asPaddingValues()).padding(space(3.5f)),
        verticalArrangement = Arrangement.Bottom,
    ) {
        Column(
            Modifier.fillMaxWidth().clip(card).background(c.surface).border(1.dp, c.border, card)
                .clickable(remember { MutableInteractionSource() }, null) {}.padding(space(5)),
            verticalArrangement = Arrangement.spacedBy(space(3)),
        ) {
            if (group) NewGroupForm(shell) { group = false } else {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Txt("New message", c.text, 21.sp, Modifier.weight(1f), weight = FontWeight.W700)
                    if (shell.connection != null) GrytButton("New group", Tone.Neutral, size = ButtonSize.Small) { group = true }
                    Box(Modifier.size(34.dp).semantics { contentDescription = "Close" }.clickable(role = Role.Button) { shell.newMessageOpen = false }, contentAlignment = Alignment.Center) {
                        IconView(Icon.XBold, 18.dp, c.muted)
                    }
                }
                SearchField(query, "Search people") { query = it }
                LazyColumn(Modifier.fillMaxWidth().heightIn(max = 340.dp)) {
                    if (shown.isEmpty()) {
                        item {
                            val others = shell.connections.values.any { conn -> conn.members.any { it.id != conn.me } }
                            val text = when {
                                !answered -> "Finding people…"
                                everyone.isNotEmpty() -> "Nobody matches “$query”."
                                others -> "Nobody on your servers takes messages from you yet. Add them as a friend first."
                                else -> "There’s nobody else on your servers yet."
                            }
                            Txt(text, c.muted, 13.sp, Modifier.padding(vertical = space(2)))
                        }
                    }
                    items(shown, key = { "${it.host}/${it.member.id}" }) { pick ->
                        Row(
                            Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md))
                                .semantics(mergeDescendants = true) { contentDescription = "Message ${pick.member.name} on ${shell.serverName(pick.host)}" }
                                .clickable(role = Role.Button) {
                                    shell.newMessageOpen = false
                                    pick.connection.startDm(pick.member.id)
                                }.padding(space(2)),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(space(3)),
                        ) {
                            Avatar(36.dp, picture = shell.image(pick.member.picture))
                            Column(Modifier.weight(1f)) {
                                Txt(pick.member.name, c.text, 15.sp, weight = FontWeight.W600, oneLine = true)
                                val quiet = mapOf("offline" to "Offline", "afk" to "AFK")[pick.member.presence]
                                Txt(listOfNotNull(shell.serverName(pick.host), quiet).joinToString(" \u00b7 "), c.muted, 13.sp, oneLine = true)
                            }
                        }
                    }
                }
                Txt("Somebody on any of your servers. When two people share a name, each shows where.", c.muted, 12.sp)
            }
        }
    }
}

fun dmNotice(mode: DmMode?, conversation: Conversation): String? {
    val peer = conversation.other?.nickname ?: conversation.title
    return when {
        mode == null -> null
        mode.mode == "refused" && mode.reason == "not_ready" -> null
        mode.mode == "refused" && mode.reason == "peer_left_mls" -> "Can't send. $peer's app stopped using end-to-end encryption here."
        mode.mode == "refused" && mode.reason == "server_dropped_mls" -> "Can't send. This server stopped supporting end-to-end encryption."
        mode.mode == "refused" -> "Can't send yet. This phone isn't set up for end-to-end encryption here."
        mode.mode == "sealed_v1" -> "Can't send yet. $peer's app doesn't use end-to-end encryption here, and this app only sends encrypted."
        else -> null
    }
}

fun sendFailure(code: String?): String = when (code) {
    "peer_unverified" -> "Not sent. Their keys couldn't be checked."
    "other_identity" -> "Not sent. This phone needs to be linked to your account's key first."
    "waiting_for_welcome" -> "Not sent. This phone isn't in this conversation yet. It's asked to be added, so try again in a bit."
    else -> "Not sent."
}

@Composable
fun DmScreen(shell: Shell, connection: ServerConnection, conversation: Conversation) {
    val c = colors
    val group = conversation.kind == "group"
    DisposableEffect(conversation.id) { onDispose { shell.held = null; shell.dmInfoOpen = false; shell.discordOpen = false; connection.discordStop() } }
    LaunchedEffect(connection.status, connection.mlsReady, conversation.id) {
        if (connection.status == ConnectionStatus.Ready) if (group) connection.open(conversation.id) else connection.openDm(conversation)
    }
    BackHandler { shell.openDm = null }
    val problem = connection.dmNotices[conversation.id]
    val notice = problem?.text ?: dmNotice(connection.dmModes[conversation.id], conversation)
    val people = listOfNotNull(conversation.other) + conversation.members
    fun name(id: String) = people.firstOrNull { it.id == id }?.nickname ?: connection.members.firstOrNull { it.id == id }?.name ?: id
    val held = connection.held?.takeIf { it.conversation == conversation.id }
    LaunchedEffect(held) {
        if (held == null) return@LaunchedEffect
        val who = held.blocked.map {
            val person = people.firstOrNull { p -> p.id == it.memberId }?.nickname ?: connection.members.firstOrNull { m -> m.id == it.memberId }?.name ?: "Somebody in this conversation"
            when (it.reason) {
                "changed" -> "$person changed their key"
                "unusable" -> "$person's key did not check out"
                else -> "$person has not published a key"
            }
        }
        val base = "This conversation cannot be encrypted right now, so whoever runs this server will be able to read what you send, in the clear."
        shell.sheet = Sheet(
            "Send this without encryption?",
            if (who.isEmpty()) base else "$base ${who.joinToString(", ")}.",
            listOf(SheetOption("Send unencrypted", destructive = true) { connection.sendHeld(true) }),
        ) { connection.sendHeld(false) }
    }
    Column(Modifier.fillMaxSize().background(c.bg).clickable(remember { MutableInteractionSource() }, null) {}) {
        Row(
            Modifier.fillMaxWidth().drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }
                .padding(WindowInsets.statusBars.asPaddingValues()).padding(top = space(1), bottom = space(2), start = space(2), end = space(4)),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(space(2)),
        ) {
            Box(
                Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
                    .semantics { contentDescription = "Back" }.clickable(role = Role.Button) { shell.openDm = null },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.CaretLeftBold, 20.dp, c.text) }
            Row(
                Modifier.weight(1f).semantics { contentDescription = "Conversation info" }.clickable(role = Role.Button) { shell.dmInfoOpen = true },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(space(2)),
            ) {
                Avatar(32.dp, picture = shell.picture(connection, conversation.other?.id))
                Column {
                    Txt(conversation.title, c.text, 17.sp, weight = FontWeight.W700, oneLine = true)
                    Txt(shell.serverName(connection.server.host), c.muted, 12.sp, oneLine = true)
                }
            }
            if (group) {
                Box(
                    Modifier.size(40.dp).clip(CircleShape).semantics { contentDescription = "Group settings" }
                        .clickable(role = Role.Button) { shell.groupSettings = DmTarget(connection.server.host, conversation.id) },
                    contentAlignment = Alignment.Center,
                ) { IconView(Icon.DotsThreeVerticalBold, 20.dp, c.muted) }
            }
            val ringing = connection.calling?.conversationId == conversation.id
            Box(
                Modifier.size(40.dp).clip(CircleShape).background(if (ringing) c.accent else c.surfaceRaised)
                    .semantics { contentDescription = if (ringing) "Cancel the call" else "Start a call" }
                    .clickable(role = Role.Button) { shell.startCall(connection, conversation) },
                contentAlignment = Alignment.Center,
            ) { IconView(if (ringing) Icon.PhoneDisconnectFill else Icon.PhoneFill, 20.dp, c.text) }
        }
        notice?.let {
            Column(
                Modifier.fillMaxWidth().background(c.surfaceRaised).padding(horizontal = space(4), vertical = space(2)),
                verticalArrangement = Arrangement.spacedBy(space(2)),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Txt(it, c.danger, 13.sp, align = TextAlign.Center)
                problem?.actions?.forEach { a ->
                    GrytButton(a.label, Tone.Neutral, size = ButtonSize.Small) {
                        if (a.action == "remove_devices") {
                            shell.openDm = null
                            shell.tab = Tab.You
                            shell.youPage = YouPage.Devices
                        } else connection.dmAsk(conversation.id, a.action, problem.peer)
                    }
                }
            }
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            val messages = (if (group) connection.messages else connection.dms)[conversation.id]
            when {
                messages == null -> {}
                messages.isEmpty() -> Txt("No messages yet. Say something.", c.muted, 15.sp, Modifier.align(Alignment.Center).padding(space(8)), lineHeight = 21.sp, align = TextAlign.Center)
                else -> {
                    val newestFirst = messages.asReversed()
                    val list = rememberLazyListState()
                    LaunchedEffect(newestFirst.firstOrNull()?.id) { if (list.firstVisibleItemIndex <= 1) list.animateScrollToItem(0) }
                    LaunchedEffect(shell.jumpTo) {
                        val at = newestFirst.indexOfFirst { it.id == shell.jumpTo }
                        if (at >= 0) list.animateScrollToItem(at)
                        shell.jumpTo = null
                    }
                    val byId = remember(messages) { messages.associateBy { it.id } }
                    val pinned = connection.pins[conversation.id].orEmpty().map { it.id }.toSet()
                    val scope = rememberCoroutineScope()
                    LazyColumn(Modifier.fillMaxSize(), list, reverseLayout = true, contentPadding = PaddingValues(vertical = space(2))) {
                        val places = messagePlaces(messages)
                        itemsIndexed(newestFirst, key = { _, m -> m.id }) { i, m ->
                            val state = connection.dmStates[m.id]
                            val place = places[messages.lastIndex - i]
                            Column(Modifier.alpha(if (state == DmState.Sending || state == DmState.Waiting) 0.5f else 1f)) {
                                if (messages.getOrNull(messages.lastIndex - i - 1)?.importedFrom != null && m.importedFrom == null) DayDivider("Discord history ends here")
                                place.day?.let { DayDivider(it, discord = m.importedFrom != null) }
                                val parent = m.replyTo?.let(byId::get)?.let { it.copy(name = name(it.sender)) }
                                val jump: (() -> Unit)? = parent?.let { p -> { scope.launch { list.animateScrollToItem(newestFirst.indexOfFirst { it.id == p.id }) } } }
                                val stub: (@Composable () -> Unit)? = m.replyTo?.let { { ReplyStub(parent, jump) } }
                                SwipeToReply(canReplyTo(m) && state == null && connection.may(conversation.id, "send_messages"), { connection.replying[conversation.id] = m.copy(name = name(m.sender)) }) {
                                    MessageRow(m.copy(name = name(m.sender)), showHeader = place.header, pinned = group && m.id in pinned, picture = shell.picture(connection, m.sender), layout = shell.messageLayout, side = shell.ownSide, mine = m.sender == connection.me, reply = stub, cards = { LinkCards(shell, connection, m.links, m.conversation) }, files = { Attachments(shell, connection.opened(m.files, shell.sealedDir)) }, reactions = { ReactionChips(shell, connection, m) }, links = shell.channelLinks(connection.server.host), nameColor = connection.nameColor(m.sender, colors.bg.luminance() < 0.5f), onOpen = connection.members.firstOrNull { it.id == m.sender }?.let { mem -> { shell.card = CardOpen(connection.server.host, mem) } }) { shell.held = Held(m.copy(name = name(m.sender)), it) }
                                }
                                if (state is DmState.Failed) Row(Modifier.padding(start = space(4) + 40.dp + space(3)), horizontalArrangement = Arrangement.spacedBy(space(2)), verticalAlignment = Alignment.CenterVertically) {
                                    Txt(sendFailure(state.code), c.danger, 13.sp)
                                    Txt("Try again", c.text, 13.sp, Modifier.clickable(role = Role.Button) { connection.retrySend(m, group) }, weight = FontWeight.W700)
                                    Txt("Discard", c.muted, 13.sp, Modifier.clickable(role = Role.Button) { connection.discardSend(m.id, m.conversation) })
                                }
                            }
                        }
                    }
                }
            }
        }
        DmComposer(shell, connection, conversation, notice)
    }
}

@Composable
private fun DmComposer(shell: Shell, connection: ServerConnection, conversation: Conversation, notice: String?) {
    val c = colors
    val draft = remember(connection, connection.me, conversation.id) { connection.privateDrafts.getOrPut(conversation.id) { ChannelDraft() } }
    val focus = remember { FocusRequester() }
    val replying = connection.replying[conversation.id]
    LaunchedEffect(replying?.id) { if (replying != null) focus.requestFocus() }
    val editing = connection.editing[conversation.id]
    var edited by remember(connection, conversation.id, editing?.id) { mutableStateOf(editing?.draft ?: editing?.text.orEmpty()) }
    val text = if (editing == null) draft.text else edited
    LaunchedEffect(connection, conversation.id, connection.returned[conversation.id], text, editing) {
        if (editing == null && text.isEmpty()) connection.returned.remove(conversation.id)?.let { draft.text = it }
    }
    LaunchedEffect(editing?.id) { if (editing != null) focus.requestFocus() }
    val field = rememberEditor(connection, conversation.id, editing?.id, text) { if (editing == null) draft.text = it else edited = it }
    val stopEditing = { connection.editing.remove(conversation.id); Unit }
    val label = if (editing != null) "Edit your message" else "Message ${conversation.title}"
    val send = {
        val body = text.trim()
        if (editing != null) {
            connection.edit(conversation.id, editing, body)
            stopEditing()
        } else if (notice != null) shell.show(notice, "Your message is still in the box.")
        else shell.whenTermsAgreed {
            if (conversation.kind == "group") connection.sendGroup(conversation.id, body, replying?.id) else connection.sendDm(conversation.id, body, replying?.id)
            if (draft.text == text) draft.text = ""
            if (connection.replying[conversation.id] == replying) connection.replying.remove(conversation.id)
        }
    }
    Column(
        Modifier.padding(WindowInsets.navigationBars.union(WindowInsets.ime).asPaddingValues()).padding(start = space(3), end = space(3), bottom = space(2)),
        verticalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        if (editing != null) EditBar(editing, stopEditing)
        else replying?.let { ReplyBar(it) { connection.replying.remove(conversation.id) } }
        EditorTools(field, connection, null, false)
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.xl)).background(c.surface).border(1.dp, c.border, RoundedCornerShape(Radius.xl)).padding(space(1.5f)),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(space(1)),
        ) {
            BasicTextField(
                field.value,
                field.change,
                Modifier.weight(1f).heightIn(max = 140.dp).focusRequester(focus).semantics { contentDescription = label },
                textStyle = TextStyle(color = c.text, fontSize = 16.sp, lineHeight = 21.sp, fontFamily = Atkinson, lineHeightStyle = UNTRIMMED),
                cursorBrush = SolidColor(c.accent),
                decorationBox = { inner ->
                    Box(Modifier.padding(horizontal = space(3), vertical = space(2))) {
                        if (text.isEmpty()) Txt(label, c.muted, 16.sp, oneLine = true)
                        inner()
                    }
                },
            )
            if (text.isNotBlank()) {
                Box(
                    Modifier.padding(bottom = 2.dp).size(32.dp).clip(CircleShape).background(c.accent)
                        .semantics { contentDescription = if (editing != null) "Save" else "Send" }.clickable(role = Role.Button, onClick = send),
                    contentAlignment = Alignment.Center,
                ) { IconView(if (editing != null) Icon.CheckBold else Icon.ArrowUpBold, if (editing != null) 20.dp else 18.dp, c.onAccent) }
            }
        }
    }
}
