package chat.gryt.app

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.offset
import androidx.compose.ui.unit.toSize
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.geometry.Rect
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.msg
import chat.gryt.core.tr
import chat.gryt.core.trf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private val THEME_LINE = Regex("""^\[@[^\]]*]\(mention:[^)]*\) (removed the theme$|changed the theme($| to ))""")

@Composable
private fun Round(icon: Icon, size: Dp, label: String, tint: Color = colors.text, onClick: () -> Unit) {
    val c = colors
    Box(
        Modifier.size(44.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
            .semantics { contentDescription = label }.clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { IconView(icon, size, tint) }
}

@Composable
fun DmHeader(shell: Shell, connection: ServerConnection, conversation: Conversation) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 12.dp, top = 6.dp, bottom = 16.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Round(Icon.CaretLeftBold, 22.dp, tr("Back")) { shell.openDm = null }
        Row(
            Modifier.weight(1f).semantics { contentDescription = tr("Conversation info") }.clickable(role = Role.Button) { shell.dmInfoOpen = true },
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Avatar(32.dp, picture = shell.picture(connection, conversation.other?.id))
            Column {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Txt(conversation.title, c.text, 17.sp, Modifier.weight(1f, fill = false), weight = FontWeight.W700, oneLine = true)
                    IconView(Icon.CaretRightBold, 12.dp, c.text.copy(alpha = 0.7f))
                }
                Txt(shell.serverName(connection.server.host), c.text.copy(alpha = 0.7f), 13.sp, oneLine = true)
            }
        }
        if (connection.calling?.conversationId == conversation.id) Round(Icon.PhoneDisconnectFill, 22.dp, tr("Cancel the call"), c.dangerText) { shell.startCall(connection, conversation) }
        else {
            Round(Icon.PhoneFill, 22.dp, tr("Start a call")) { shell.startCall(connection, conversation) }
            Round(Icon.VideoCameraFill, 24.dp, tr("Start a video call")) { shell.startCall(connection, conversation, video = true) }
        }
    }
}

