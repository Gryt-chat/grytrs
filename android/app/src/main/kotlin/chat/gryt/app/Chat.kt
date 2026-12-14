package chat.gryt.app

import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.gestures.detectTapGestures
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
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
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
import androidx.compose.ui.input.pointer.pointerInput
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver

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
    BackHandler(!beside) { shell.channelId = null }
    connection.thread?.let { return ThreadScreen(shell, connection, channel, it, beside) }
    if (shell.searchingChannel) return ChannelSearch(shell, connection, channel)
    val block = if (beside) Modifier else Modifier.clickable(remember { MutableInteractionSource() }, null) {}
    if (channel.forum) return Column(Modifier.fillMaxSize().background(c.bg).then(block)) {
        ChannelHeader(shell, connection, channel, beside, newTopic = if (connection.may(channel.id, "send_messages")) { { connection.composingTopic = true } } else null)
        ForumBody(shell, connection, channel, Modifier.weight(1f))
    }
    Column(Modifier.fillMaxSize().background(c.bg).then(block)) {
        ChannelHeader(shell, connection, channel, beside)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            val messages = connection.messages[channel.id]
            when {
                messages == null -> {}
                messages.isEmpty() -> Txt("No messages yet. Say something.", c.muted, 15.sp, Modifier.align(Alignment.Center).padding(space(8)), lineHeight = 21.sp, align = TextAlign.Center)
                else -> MessageList(shell, connection, channel.id, messages, connection.pins[channel.id].orEmpty().map { it.id }.toSet())
            }
        }
        TypingLine(connection.typingLine?.takeIf { it.first == channel.id }?.second)
        Composer(shell, connection, channel, beside)
    }
}

@Composable
private fun ChannelHeader(shell: Shell, connection: ServerConnection, channel: Channel, beside: Boolean, newTopic: (() -> Unit)? = null) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }
            .padding(WindowInsets.statusBars.asPaddingValues()).padding(top = space(1), bottom = space(2), start = space(2), end = space(4)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        if (!beside) {
            Box(
                Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
                    .semantics { contentDescription = "Back" }.clickable(role = Role.Button) { shell.channelId = null },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.CaretLeftBold, 20.dp, c.text) }
        }
        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2.5f))) {
            Box(Modifier.size(32.dp).clip(RoundedCornerShape(10.dp)).background(c.surfaceRaised), contentAlignment = Alignment.Center) {
                IconView(if (channel.forum) Icon.ChatsTeardropFill else Icon.HashBold, 16.dp, c.muted)
            }
            Column(Modifier.weight(1f).clickable(role = Role.Button, onClickLabel = "Channel options") { shell.sheet = channelSheet(shell, connection, channel) }) {
                Txt(channel.name, c.text, 17.sp, weight = FontWeight.W700, oneLine = true)
                shell.server?.let { Txt(it.name.ifEmpty { it.host }, c.muted, 12.sp, oneLine = true) }
            }
        }
        newTopic?.let { NewTopicButton(it) }
        Box(
            Modifier.size(40.dp).clip(CircleShape).semantics { contentDescription = "Pinned messages" }.clickable(role = Role.Button) {
                connection.pins.remove(channel.id)
                connection.fetchPins(channel.id)
                shell.pinsOpen = true
            },
            contentAlignment = Alignment.Center,
        ) { PinnedMessagesIcon(20.dp, c.muted) }
    }
}

