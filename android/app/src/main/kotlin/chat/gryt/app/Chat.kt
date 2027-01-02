package chat.gryt.app

import kotlinx.coroutines.delay
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.runtime.derivedStateOf
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import chat.gryt.core.tr
import chat.gryt.core.trf

private const val NAME_LIMIT = 28

fun shortChannelName(name: String): String =
    if (name.length <= NAME_LIMIT) name else name.take(NAME_LIMIT).trimEnd { it.isWhitespace() || it in "-–—_." } + "…"

@Composable
fun ChannelScreen(shell: Shell, connection: ServerConnection, channel: Channel) {
    val c = colors
    val beside = twoPane(shell)
    LaunchedEffect(connection, channel.id) {
        shell.held = null
        shell.pinsOpen = false
        shell.searchingChannel = false
        connection.open(channel.id)
    }
    DisposableEffect(connection, channel.id) { onDispose { connection.close(channel.id) } }
    if (shell.searchingChannel) return ChannelSearch(shell, connection, channel)
    val block = if (beside) Modifier else Modifier.clickable(remember { MutableInteractionSource() }, null) {}
    if (channel.readme) return ReadmeScreen(shell, connection, channel, beside)
    if (channel.forum) return Column(Modifier.fillMaxSize().background(c.bg).then(block)) {
        ChannelHeader(shell, connection, channel, beside, newTopic = if (connection.may(channel.id, "send_messages")) { { shell.whenTermsAgreed { connection.composingTopic = true } } } else null)
        ForumBody(shell, connection, channel, Modifier.weight(1f))
    }
    ChatGround(shell, block) { Column(Modifier.fillMaxSize()) {
        AskPoster(shell, connection, channel)
        val poster = connection.posters[channel.id]?.takeIf { channel.look.poster != null }
        var posterSeen by remember(channel.id) { mutableStateOf(false) }
        ChannelHeader(shell, connection, channel, beside, poster.takeIf { !posterSeen })
        OverComposer(Modifier.weight(1f).fillMaxWidth(), {
            TypingLine(connection.typingLine?.takeIf { it.first == channel.id }?.second)
            val gate = connection.agreeFirst
            if (gate != null) AgreeFirstLine(shell, connection, gate, beside)
            else if (connection.canWrite(channel, channel.id)) Composer(shell, connection, channel, beside) else ReadOnlyLine(beside)
        }) { below ->
            val messages = connection.messages[channel.id]?.let { remember(it, connection.blocked) { connection.unblocked(it) } }
            val start: @Composable () -> Unit = {
                poster?.let {
                    PosterView(shell, channel, it)
                    DisposableEffect(Unit) { posterSeen = true; onDispose { posterSeen = false } }
                }
            }
            when {
                messages == null -> {}
                messages.isEmpty() -> {
                    Box(Modifier.padding(top = space(3))) { start() }
                    Txt(if (connection.may(channel.id, "send_messages")) tr("No messages yet. Say something.") else tr("No messages yet."), c.muted, 15.sp, Modifier.align(Alignment.Center).padding(space(8)).onPill(), lineHeight = 21.sp, align = TextAlign.Center)
                }
                else -> MessageList(shell, connection, channel.id, messages, pinnedIn(connection, channel.id), below, start)
            }
        }
    } }
}