// The newest pin first; each tap goes to it and moves on to the next.
@Composable
fun DmPins(pins: List<ChatMessage>, onJump: (String) -> Unit) {
    val c = colors
    var at by remember(pins.size) { mutableIntStateOf(0) }
    val shown = pins[at.coerceAtMost(pins.lastIndex)]
    val text = shown.text.ifEmpty { if (shown.sealed) tr("Encrypted message") else tr("Attachment") }
    Row(
        Modifier.fillMaxWidth().height(58.dp).background(c.text.copy(alpha = 0.05f)).semantics(mergeDescendants = true) { contentDescription = trf("Pinned: {message}", "message" to text) }
            .clickable(role = Role.Button) { onJump(shown.id); at = (at + 1) % pins.size }.padding(start = 7.dp, end = 16.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Column(Modifier.height(32.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            repeat(pins.size.coerceAtMost(4)) { i -> Box(Modifier.weight(1f).width(2.dp).background(if (i == at.coerceAtMost(3)) c.text else c.border, CircleShape)) }
        }
        Box(Modifier.size(32.dp).background(c.surface, CircleShape), contentAlignment = Alignment.Center) { IconView(Icon.PushPinFill, 16.dp, c.text) }
        Txt(text, c.text, 15.sp, weight = FontWeight.W600, oneLine = true)
    }
}

// Something that happened rather than somebody talking, in the middle of the chat.
@Composable
fun DmLine(message: ChatMessage, me: String?, onThemes: () -> Unit) {
    val c = colors
    val theme = THEME_LINE.containsMatchIn(message.text)
    val own = me?.let { message.text.indexOf("](mention:$it)").takeIf { at -> at > 0 && message.text.startsWith("[@") && "]" !in message.text.take(at) }?.let { at -> "You" + message.text.drop(at + "](mention:$me)".length) } }
    val words = (own ?: message.text).replace(MENTION, "$1").replace("@", "")
    Box(Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, top = 14.dp, bottom = 6.dp), contentAlignment = Alignment.Center) {
        Row(Modifier.onPill(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Txt(if (theme) "$words." else words, c.text, 12.5.sp, align = TextAlign.Center)
            if (theme) BasicText(
                tr("Change theme"), Modifier.clickable(role = Role.Button, onClick = onThemes),
                style = TextStyle(color = c.accentText, fontSize = 12.5.sp, fontWeight = FontWeight.W700, fontFamily = Atkinson, textDecoration = TextDecoration.Underline, lineHeightStyle = UNTRIMMED),
            ) else messageTime(message.createdAt)?.let { Txt(it, c.muted, 12.5.sp) }
        }
    }
}

@Composable
fun DmTime(label: String) {
    Box(Modifier.fillMaxWidth().padding(top = 18.dp, bottom = 4.dp).semantics { heading() }, contentAlignment = Alignment.Center) {
        Txt(label, colors.muted, 12.sp, Modifier.onPill(), weight = FontWeight.W600)
    }
}

// A message in Bubbles, in any chat: no times, and a run from one person joined into one shape with their face at its foot.
@Composable
fun BubbleRow(
    shell: Shell, connection: ServerConnection, message: ChatMessage, place: MessagePlace, mine: Boolean, named: Boolean, pinned: Boolean, picture: ImageBitmap?,
    parent: ChatMessage?, answer: Boolean, thread: ThreadSummary?, jump: (() -> Unit)?, reply: (() -> Unit)?,
) {
    val c = colors
    val right = mine && shell.ownSide == "right"
    val pull = rememberDmPull(right)
    val bounds = remember { arrayOf(Rect.Zero) }
    val marks = pinned || message.edited
    val drop = if (message.reactions.isEmpty()) 0.dp else BADGE_DROP
    val card = shell.cardOf(connection, message.sender)?.let { Modifier.clickable(onClickLabel = tr("Show card"), onClick = it) } ?: Modifier
    Box(Modifier.fillMaxWidth().dmPull(pull, reply.takeIf { right })) {
        DmReplyIcon(pull)
        Row(
            Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}
                .padding(start = if (right) 72.dp else 16.dp, end = if (right) 8.dp else 56.dp, top = if (place.first) 12.dp else 2.dp),
            verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (!right) if (place.last) Avatar(28.dp, Modifier.padding(bottom = if (marks) 0.dp else drop).then(card), picture = picture, initial = message.initial) else Spacer(Modifier.width(28.dp))
            Column(Modifier.weight(1f).pulled(pull), horizontalAlignment = if (right) Alignment.End else Alignment.Start, verticalArrangement = Arrangement.spacedBy(2.dp)) {
                if (answer) AnswerMark()
                if (named && place.first && !mine && message.replyTo == null) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Txt(message.name, connection.nameColor(message.sender, c.bg.luminance() < 0.5f) ?: c.muted, 12.sp, Modifier.padding(bottom = 2.dp).then(card).onPill(), weight = FontWeight.W600, oneLine = true)
                    if (message.bot) BotTag()
                }
                if (message.replyTo != null) DmQuote(shell, connection, message, parent, named, right, jump)
                // Theirs only by the bubble: beside it, the same drag goes back.
                Box(
                    Modifier.padding(bottom = drop).dmPull(pull, reply.takeIf { !right }).onGloballyPositioned { bounds[0] = Rect(it.positionInWindow(), it.size.toSize()) }
                        .onHold(message.id) { shell.held = Held(message, bounds[0].top, bounds[0], place) },
                ) { DmBody(shell, connection, message, place, right, mine) }
                if (marks) Txt(listOfNotNull(tr("pinned").takeIf { pinned }, tr("edited").takeIf { message.edited }).joinToString(" · "), c.muted, 12.sp, Modifier.onPill())
                thread?.let { RepliesLine(shell, connection, it) }
            }
        }
    }
}