@Composable
private fun MessageList(shell: Shell, connection: ServerConnection, conversation: String, messages: List<ChatMessage>, pinned: Set<String>) {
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
    var lit by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(top, older) { if (top && older) connection.history(conversation, "older") }
    LaunchedEffect(near, detached, connection.openedAt, shell.jumpTo) {
        // A fresh window opens scrolled to its newest row; the jump has to land before that counts as near.
        if (near && detached && connection.openedAt == null && shell.jumpTo == null) connection.history(conversation, "newer")
        if (near && !detached) connection.newBelow.remove(conversation)
    }
    LaunchedEffect(newestFirst.firstOrNull()?.id) {
        if (detached) return@LaunchedEffect
        if (list.firstVisibleItemIndex <= 1) list.animateScrollToItem(0) else connection.newBelow[conversation] = (connection.newBelow[conversation] ?: 0) + 1
    }
    LaunchedEffect(shell.jumpTo) {
        val id = shell.jumpTo ?: return@LaunchedEffect
        val at = newestFirst.indexOfFirst { it.id == id }
        if (at >= 0) list.animateScrollToItem(at).also { lit = id }
        shell.jumpTo = null
    }
    LaunchedEffect(lit) { if (lit != null) delay(1500).also { lit = null } }
    LaunchedEffect(connection.openedAt) {
        val at = connection.openedAt ?: return@LaunchedEffect
        connection.openedAt = null
        when (at.optString("result")) {
            "window" -> shell.jumpTo = at.getString("message_id")
            "missing" -> shell.show("That message isn’t there any more")
            else -> shell.show("That message is further back than what’s loaded")
        }
    }
    val byId = remember(messages) { messages.associateBy { it.id } }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(Modifier.fillMaxSize(), list, reverseLayout = true, contentPadding = PaddingValues(vertical = space(2))) {
            val places = messagePlaces(messages)
            itemsIndexed(newestFirst, key = { _, m -> m.id }) { i, message ->
                val place = places[messages.lastIndex - i]
                Column(Modifier.background(if (lit == message.id) c.accent.copy(alpha = 0.15f) else Color.Transparent)) {
                    place.day?.let { DayDivider(it) }
                    SwipeToReply(canReplyTo(message) && connection.may(message.conversation, "send_messages"), { connection.replying[message.conversation] = message }) {
                        MessageRow(message, showHeader = place.header, reply = message.replyTo?.let { id -> @Composable { ReplyStub(byId[id]) { connection.jumpTo(conversation, id) { shell.jumpTo = it } } } }, pinned = message.id in pinned, picture = shell.picture(connection, message.sender), layout = shell.messageLayout, side = shell.ownSide, mine = message.sender == connection.me, cards = { LinkCards(shell, connection, message.links, message.conversation) }, files = { Attachments(shell, message.files) }, reactions = { ReactionChips(shell, connection, message) }, thread = connection.threads[message.id]?.takeIf { it.replies > 0 && message.threadId == null }?.let { t -> @Composable { RepliesLine(shell, connection, t) } }, links = shell.channelLinks(connection.server.host), nameColor = connection.nameColor(message.sender, colors.bg.luminance() < 0.5f), onVote = { connection.vote(message, it) }, onOpen = connection.members.firstOrNull { it.id == message.sender }?.let { m -> { shell.card = CardOpen(connection.server.host, m) } }) {
                            shell.held = Held(message, it)
                        }
                    }
                }
            }
        }
        if (top && older) Box(Modifier.align(Alignment.TopCenter).padding(12.dp)) { Spinner(c.muted) }
        val fresh = connection.newBelow[conversation] ?: 0
        if (detached || far || fresh > 0) Row(
            Modifier.align(Alignment.BottomCenter).padding(bottom = space(2)).shadow(12.dp, CircleShape).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
                .semantics(mergeDescendants = true) { contentDescription = if (fresh > 0) "$fresh new. Jump to latest" else "Jump to latest" }
                .clickable(role = Role.Button) { connection.toPresent(conversation); scope.launch { list.scrollToItem(0) } }
                .height(40.dp).padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            IconView(Icon.ArrowDownBold, 16.dp, c.text)
            Txt("Jump to latest", c.text, 14.sp, weight = FontWeight.W600)
            UnreadPill(fresh)
        }
    }
}

val MENTION = Regex("""\[([^\]]+)\]\(mention:[^)]*\)""")