@Composable
fun ChannelHeader(shell: Shell, connection: ServerConnection, channel: Channel, beside: Boolean, poster: ChannelPoster? = null, newTopic: (() -> Unit)? = null, readme: (@Composable () -> Unit)? = null) {
    val c = colors
    val strip = poster?.takeIf { it.layout != "quiet" }
    Row(
        Modifier.fillMaxWidth().background(c.bg).drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }
            .padding(WindowInsets.statusBars.asPaddingValues()).padding(top = space(1), bottom = space(2), start = space(2), end = if (strip == null) space(4) else space(2)).posterStrip(shell, strip),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        if (!beside) {
            Box(
                Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
                    .semantics { contentDescription = tr("Back") }.clickable(role = Role.Button) { shell.channelId = null },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.CaretLeftBold, 20.dp, c.text) }
        }
        Row(Modifier.weight(1f).posterPlate(strip != null), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2.5f))) {
            ServerIcon(shell, connection.server, 32.dp)
            Column(Modifier.weight(1f).clickable(role = Role.Button, onClickLabel = tr("Channel options")) { shell.sheet = channelSheet(shell, connection, channel) }) {
                Txt(channel.name, c.text, 17.sp, weight = FontWeight.W700, oneLine = true)
                channel.description?.trim()?.let { Txt(it, if (strip == null) c.muted else c.text, 12.5.sp, oneLine = true) }
            }
        }
        newTopic?.let { NewTopicButton(it) }
        if (readme != null) return@Row readme()
        Box(
            Modifier.size(40.dp).clip(CircleShape).background(if (strip == null) Color.Transparent else c.surfaceRaised.copy(alpha = 0.88f)).semantics { contentDescription = tr("Pinned messages") }.clickable(role = Role.Button) {
                connection.pins.remove(channel.id)
                connection.fetchPins(channel.id)
                shell.pinsOpen = true
            },
            contentAlignment = Alignment.Center,
        ) { PinnedMessagesIcon(20.dp, if (strip == null) c.muted else c.text) }
    }
}

// Scrolls to the message asked for, and gives back which one to light up for a moment.
@Composable
fun lit(shell: Shell, list: LazyListState, here: Boolean = true, indexOf: (String) -> Int): String? {
    var lit by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(shell.jumpTo, here) {
        val id = shell.jumpTo?.takeIf { here } ?: return@LaunchedEffect
        val at = indexOf(id)
        if (at >= 0) {
            lit = id
            list.animateScrollToItem(at, -list.layoutInfo.viewportSize.height / 3)
        }
        shell.jumpTo = null
    }
    LaunchedEffect(lit) { if (lit != null) delay(2000).also { lit = null } }
    return lit
}

@Composable
private fun MessageList(shell: Shell, connection: ServerConnection, conversation: String, messages: List<ChatMessage>, pinned: Set<String>, below: Dp, start: @Composable () -> Unit) {
    val c = colors
    val newestFirst = messages.asReversed()
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val detached = connection.detached[conversation] == true
    val older = connection.hasOlder[conversation] == true
    val nearPx = with(LocalDensity.current) { 120.dp.toPx() }
    // TS NEAR_BOTTOM, FAR_SCREENS and the top trigger, counted in rows of the reversed list.
    val near by remember { derivedStateOf { list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset < nearPx } }
    val far by remember { derivedStateOf { list.firstVisibleItemIndex > list.layoutInfo.visibleItemsInfo.size * 2 } }
    val top by remember { derivedStateOf { list.layoutInfo.let { (it.visibleItemsInfo.lastOrNull()?.index ?: 0) >= it.totalItemsCount - it.visibleItemsInfo.size } } }
    // A page of somebody you've blocked shows nothing, so the oldest one there says when to ask again.
    val oldest = connection.messages[conversation]?.firstOrNull()?.id
    LaunchedEffect(top, older, oldest) { if (top && older) connection.history(conversation, "older") }
    LaunchedEffect(near, detached, connection.openedAt, shell.jumpTo) {
        // A fresh window opens scrolled to its newest row; the jump has to land before that counts as near.
        if (near && detached && connection.openedAt == null && shell.jumpTo == null) connection.history(conversation, "newer")
        if (near && !detached) connection.newBelow.remove(conversation)
    }
    val follow = remember(list) { Follow(list) }
    LaunchedEffect(newestFirst.firstOrNull()?.id) {
        if (detached) return@LaunchedEffect
        if (!follow.arrived(newestFirst.firstOrNull()?.sender == connection.me)) connection.newBelow[conversation] = (connection.newBelow[conversation] ?: 0) + 1
    }
    LaunchedEffect(shell.spot) {
        val to = shell.spot?.takeIf { it.conversation == conversation } ?: return@LaunchedEffect
        shell.spot = null
        connection.thread = null
        connection.chain = null
        if (to.thread == null) return@LaunchedEffect connection.jumpTo(conversation, to.message) { shell.jumpTo = it }
        shell.jumpTo = to.message
        connection.threads.values.firstOrNull { it.threadId == to.thread }?.let(connection::openThread) ?: run { shell.jumpTo = null }
    }
    LaunchedEffect(messages.firstOrNull()?.id, messages.lastOrNull()?.id) { shell.fetchCards(connection, messages) }
    val lit = lit(shell, list, connection.thread == null && connection.chain == null) { id -> newestFirst.indexOfFirst { it.id == id } }
    LaunchedEffect(connection.openedAt) {
        val at = connection.openedAt ?: return@LaunchedEffect
        connection.openedAt = null
        when (at.optString("result")) {
            "window" -> shell.jumpTo = at.getString("message_id")
            "missing" -> shell.show(tr("That message isn’t there any more"))
            else -> shell.show(tr("That message is further back than what’s loaded"))
        }
    }
    val byId = remember(messages) { messages.associateBy { it.id } }
    val places = remember(messages) { messagePlaces(messages) }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize(), list, reverseLayout = true, contentPadding = PaddingValues(top = space(2), bottom = below + space(2))) {
            itemsIndexed(newestFirst, key = { _, m -> m.id }) { i, message ->
                MessageView(
                    shell, connection, message, places[messages.lastIndex - i], parent = byId[message.replyTo], pinned = message.id in pinned, lit = lit == message.id,
                    jump = message.replyTo?.let { id -> { connection.jumpTo(conversation, id) { shell.jumpTo = it } } },
                    reply = ({ connection.replying[message.conversation] = message }).takeIf { canReplyTo(message) && connection.may(message.conversation, "send_messages") },
                )
            }
            if (!older) item("start") { start() }
        }
        if (top && older) Box(Modifier.align(Alignment.TopCenter).padding(12.dp)) { Spinner(c.muted) }
        val fresh = connection.newBelow[conversation] ?: 0
        if (detached || far || fresh > 0) Row(
            Modifier.align(Alignment.BottomCenter).padding(bottom = below + space(2)).shadow(12.dp, CircleShape).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
                .semantics(mergeDescendants = true) { contentDescription = if (fresh > 0) trf("{count} new. Jump to latest", "count" to fresh) else tr("Jump to latest") }
                .clickable(role = Role.Button) { connection.toPresent(conversation); scope.launch { list.scrollToItem(0) } }
                .height(40.dp).padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            IconView(Icon.ArrowDownBold, 16.dp, c.text)
            Txt(tr("Jump to latest"), c.text, 14.sp, weight = FontWeight.W600)
            UnreadPill(fresh)
        }
    }
}

