package chat.gryt.app

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.runtime.derivedStateOf
import androidx.compose.ui.draw.shadow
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
import androidx.compose.foundation.lazy.LazyListState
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
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import java.time.Duration
import java.time.Instant
import java.time.ZoneId
import chat.gryt.core.trf
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

class DmEntry(val host: String, val connection: ServerConnection, val conversation: Conversation)

fun dmEntries(shell: Shell): List<DmEntry> =
    shell.servers.flatMap { s -> shell.connections[s.host]?.let { c -> c.conversations.map { DmEntry(s.host, c, it) } }.orEmpty() }
        .sortedByDescending { it.conversation.lastMessageAt.orEmpty() }

@Composable
fun SectionLabel(title: String) = Txt(title, colors.muted, 13.sp, Modifier.padding(start = space(4), end = space(4), top = space(4), bottom = space(1.5f)), weight = FontWeight.W600)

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
        else -> trf("{day} {mon}", "day" to local.dayOfMonth, "mon" to local.format(DateTimeFormatter.ofPattern("MMM")))
    }
}

fun dmNotice(mode: DmMode?, conversation: Conversation): String? {
    val peer = conversation.other?.nickname ?: conversation.title
    return when {
        mode == null -> null
        mode.mode == "refused" && mode.reason == "not_ready" -> null
        mode.mode == "refused" && mode.reason == "peer_left_mls" -> trf("Can't send. {peer}'s app stopped using end-to-end encryption here.", "peer" to peer)
        mode.mode == "refused" && mode.reason == "server_dropped_mls" -> tr("Can't send. This server stopped supporting end-to-end encryption.")
        mode.mode == "refused" -> tr("Can't send yet. This phone isn't set up for end-to-end encryption here.")
        mode.mode == "sealed_v1" -> trf("Can't send yet. {peer}'s app doesn't use end-to-end encryption here, and this app only sends encrypted.", "peer" to peer)
        else -> null
    }
}

fun ServerConnection.dmNotice(c: Conversation): String? = dmNotices[c.id]?.text ?: dmNotice(dmModes[c.id], c)

fun ServerConnection.name(id: String, c: Conversation): String =
    (listOfNotNull(c.other) + c.members).firstOrNull { it.id == id }?.nickname ?: member(id)?.name ?: id

// Follows a chat to its newest message when it's yours, or you were at the end already.
class Follow(private val list: LazyListState) {
    private var going = false

    suspend fun arrived(mine: Boolean): Boolean {
        if (!going && !mine && list.firstVisibleItemIndex > 1) return false
        // An answer that comes while it slides starts it over, and it still has to get there. A finger on the list ends it.
        going = true
        try { if (list.firstVisibleItemIndex > 10) list.scrollToItem(0) else list.animateScrollToItem(0) }
        catch (e: CancellationException) { if (currentCoroutineContext().isActive) going = false; throw e }
        going = false
        return true
    }
}

// The same copy each time, so a row that hasn't changed isn't drawn again.
@Composable
fun ServerConnection.named(m: ChatMessage, c: Conversation): ChatMessage {
    val sharer = m.sharedBy?.let { name(it, c) }.orEmpty()
    val name = name(m.sender, c)
    return remember(m, name, sharer) { m.copy(name = name, sharedName = sharer) }
}

@Composable
fun pinnedIn(connection: ServerConnection, conversation: String?): Set<String> = connection.pins[conversation].let { remember(it) { it.orEmpty().map { m -> m.id }.toSet() } }

fun sendFailure(code: String?): String = when (code) {
    "peer_unverified" -> tr("Not sent. Their keys couldn't be checked.")
    "other_identity" -> tr("Not sent. This phone needs to be linked to your account's key first.")
    "waiting_for_welcome" -> tr("Not sent. This phone isn't in this conversation yet. It's asked to be added, so try again in a bit.")
    else -> tr("Not sent.")
}