// The message itself, in the chat and lifted out of it by the hold menu.
@Composable
fun DmBody(shell: Shell, connection: ServerConnection, message: ChatMessage, place: MessagePlace, right: Boolean, mine: Boolean) {
    val c = colors
    val look = LocalDmLook.current
    Box {
        Column(horizontalAlignment = if (right) Alignment.End else Alignment.Start, verticalArrangement = Arrangement.spacedBy(2.dp)) {
            val (a, b) = (if (place.first) 20.dp else 4.dp) to (if (place.last) 20.dp else 4.dp)
            val shape = if (right) RoundedCornerShape(20.dp, a, b, 20.dp) else RoundedCornerShape(a, 20.dp, 20.dp, b)
            // Filled in its shape rather than clipped to it: uneven corners clip through a mask, one for every bubble in every frame.
            val fill = look?.let { Modifier.bubbleFill(it, mine, shape) } ?: if (mine) Modifier.background(c.bg, shape).background(c.accent.copy(alpha = 0.2f), shape) else Modifier.background(c.surfaceRaised, shape)
            // Emoji on their own are drawn big and stand on the chat like a picture.
            if (message.blocks?.firstOrNull()?.kind == "emoji") MessageText(message, 17.sp, 22.sp, Modifier.padding(horizontal = 5.dp))
            else if (!message.cardOnly && (message.text.isNotEmpty() || message.sealedNote != null)) BubbleInk(look, mine) {
                MessageText(message, 17.sp, 22.sp, fill.padding(horizontal = 13.dp, vertical = 9.dp), links = shell.channelLinks(connection.server.host))
            }
            message.poll?.let { p -> PollCard(p) { connection.vote(message, it) } }
            val files = connection.opened(message.files, shell.sealedDir)
            val voice = files.firstOrNull()?.voice
            if (voice != null) BubbleInk(look, mine) { VoiceNoteView(shell, files[0], voice, fill.padding(start = 5.dp, end = 12.dp, top = 5.dp, bottom = 5.dp)) }
            else if (files.isNotEmpty()) Attachments(shell, files, reportOf(connection, message))
            if (message.cards.isNotEmpty()) WebhookCards(shell, connection, message)
            if (message.links.isNotEmpty()) LinkCards(shell, connection, message, mine)
        }
        if (message.reactions.isNotEmpty()) DmReactions(shell, connection, message, Modifier.align(Alignment.BottomStart).offset(6.dp, BADGE_DROP))
    }
}