val MENTION = Regex("""\[([^\]]+)\]\(mention:[^)]*\)""")

fun marksOf(message: ChatMessage, pinned: Boolean): String {
    val shared = message.sharedBy?.let { trf("shared by {name}", "name" to message.sharedName.ifEmpty { tr("them") }) }
    return listOfNotNull(tr("pinned").takeIf { pinned }, tr("edited").takeIf { message.edited }, shared).joinToString(" · ")
}

@Composable
fun MessageRow(
    shell: Shell, connection: ServerConnection, message: ChatMessage, showHeader: Boolean, mine: Boolean, pinned: Boolean, picture: ImageBitmap?,
    parent: ChatMessage?, answer: Boolean, thread: ThreadSummary?, jump: (() -> Unit)?, onHold: (Float) -> Unit,
) {
    val c = colors
    var top by remember { mutableFloatStateOf(0f) }
    val hold = Modifier.onGloballyPositioned { top = it.positionInWindow().y }
        .onHold(message.id) { onHold(top + it.y) }
    val compact = shell.messageLayout == "compact"
    val right = mine && shell.ownSide == "right"
    val face = !compact
    val links = shell.channelLinks(connection.server.host)
    val open = shell.cardOf(connection, message.sender)?.let { Modifier.clickable(onClickLabel = tr("Show card"), onClick = it) } ?: Modifier
    val avatar = @Composable { if (showHeader) Avatar(40.dp, open, picture = picture, initial = message.initial) else Spacer(Modifier.size(40.dp, 0.dp)) }
    Row(
        Modifier.fillMaxWidth().then(hold).semantics(mergeDescendants = true) {}
            .padding(start = space(4), end = space(4), top = if (showHeader) (if (compact) space(3) else space(2)) else 0.dp, bottom = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(if (compact) 0.dp else space(3)),
    ) {
        if (face && !right) avatar()
        Column(
            Modifier.weight(1f),
            horizontalAlignment = if (right) Alignment.End else Alignment.Start,
            verticalArrangement = Arrangement.spacedBy(if (compact) 2.dp else 0.dp),
        ) {
            if (answer) AnswerMark()
            if (message.replyTo != null) ReplyStub(parent, jump)
            if (showHeader) {
                Row(horizontalArrangement = Arrangement.spacedBy(space(2)), verticalAlignment = Alignment.Bottom) {
                    Txt(
                        if (compact) message.name.uppercase() else message.name,
                        connection.nameColor(message.sender, c.bg.luminance() < 0.5f) ?: c.text,
                        if (compact) 12.5.sp else 16.sp,
                        Modifier.weight(1f, fill = false).then(open),
                        weight = FontWeight.W700,
                        lineHeight = if (compact) 17.sp else 21.sp,
                        letterSpacing = if (compact) 0.7.sp else TextUnit.Unspecified,
                        oneLine = true,
                    )
                    if (message.bot) BotTag()
                    messageTime(message.createdAt)?.let { Txt(it, c.muted, if (compact) 11.sp else 13.sp, lineHeight = if (compact) 17.sp else 21.sp) }
                }
            }
            val filesOnly = message.cardOnly || message.text.isEmpty() && (message.files.isNotEmpty() || message.poll != null || message.cards.isNotEmpty())
            if (!filesOnly) {
                MessageText(message, if (compact) 16.5.sp else 16.sp, if (compact) 24.sp else 22.sp, align = if (right) TextAlign.End else TextAlign.Start, links = links)
            }
            message.poll?.let { p -> PollCard(p) { connection.vote(message, it) } }
            if (message.files.isNotEmpty()) Attachments(shell, connection.opened(message.files, shell.sealedDir), reportOf(connection, message))
            if (message.cards.isNotEmpty()) WebhookCards(shell, connection, message)
            if (message.links.isNotEmpty()) Box(Modifier.onHold(message.id) { onHold(top) }) { LinkCards(shell, connection, message, mine) }
            thread?.let { RepliesLine(shell, connection, it) }
            if (pinned || message.edited || message.sharedBy != null) Txt(marksOf(message, pinned), c.muted, 12.sp, Modifier.onPill())
            if (message.reactions.isNotEmpty()) ReactionChips(shell, connection, message)
        }
        if (face && right) avatar()
    }
}

@Composable
fun Composer(shell: Shell, connection: ServerConnection, channel: Channel, beside: Boolean, threadId: String? = null, chain: ChainBox? = null) {
    val c = colors
    val key = chain?.key ?: threadId?.let { "${channel.id}/$it" } ?: channel.id
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val draft = remember(connection, connection.me, key) {
        connection.composers.getOrPut(key) {
            ChannelDraft(connection.me?.takeIf { it.isNotBlank() }?.let {
                DraftStore(context, connection.server, it, channel.id, threadId ?: chain?.key)
            })
        }
    }
    var staged by draft::staged
    val uploading = draft.uploading
    var problem by draft::problem
    val editing = connection.editing[key]
    var editText by remember(connection, key, editing?.id) { mutableStateOf(editing?.draft ?: editing?.text.orEmpty()) }
    val text = if (editing != null) editText else draft.text
    val field = rememberEditor(connection, key, editing?.id, text) { if (editing != null) editText = it else draft.text = it }
    var typedAt by remember(key) { mutableLongStateOf(0L) }
    val stopTyping = { if (typedAt != 0L) { typedAt = 0L; connection.sendTyping(channel.id, threadId, false) } }
    LaunchedEffect(text) {
        val now = System.currentTimeMillis()
        if (text.isBlank()) stopTyping() else if (now - typedAt >= 3000) { typedAt = now; connection.sendTyping(channel.id, threadId, true) }
    }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle, draft) {
        val away = LifecycleEventObserver { _, e -> if (e == Lifecycle.Event.ON_STOP) { draft.flush(); stopTyping() } }
        lifecycle.addObserver(away)
        onDispose { lifecycle.removeObserver(away); draft.flush(); stopTyping() }
    }
    LaunchedEffect(connection, key, connection.returned[key], text, editing, uploading, staged) {
        if (editing == null && text.isEmpty() && !uploading && staged.isEmpty()) {
            connection.returned.remove(key)?.let { draft.text = it }
        }
    }
    val focus = remember { FocusRequester() }
    LaunchedEffect(connection.replying[key]?.id) { if (connection.replying[key] != null) focus.requestFocus() }
    LaunchedEffect(editing?.id) { if (editing != null) focus.requestFocus() }
    val stopEditing = { connection.editing.remove(key); Unit }
    val room = MAX_ATTACHMENTS - staged.size
    val take = { uris: List<android.net.Uri>, photo: Boolean ->
        scope.launch {
            val picked = withContext(Dispatchers.IO) { uris.take(room).map { stage(context, it, photo) } }
            if (null in picked) problem = tr("Couldn’t read that file.")
            staged = (staged + picked.filterNotNull()).take(MAX_ATTACHMENTS)
        }
    }
    LaunchedEffect(connection, key, connection.shared[key]) {
        val incoming = connection.shared.remove(key) ?: return@LaunchedEffect
        if (draft.text.isBlank()) incoming.text?.let { draft.text = it }
        take(incoming.files.map { it.uri }, true)
    }
    var shot by remember { mutableStateOf<java.io.File?>(null) }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { ok ->
        val file = shot ?: return@rememberLauncherForActivityResult
        if (ok) take(listOf(context.shareable(file)), true).invokeOnCompletion { file.delete() } else file.delete()
    }
    val allowCamera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) camera.launch(context.shareable(newShot(context).also { shot = it }))
        else problem = tr("Camera access is off for Gryt. Turn it on in Settings.")
    }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(MAX_ATTACHMENTS)) { take(it, true) }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { take(it, false) }
    val add = {
        if (room <= 0 || uploading) shell.show(if (uploading) tr("Still sending the last files") else trf("You can send up to {count} files at once", "count" to MAX_ATTACHMENTS))
        else shell.sheet = Sheet(tr("Add a picture or a file"), null, listOf(
            SheetOption(tr("Camera")) { problem = null; allowCamera.launch(android.Manifest.permission.CAMERA) },
            SheetOption(tr("Photos")) { problem = null; photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
            SheetOption(tr("Files")) { problem = null; files.launch(arrayOf("*/*")) },
        ) + listOfNotNull(SheetOption(tr("Poll")) { problem = null; shell.whenTermsAgreed { connection.polling = true } }.takeIf { key == channel.id && connection.pollRoles != null && connection.may(channel.id, "send_messages") }))
    }
    val label = if (editing != null) tr("Edit your message") else if (key != channel.id) tr("Reply in thread") else trf("Message #{channel}", "channel" to shortChannelName(channel.name.replace(Regex(":\\w+:\\s*"), "")))
    val send = {
        stopTyping()
        val body = text.trim()
        if (editing != null) {
            connection.edit(channel.id, editing, body)
            stopEditing()
        } else if (!uploading) {
            val replying = connection.replying[key]?.id
            val replyTo = replying ?: chain?.newest
            val files = staged
            shell.whenTermsAgreed {
                if (!draft.uploading && draft.text == text && files == draft.staged && replying == connection.replying[key]?.id) {
                    if (files.isEmpty()) {
                        if (connection.send(channel.id, body, replyTo = replyTo, threadId = threadId)) {
                            connection.replying.remove(key)
                            draft.text = ""
                            draft.flush()
                        } else problem = tr("Reconnect before sending.")
                    } else {
                        val id = draft.begin(replying)
                        if (!connection.send(channel.id, body, files.map { it.json }, replyTo, threadId, id)) draft.interrupt()
                    }
                }
            }
        }
    }
    val bottom = if (beside) Bar.space() else 0.dp
    val shape = RoundedCornerShape(if (staged.isEmpty()) Radius.xl else 20.dp)
    Column(
        Modifier.composerGround(editing != null || connection.replying[key] != null, space(2) + bottom + 26.dp).padding(WindowInsets.navigationBars.union(WindowInsets.ime).asPaddingValues())
            .padding(start = space(3), end = space(3), bottom = space(2) + bottom),
        verticalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        if (editing != null) EditBar(editing, stopEditing)
        else connection.replying[key]?.let { ReplyBar(shell, it, it.sender == connection.me) { connection.replying.remove(key) } }
        Column(Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape)) {
            if (editing == null && staged.isNotEmpty()) {
                StagedStrip(staged, uploading) { gone ->
                    if (staged.size == 1) problem = null
                    staged = staged - gone
                }
                Box(Modifier.fillMaxWidth().height(1.dp).background(c.border))
            }
            EditorTools(field, connection, channel.id, editing == null)
            problem?.let { Txt(it, c.dangerText, 12.5.sp, Modifier.padding(start = space(4), end = space(4), top = space(2))) }
            Row(
                Modifier.fillMaxWidth().padding(space(1.5f)),
                verticalAlignment = Alignment.Bottom,
                horizontalArrangement = Arrangement.spacedBy(space(1)),
            ) {
                if (editing == null) Box(
                    Modifier.size(36.dp).clip(CircleShape).background(c.surfaceRaised).clickable(role = Role.Button, onClick = add)
                        .semantics { contentDescription = tr("Add a picture or a file") },
                    contentAlignment = Alignment.Center,
                ) { IconView(Icon.PlusBold, 18.dp, c.text) }
                BasicTextField(
                    field.value,
                    field.change,
                    Modifier.weight(1f).keepsDrags().heightIn(max = 140.dp).focusRequester(focus).onFocusChanged { if (!it.isFocused) stopTyping() }.semantics { contentDescription = label },
                    textStyle = TextStyle(color = c.text, fontSize = 16.sp, fontFamily = Atkinson, lineHeightStyle = UNTRIMMED),
                    visualTransformation = rememberLook(16.sp),
                    cursorBrush = SolidColor(c.accent),
                    decorationBox = { inner ->
                        Box(Modifier.padding(horizontal = space(3), vertical = space(2))) {
                            if (text.isEmpty()) Txt(label, c.muted, 16.sp, oneLine = true)
                            inner()
                        }
                    },
                )
                if (text.isNotBlank() || staged.isNotEmpty()) {
                    Box(
                        Modifier.padding(bottom = 2.dp).size(32.dp).clip(CircleShape).background(c.accent)
                            .semantics { contentDescription = if (editing != null) tr("Save") else if (uploading) tr("Sending") else tr("Send") }.clickable(role = Role.Button, onClick = send),
                        contentAlignment = Alignment.Center,
                    ) { if (editing != null) IconView(Icon.CheckBold, 20.dp, c.onAccent) else if (uploading) Spinner(c.onAccent, 18.dp) else IconView(Icon.ArrowUpBold, 18.dp, c.onAccent) }
                }
            }
        }
    }
}