@Composable
fun MessageRow(
    message: ChatMessage,
    showHeader: Boolean,
    pinned: Boolean,
    picture: ImageBitmap? = null,
    layout: String = "cozy",
    side: String = "left",
    mine: Boolean = false,
    cards: (@Composable () -> Unit)? = null,
    files: (@Composable () -> Unit)? = null,
    thread: (@Composable () -> Unit)? = null,
    reactions: (@Composable () -> Unit)? = null,
    links: ChannelLinks? = null,
    nameColor: Color? = null,
    reply: (@Composable () -> Unit)? = null,
    answer: Boolean = false,
    onVote: ((List<Int>) -> Unit)? = null,
    onOpen: (() -> Unit)? = null,
    onHold: (Float) -> Unit,
) {
    val c = colors
    var top by remember { mutableFloatStateOf(0f) }
    val hold = Modifier.onGloballyPositioned { top = it.positionInWindow().y }
        .pointerInput(message.id) { detectTapGestures(onLongPress = { onHold(top + it.y) }) }
    if (message.sender == "system") {
        return Row(
            Modifier.fillMaxWidth().then(hold).padding(start = space(4) + 40.dp + space(3), end = space(4), top = space(1.5f), bottom = space(1.5f)),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(space(2)),
        ) {
            IconView(Icon.SignInBold, 14.dp, c.muted)
            Txt(message.text.replace(MENTION, "$1"), c.muted, 14.sp)
            messageTime(message.createdAt)?.let { Txt(it, c.muted, 12.sp) }
        }
    }
    val compact = layout == "compact"
    val bubbles = layout == "bubbles"
    val right = mine && side == "right"
    val face = !compact && !(bubbles && right)
    val open = onOpen?.let { Modifier.clickable(onClickLabel = "Show card", onClick = it) } ?: Modifier
    val avatar = @Composable { if (showHeader) Avatar(40.dp, open, picture = picture) else Spacer(Modifier.size(40.dp, 0.dp)) }
    Row(
        Modifier.fillMaxWidth().then(hold).semantics(mergeDescendants = true) {}
            .padding(start = space(4), end = space(4), top = if (showHeader) (if (compact) space(3) else space(2)) else 0.dp, bottom = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(if (compact) 0.dp else space(3)),
    ) {
        if (face && !right) avatar()
        Column(
            Modifier.weight(1f),
            horizontalAlignment = if (right) Alignment.End else Alignment.Start,
            verticalArrangement = Arrangement.spacedBy(if (bubbles) 4.dp else if (compact) 2.dp else 0.dp),
        ) {
            if (answer) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                IconView(Icon.CheckBold, 12.dp, c.success)
                Txt("The answer", c.success, 12.sp, weight = FontWeight.W700)
            }
            reply?.invoke()
            if (showHeader) {
                Row(horizontalArrangement = Arrangement.spacedBy(space(2)), verticalAlignment = Alignment.Bottom) {
                    // Your own bubbles on the right carry only the time.
                    if (!(bubbles && right)) Txt(
                        if (compact) message.name.uppercase() else message.name,
                        nameColor ?: if (bubbles) c.muted else c.text,
                        if (bubbles) 13.sp else if (compact) 12.5.sp else 16.sp,
                        Modifier.weight(1f, fill = false).then(open),
                        weight = if (bubbles) FontWeight.W600 else FontWeight.W700,
                        lineHeight = if (bubbles || compact) 17.sp else 21.sp,
                        letterSpacing = if (compact) 0.7.sp else TextUnit.Unspecified,
                        oneLine = true,
                    )
                    messageTime(message.createdAt)?.let { Txt(it, c.muted, if (compact) 11.sp else 13.sp, lineHeight = if (bubbles || compact) 17.sp else 21.sp) }
                }
            }
            val filesOnly = message.text.isEmpty() && (message.files.isNotEmpty() || message.poll != null)
            if (bubbles && !filesOnly) {
                val shape = RoundedCornerShape(Radius.md + 10.dp)
                MessageText(
                    message, 16.sp, 22.sp,
                    Modifier.padding(start = if (right) 40.dp else 0.dp, end = if (right) 0.dp else 40.dp)
                        .clip(shape).background(if (mine) c.accent.copy(alpha = 0.2f) else c.surfaceRaised).padding(10.dp),
                    links = links,
                )
            } else if (!filesOnly) {
                MessageText(message, if (compact) 16.5.sp else 16.sp, if (compact) 24.sp else 22.sp, align = if (right) TextAlign.End else TextAlign.Start, links = links)
            }
            message.poll?.let { p -> PollCard(p) { onVote?.invoke(it) } }
            if (message.files.isNotEmpty()) files?.invoke()
            if (message.links.isNotEmpty()) cards?.invoke()
            thread?.invoke()
            if (pinned || message.edited) Txt(listOfNotNull("pinned".takeIf { pinned }, "edited".takeIf { message.edited }).joinToString(" · "), c.muted, 12.sp)
            if (message.reactions.isNotEmpty()) reactions?.invoke()
        }
        if (face && right) avatar()
    }
}