// Empty: camera, pictures, emoji and more. With something to send: only the text and Send.
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun DmComposer(shell: Shell, connection: ServerConnection, conversation: Conversation, chain: ChainBox? = null) {
    val c = colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val id = conversation.id
    val key = chain?.key ?: id
    val notice = connection.dmNotice(conversation)
    val draft = remember(connection, connection.me, key) { connection.privateDrafts.getOrPut(key) { ChannelDraft() } }
    val focus = remember { FocusRequester() }
    val replying = connection.replying[key]
    val replyTo = replying?.id ?: chain?.newest
    LaunchedEffect(replying?.id) { if (replying != null) focus.requestFocus() }
    val editing = connection.editing[key]
    var edited by remember(connection, key, editing?.id) { mutableStateOf(editing?.draft ?: editing?.text.orEmpty()) }
    val text = if (editing == null) draft.text else edited
    LaunchedEffect(connection, key, connection.returned[key], text, editing) {
        if (editing == null && text.isEmpty()) connection.returned.remove(key)?.let { draft.text = it }
    }
    LaunchedEffect(editing?.id) { if (editing != null) focus.requestFocus() }
    val field = rememberEditor(connection, key, editing?.id, text) { if (editing == null) draft.text = it else edited = it }
    val stopEditing = { connection.editing.remove(key); Unit }

    var staged by draft::staged
    var problem by draft::problem
    val sending = connection.dmFiles[id] != null
    val take = { uris: List<android.net.Uri>, photo: Boolean ->
        scope.launch {
            val picked = withContext(Dispatchers.IO) { uris.take(MAX_ATTACHMENTS - staged.size).map { stage(context, it, photo) } }
            if (null in picked) problem = tr("Couldn’t read that file.")
            staged = (staged + picked.filterNotNull()).take(MAX_ATTACHMENTS)
        }
    }
    var shot by remember { mutableStateOf<java.io.File?>(null) }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { ok ->
        val file = shot ?: return@rememberLauncherForActivityResult
        if (ok) take(listOf(context.shareable(file)), true).invokeOnCompletion { file.delete() } else file.delete()
    }
    val allowCamera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) camera.launch(context.shareable(newShot(context).also { shot = it })) else problem = tr("Camera access is off for Gryt. Turn it on in Settings.")
    }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(MAX_ATTACHMENTS)) { take(it, true) }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { take(it, false) }
    val attach = { then: () -> Unit ->
        problem = null
        if (conversation.limits != null) shell.show(conversation.limits.files) else then()
    }
    val recorder = shell.recordings[key]
    DisposableEffect(key) { onDispose { shell.recordings[key]?.stop() } }
    var choosingEmoji by remember { mutableStateOf(false) }

    val send: () -> Unit = {
        val body = text.trim()
        val limited = conversation.limits?.let { it.hint ?: it.tooLong.takeIf { _ -> body.length > it.max } }
        if (editing != null) {
            if (body.isEmpty()) shell.show(tr("Write something first"), tr("To remove the message, hold it and pick Delete."))
            else {
                connection.edit(id, editing, body)
                stopEditing()
            }
        } else if (limited != null) shell.show(limited)
        else if (notice != null) shell.show(notice, tr("Your message is still in the box."))
        else if (!sending) shell.whenTermsAgreed {
            if (staged.isNotEmpty()) {
                problem = null
                connection.sendFiles(conversation, body, staged.map { it.json }, replyTo) { error ->
                    if (error != null) problem = error
                    else {
                        staged = emptyList()
                        draft.text = ""
                        connection.replying.remove(key)
                    }
                }
            } else {
                if (conversation.kind == "group") connection.sendGroup(id, body, replyTo) else connection.sendDm(id, body, replyTo)
                if (draft.text == text) draft.text = ""
                if (connection.replying[key] == replying) connection.replying.remove(key)
            }
        }
    }
    val idle = text.isBlank() && staged.isEmpty() && editing == null
    val themed = LocalDmLook.current != null
    val shape = RoundedCornerShape(21.5.dp)
    Column(
        Modifier.composerGround(editing != null || replying != null, 8.dp + 21.5.dp).padding(WindowInsets.navigationBars.union(WindowInsets.ime).asPaddingValues()).padding(start = 8.dp, end = 8.dp, bottom = 8.dp),
        verticalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        if (editing != null) EditBar(editing, stopEditing) else replying?.let { ReplyBar(shell, it, it.sender == connection.me) { connection.replying.remove(key) } }
        Box(Modifier.background(c.surface, RoundedCornerShape(14.dp))) { EditorTools(field, connection, id, true) }
        // The box stays under the recorder, so the keyboard doesn't drop.
        Box(contentAlignment = Alignment.BottomCenter) { Column(Modifier.fillMaxWidth().alpha(if (recorder == null) 1f else 0f).clip(shape).background(c.surface.copy(alpha = 0.96f)).border(1.dp, c.border.copy(alpha = 0.6f), shape)) {
            if (staged.isNotEmpty()) StagedStrip(staged, sending) { gone -> staged = staged - gone }
            problem?.let { Txt(it, c.dangerText, 13.sp, Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp)) }
            Row(Modifier.fillMaxWidth().heightIn(min = 43.dp), verticalAlignment = Alignment.Bottom) {
                if (editing == null) Box(
                    Modifier.padding(start = 5.dp, bottom = 4.5.dp).size(34.dp).clip(CircleShape).background(if (themed) c.accent else c.text.copy(alpha = 0.08f))
                        .semantics { contentDescription = tr("Add a picture or a file") }.clickable(role = Role.Button) {
                            shell.sheet = Sheet(tr("Add"), null, listOfNotNull(
                                SheetOption(tr("Camera")) { attach { allowCamera.launch(android.Manifest.permission.CAMERA) } },
                                SheetOption(tr("Photos")) { attach { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) } },
                                SheetOption(tr("Files")) { attach { files.launch(arrayOf("*/*")) } },
                                SheetOption(tr("Theme")) { shell.openDmThemes(DmTarget(connection.server.host, id), conversation.theme) }.takeIf { conversation.themes && chain == null },
                            ))
                        },
                    contentAlignment = Alignment.Center,
                ) { IconView(Icon.PlusBold, 20.dp, if (themed) c.onAccent else c.text) }
                BasicTextField(
                    field.value, field.change,
                    Modifier.weight(1f).keepsDrags().heightIn(max = 140.dp).focusRequester(focus).semantics { contentDescription = if (editing != null) tr("Edit your message") else trf("Message {name}", "name" to conversation.title) },
                    textStyle = TextStyle(color = c.text, fontSize = 17.sp, fontFamily = Atkinson, lineHeightStyle = UNTRIMMED),
                    visualTransformation = rememberLook(17.sp),
                    cursorBrush = SolidColor(c.accent),
                    decorationBox = { inner ->
                        Box(Modifier.padding(start = if (editing == null) 9.dp else 16.dp, top = 11.dp, bottom = 11.dp)) {
                            if (text.isEmpty()) Txt(if (editing != null) tr("Edit your message") else if (chain != null) tr("Reply in thread") else conversation.limits?.hint ?: tr("Message …"), c.muted, 17.sp, lineHeight = 21.sp, oneLine = true)
                            inner()
                        }
                    },
                )
                Small(Icon.SmileyFill, tr("Emoji")) { connection.ask(org.json.JSONObject(mapOf("type" to "emoji_picker"))); choosingEmoji = true }
                if (idle) Row(Modifier.padding(end = 6.dp)) {
                    Small(Icon.MicrophoneFill, tr("Record a voice message")) { attach { shell.record(key) } }
                } else Box(
                    Modifier.padding(start = 2.dp, end = 5.dp, bottom = 4.5.dp).size(50.dp, 34.dp).clip(CircleShape).background(c.accent)
                        .semantics { contentDescription = if (editing != null) tr("Save") else if (sending) tr("Sending") else tr("Send") }.clickable(role = Role.Button, onClick = send),
                    contentAlignment = Alignment.Center,
                ) { if (sending) Spinner(c.onAccent, 18.dp) else IconView(if (editing != null) Icon.CheckBold else Icon.PaperPlaneTiltFill, 19.dp, c.onAccent) }
            }
        }
            recorder?.let { rec ->
                VoiceBar(rec, sending, Modifier, onDrop = {
                    if (!sending) {
                        rec.drop()
                        shell.recordings.remove(key)
                        problem = null
                    }
                }) {
                    rec.stop()
                    if (notice != null) {
                        shell.show(notice, tr("Your voice message is still here."))
                    } else if (!sending) shell.whenTermsAgreed {
                        problem = null
                        connection.sendFiles(conversation, "", listOf(rec.finish()), replyTo) { error ->
                            if (error != null) problem = error
                            else {
                                shell.recordings.remove(key)
                                connection.replying.remove(key)
                            }
                        }
                    }
                }
            }
        }
        if (recorder != null) problem?.let { Txt(it, c.dangerText, 13.sp, Modifier.background(c.surface, CircleShape).padding(horizontal = 12.dp, vertical = 6.dp)) }
    }
    if (choosingEmoji) EmojiPicker(shell, connection, msg("Emoji"), { choosingEmoji = false }) { emoji ->
        val v = field.value
        field.change(TextFieldValue(v.text.replaceRange(v.selection.min, v.selection.max, emoji), TextRange(v.selection.min + emoji.length)))
        focus.requestFocus()
    }
}

@Composable
private fun Small(icon: Icon, label: String, onClick: () -> Unit) {
    Box(Modifier.size(40.dp, 43.dp).semantics { contentDescription = label }.clickable(role = Role.Button, onClick = onClick), contentAlignment = Alignment.Center) { IconView(icon, 24.dp, colors.text) }
}