@Composable
fun DmScreen(shell: Shell, connection: ServerConnection, conversation: Conversation) {
    val c = colors
    val group = conversation.kind == "group"
    DisposableEffect(conversation.id) { onDispose { shell.held = null; shell.dmInfoOpen = false; shell.closeDmThemes(); shell.discordOpen = false; shell.comparing = false; connection.discordStop(); connection.chain = null } }
    LaunchedEffect(connection.status, connection.mlsReady, conversation.id) {
        if (connection.status == ConnectionStatus.Ready) { connection.open(conversation.id); if (!group) connection.openDm(conversation) }
    }
    DisposableEffect(conversation.id) {
        shell.voicePlayer.next = { id ->
            val list = dmList(connection, conversation.id, group).orEmpty()
            val at = list.indexOfFirst { it.files.firstOrNull()?.id == id }
            list.getOrNull(at + 1)?.takeIf { at >= 0 && it.sender == list[at].sender }?.let { m -> connection.opened(m.files, shell.sealedDir).firstOrNull { it.voice != null } }
        }
        onDispose { shell.voicePlayer.stop() }
    }
    val problem = connection.dmNotices[conversation.id]
    val notice = connection.dmNotice(conversation) ?: connection.mlsLine
    val link = connection.needsLink && connection.dmNotice(conversation) == null && notice != null
    val people = listOfNotNull(conversation.other) + conversation.members
    val held = connection.held?.takeIf { it.conversation == conversation.id }
    LaunchedEffect(held) {
        if (held == null) return@LaunchedEffect
        val who = held.blocked.map {
            val person = people.firstOrNull { p -> p.id == it.memberId }?.nickname ?: connection.member(it.memberId)?.name ?: tr("Somebody in this conversation")
            when (it.reason) {
                "changed" -> trf("{who} changed their key", "who" to person)
                "unusable" -> trf("{who}'s key did not check out", "who" to person)
                else -> trf("{who} has not published a key", "who" to person)
            }
        }
        val base = tr("This conversation cannot be encrypted right now, so whoever runs this server will be able to read what you send, in the clear.")
        shell.sheet = Sheet(
            tr("Send this without encryption?"),
            if (who.isEmpty()) base else "$base ${who.joinToString(", ")}.",
            listOf(SheetOption(tr("Send unencrypted"), destructive = true) { connection.sendHeld(true) }),
        ) { connection.sendHeld(false) }
    }
    // The chat runs under the bars, so its theme fills the whole screen.
    val density = LocalDensity.current
    var above by remember { mutableStateOf(0.dp) }
    var below by remember { mutableStateOf(0.dp) }
    ThemeTrial(shell) { DmBackdrop(shell, Modifier.fillMaxSize().behindHeld(shell).background(c.bg).combinedClickable(remember { MutableInteractionSource() }, null, onLongClick = { if (conversation.themes && shell.held == null) shell.openDmThemes(DmTarget(connection.server.host, conversation.id), conversation.theme) }) {}) {
        Box(Modifier.fillMaxSize()) {
            val messages = remember(connection.messages[conversation.id], connection.dms[conversation.id], connection.dmOlder[conversation.id]) { dmList(connection, conversation.id, group) }
            when {
                messages == null -> {}
                messages.isEmpty() -> Box(Modifier.fillMaxSize().padding(space(8)), contentAlignment = Alignment.Center) { Txt(tr("No messages yet. Say something."), c.muted, 15.sp, Modifier.onPill(), lineHeight = 21.sp, align = TextAlign.Center) }
                else -> {
                    val newestFirst = messages.asReversed()
                    val list = rememberLazyListState()
                    val follow = remember(list) { Follow(list) }
                    LaunchedEffect(newestFirst.firstOrNull()?.id) { follow.arrived(newestFirst.firstOrNull()?.sender == connection.me) }
                    LaunchedEffect(messages.firstOrNull()?.id, messages.lastOrNull()?.id) { shell.fetchCards(connection, messages) }
                    val lit = lit(shell, list, connection.chain == null && (group || messages.any { it.id == shell.jumpTo })) { id -> newestFirst.indexOfFirst { it.id == id } }
                    val parents = connection.dmParents[conversation.id].orEmpty()
                    val byId = remember(messages, parents) { (parents + messages).associateBy { it.id } }
                    val top by remember(list) { derivedStateOf { list.layoutInfo.let { (it.visibleItemsInfo.lastOrNull()?.index ?: 0) >= it.totalItemsCount - 5 } } }
                    LaunchedEffect(top, messages.size) { if (top) connection.olderDm(conversation.id) }
                    LaunchedEffect(shell.jumpTo) {
                        val id = shell.jumpTo?.takeIf { !group && messages.none { m -> m.id == it } } ?: return@LaunchedEffect
                        connection.refreshDm(conversation.id, through = id)
                        delay(3000)
                        if (shell.jumpTo == id) { shell.jumpTo = null; shell.show(tr("That message isn’t there any more")) }
                    }
                    val pinned = pinnedIn(connection, conversation.id)
                    val places = remember(messages) { messagePlaces(messages) }
                    val scope = rememberCoroutineScope()
                    val away by remember(list) { derivedStateOf { list.firstVisibleItemIndex > 0 } }
                    LazyColumn(Modifier.fillMaxSize(), list, reverseLayout = true, contentPadding = PaddingValues(top = above, bottom = below + 8.dp)) {
                        itemsIndexed(newestFirst, key = { _, m -> m.id }) { i, m ->
                            Column {
                                if (messages.getOrNull(messages.lastIndex - i - 1)?.importedFrom != null && m.importedFrom == null) DayDivider(tr("Discord history ends here"))
                                val parent = m.replyTo?.let(byId::get)?.let { connection.named(it, conversation) }
                                val shown = connection.named(m, conversation)
                                MessageView(
                                    shell, connection, shown, places[messages.lastIndex - i], parent, named = group, pinned = group && m.id in pinned, lit = lit == m.id,
                                    themes = { shell.openDmThemes(DmTarget(connection.server.host, conversation.id), conversation.theme) },
                                    jump = m.replyTo?.let { id -> { shell.jumpTo = id } },
                                    reply = ({ connection.replying[conversation.id] = shown }).takeIf { canReplyTo(m) && connection.dmStates[m.id] == null && connection.may(conversation.id, "send_messages") },
                                )
                            }
                        }
                    }
                    if (away) Box(
                        Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = below + 12.dp).size(44.dp).shadow(6.dp, CircleShape).background(c.surface, CircleShape).border(1.dp, c.border, CircleShape).clip(CircleShape)
                            .semantics { contentDescription = tr("Go to the newest message") }.clickable(role = Role.Button) { scope.launch { list.animateScrollToItem(0) } },
                        contentAlignment = Alignment.Center,
                    ) { IconView(Icon.ArrowDownBold, 20.dp, c.text) }
                }
            }
            Column(
                Modifier.fillMaxWidth().onSizeChanged { above = with(density) { it.height.toDp() } }
                    .background(c.bg)
                    .clickable(remember { MutableInteractionSource() }, null) {}.padding(top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()),
            ) {
                DmHeader(shell, connection, conversation)
                connection.pins[conversation.id]?.takeIf { it.isNotEmpty() }?.let { pins -> DmPins(pins) { shell.jumpTo = it } }
        notice?.let {
            Column(
                Modifier.fillMaxWidth().background(c.surfaceRaised).padding(horizontal = space(4), vertical = space(2)),
                verticalArrangement = Arrangement.spacedBy(space(2)),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Txt(it, c.dangerText, 13.sp, align = TextAlign.Center)
                problem?.actions?.forEach { a ->
                    GrytButton(a.label, Tone.Neutral, size = ButtonSize.Small) {
                        if (a.action == "compare") shell.comparing = true
                        else if (a.action == "remove_devices") {
                            shell.openDm = null
                            shell.tab = Tab.You
                            shell.youPage = YouPage.Devices
                        } else connection.dmAsk(conversation.id, a.action, problem.peer)
                    }
                }
                if (link) GrytButton(tr("Link this device"), Tone.Neutral, size = ButtonSize.Small) {
                    shell.openDm = null
                    shell.tab = Tab.You
                    shell.youPage = YouPage.LinkThis
                }
            }
        }
            }
            Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth().onSizeChanged { below = with(density) { it.height.toDp() } }) { DmComposer(shell, connection, conversation) }
        }
    } }
}

// A one-to-one chat keeps its messages on the phone; the server's own lines, like a new theme, come from the server.
private fun dmList(connection: ServerConnection, id: String, group: Boolean): List<ChatMessage>? {
    val served = connection.messages[id]
    if (group) return served
    val own = connection.dms[id] ?: return null
    // Lines from before the oldest message shown wait until it's scrolled to.
    val from = own.firstOrNull()?.takeIf { connection.dmOlder[id] == true }?.let { messageInstant(it.createdAt) }
    val lines = served.orEmpty().filter { it.sender == "system" && !it.placeholder && (from == null || messageInstant(it.createdAt) >= from) }
    return if (lines.isEmpty()) own else (own + lines).sortedBy { messageInstant(it.createdAt) }
}