@Composable
fun TermsPrompt(shell: Shell) {
    if (shell.termsWaiting == null) return
    val c = colors
    val keyboard = LocalSoftwareKeyboardController.current
    LaunchedEffect(Unit) { keyboard?.hide() }
    val link = TextLinkStyles(SpanStyle(color = c.accentText, textDecoration = TextDecoration.Underline))
    val agree = buildAnnotatedString {
        for (part in tr("Please agree to the {terms} and the {guidelines}.").split(Regex("(?=\\{)|(?<=\\})"))) when (part) {
            "{terms}" -> withLink(LinkAnnotation.Url(TERMS_URL, link)) { append(tr("Terms of Use")) }
            "{guidelines}" -> withLink(LinkAnnotation.Url(GUIDELINES_URL, link)) { append(tr("Community Guidelines")) }
            else -> append(part)
        }
    }
    val body = TextStyle(color = c.muted, fontSize = 15.sp, lineHeight = 21.sp, fontFamily = Atkinson, lineHeightStyle = UNTRIMMED)
    BottomSheet({ shell.declineTerms() }) {
        Column(Modifier.padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(space(3))) {
            Txt(tr("Before you post"), c.text, 18.sp, weight = FontWeight.W600)
            BasicText(agree, style = body)
            Txt(tr("Abusive content and abusive people aren’t tolerated. You can report both, and block anyone who bothers you."), c.muted, 15.sp, lineHeight = 21.sp)
            Row(Modifier.fillMaxWidth().padding(top = space(1)), horizontalArrangement = Arrangement.spacedBy(space(2), Alignment.End)) {
                GrytButton(tr("Not now"), Tone.Ghost, size = ButtonSize.Medium) { shell.declineTerms() }
                GrytButton(tr("Agree"), size = ButtonSize.Medium) { shell.agreeToTerms() }
            }
        }
    }
}