@Composable
fun Composer(shell: Shell, connection: ServerConnection, channel: Channel, beside: Boolean, threadId: String? = null) {
    val c = colors
    val key = threadId?.let { "${channel.id}/$it" } ?: channel.id
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val draft = remember(connection, connection.me, key) {
        connection.composers.getOrPut(key) {
            ChannelDraft(connection.me?.takeIf { it.isNotBlank() }?.let {
                DraftStore(context, connection.server, it, channel.id, threadId)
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
    LaunchedEffect(connection, key, connection.returned[channel.id], text, editing, uploading, staged) {
        if (threadId == null && editing == null && text.isEmpty() && !uploading && staged.isEmpty()) {
            connection.returned.remove(channel.id)?.let { draft.text = it }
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
            if (null in picked) problem = "Couldn’t read that file."
            staged = (staged + picked.filterNotNull()).take(MAX_ATTACHMENTS)
        }
    }
    LaunchedEffect(connection, key, connection.shared[channel.id]) {
        if (threadId != null) return@LaunchedEffect
        val incoming = connection.shared.remove(channel.id) ?: return@LaunchedEffect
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
        else problem = "Camera access is off for Gryt. Turn it on in Settings."
    }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(MAX_ATTACHMENTS)) { take(it, true) }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { take(it, false) }
    val add = {
        if (room <= 0 || uploading) shell.show(if (uploading) "Still sending the last files" else "You can send up to $MAX_ATTACHMENTS files at once")
        else shell.sheet = Sheet("Add a picture or a file", null, listOf(
            SheetOption("Camera") { problem = null; allowCamera.launch(android.Manifest.permission.CAMERA) },
            SheetOption("Photos") { problem = null; photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
            SheetOption("Files") { problem = null; files.launch(arrayOf("*/*")) },
        ) + listOfNotNull(SheetOption("Poll") { problem = null; connection.polling = true }.takeIf { threadId == null && connection.pollRoles != null && connection.may(channel.id, "send_messages") }))
    }
    val label = if (editing != null) "Edit your message" else if (threadId != null) "Reply in thread" else "Message #${shortChannelName(channel.name)}"
    val send = {
        stopTyping()
        val body = text.trim()
        if (editing != null) {
            connection.edit(channel.id, editing, body)
            stopEditing()
        } else if (!uploading) {
            val replyTo = connection.replying[key]?.id
            val files = staged
            shell.whenTermsAgreed {
                if (!draft.uploading && draft.text == text && files == draft.staged && replyTo == connection.replying[key]?.id) {
                    if (files.isEmpty()) {
                        if (connection.send(channel.id, body, replyTo = replyTo, threadId = threadId)) {
                            connection.replying.remove(key)
                            draft.text = ""
                            draft.flush()
                        } else problem = "Reconnect before sending."
                    } else {
                        val id = draft.begin(replyTo)
                        if (!connection.send(channel.id, body, files.map { it.json }, replyTo, threadId, id)) draft.interrupt()
                    }
                }
            }
        }
    }
    val bottom = if (beside) Bar.space() else 0.dp
    val shape = RoundedCornerShape(if (staged.isEmpty()) Radius.xl else 20.dp)
    Column(
        Modifier.padding(WindowInsets.navigationBars.union(WindowInsets.ime).asPaddingValues())
            .padding(start = space(3), end = space(3), bottom = space(2) + bottom),
        verticalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        if (editing != null) EditBar(editing, stopEditing)
        else connection.replying[key]?.let { ReplyBar(it) { connection.replying.remove(key) } }
        Column(Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape)) {
            if (editing == null && staged.isNotEmpty()) {
                StagedStrip(staged, uploading) { gone ->
                    if (staged.size == 1) problem = null
                    staged = staged - gone
                }
                Box(Modifier.fillMaxWidth().height(1.dp).background(c.border))
            }
            EditorTools(field, connection, channel.id, editing == null)
            problem?.let { Txt(it, c.danger, 12.5.sp, Modifier.padding(start = space(4), end = space(4), top = space(2))) }
            Row(
                Modifier.fillMaxWidth().padding(space(1.5f)),
                verticalAlignment = Alignment.Bottom,
                horizontalArrangement = Arrangement.spacedBy(space(1)),
            ) {
                if (editing == null) Box(
                    Modifier.size(36.dp).clip(CircleShape).background(c.surfaceRaised).clickable(role = Role.Button, onClick = add)
                        .semantics { contentDescription = "Add a picture or a file" },
                    contentAlignment = Alignment.Center,
                ) { IconView(Icon.PlusBold, 18.dp, c.text) }
                BasicTextField(
                    field.value,
                    field.change,
                    Modifier.weight(1f).heightIn(max = 140.dp).focusRequester(focus).onFocusChanged { if (!it.isFocused) stopTyping() }.semantics { contentDescription = label },
                    textStyle = TextStyle(color = c.text, fontSize = 16.sp, lineHeight = 21.sp, fontFamily = Atkinson, lineHeightStyle = UNTRIMMED),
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
                            .semantics { contentDescription = if (editing != null) "Save" else if (uploading) "Sending" else "Send" }.clickable(role = Role.Button, onClick = send),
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
    BackHandler { shell.declineTerms() }
    val link = TextLinkStyles(SpanStyle(color = c.accent, textDecoration = TextDecoration.Underline))
    val agree = buildAnnotatedString {
        append("Please agree to the ")
        withLink(LinkAnnotation.Url(TERMS_URL, link)) { append("Terms of Use") }
        append(" and the ")
        withLink(LinkAnnotation.Url(GUIDELINES_URL, link)) { append("Community Guidelines") }
        append(".")
    }
    val body = TextStyle(color = c.muted, fontSize = 15.sp, lineHeight = 21.sp, fontFamily = Atkinson, lineHeightStyle = UNTRIMMED)
    Box(
        Modifier.fillMaxSize().background(Scrim).clickable(remember { MutableInteractionSource() }, null) { shell.declineTerms() }.padding(space(5)),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            Modifier.widthIn(max = 480.dp).fillMaxWidth().clip(RoundedCornerShape(Radius.lg)).background(c.surface).border(1.dp, c.border, RoundedCornerShape(Radius.lg))
                .clickable(remember { MutableInteractionSource() }, null) {}.padding(space(5)),
            verticalArrangement = Arrangement.spacedBy(space(3)),
        ) {
            Txt("Before you post", c.text, 18.sp, weight = FontWeight.W600)
            BasicText(agree, style = body)
            Txt("Abusive content and abusive people aren’t tolerated. You can report both, and block anyone who bothers you.", c.muted, 15.sp, lineHeight = 21.sp)
            Row(Modifier.fillMaxWidth().padding(top = space(1)), horizontalArrangement = Arrangement.spacedBy(space(2), Alignment.End)) {
                GrytButton("Not now", Tone.Ghost, size = ButtonSize.Medium) { shell.declineTerms() }
                GrytButton("Agree", size = ButtonSize.Medium) { shell.agreeToTerms() }
            }
        }
    }
}
