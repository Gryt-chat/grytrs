package chat.gryt.app

import androidx.activity.compose.BackHandler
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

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
        connection.open(channel.id)
    }
    BackHandler(!beside) { shell.channelId = null }
    val block = if (beside) Modifier else Modifier.clickable(remember { MutableInteractionSource() }, null) {}
    Column(Modifier.fillMaxSize().background(c.bg).then(block)) {
        ChannelHeader(shell, connection, channel, beside)
        Box(Modifier.weight(1f).fillMaxWidth()) {
            val messages = connection.messages[channel.id]
            when {
                messages == null -> {}
                messages.isEmpty() -> Txt("No messages yet. Say something.", c.muted, 15.sp, Modifier.align(Alignment.Center).padding(space(8)), lineHeight = 21.sp, align = TextAlign.Center)
                else -> MessageList(shell, connection, messages, connection.pins[channel.id].orEmpty().map { it.id }.toSet())
            }
        }
        Composer(shell, connection, channel, beside)
    }
}

@Composable
private fun ChannelHeader(shell: Shell, connection: ServerConnection, channel: Channel, beside: Boolean) {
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
                IconView(Icon.HashBold, 16.dp, c.muted)
            }
            Column(Modifier.weight(1f)) {
                Txt(channel.name, c.text, 17.sp, weight = FontWeight.W700, oneLine = true)
                shell.server?.let { Txt(it.name.ifEmpty { it.host }, c.muted, 12.sp, oneLine = true) }
            }
        }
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
private fun MessageList(shell: Shell, connection: ServerConnection, messages: List<ChatMessage>, pinned: Set<String>) {
    val newestFirst = messages.asReversed()
    val list = rememberLazyListState()
    LaunchedEffect(newestFirst.firstOrNull()?.id) { if (list.firstVisibleItemIndex <= 1) list.animateScrollToItem(0) }
    LaunchedEffect(shell.jumpTo) {
        val at = newestFirst.indexOfFirst { it.id == shell.jumpTo }
        if (at >= 0) list.animateScrollToItem(at)
        shell.jumpTo = null
    }
    LazyColumn(Modifier.fillMaxSize(), list, reverseLayout = true, contentPadding = PaddingValues(vertical = space(2))) {
        val places = messagePlaces(messages)
        itemsIndexed(newestFirst, key = { _, m -> m.id }) { i, message ->
            val place = places[messages.lastIndex - i]
            Column {
                place.day?.let { DayDivider(it) }
                MessageRow(message, showHeader = place.header, pinned = message.id in pinned, picture = shell.picture(connection, message.sender), layout = shell.messageLayout, side = shell.ownSide, mine = message.sender == connection.me, cards = { LinkCards(shell, connection, message.links, message.conversation) }) {
                    shell.held = Held(message, it)
                }
            }
        }
    }
}

// A mention of you gets a tint behind it, like the phone app; an unknown channel reads as private.
fun spanned(spans: List<Span>, c: GrytColors) = buildAnnotatedString {
    for (s in spans) when (s.style) {
        "hit" -> withStyle(SpanStyle(color = c.accent, fontWeight = FontWeight.W800, background = c.surfaceHover)) { append(s.text) }
        "token", "channel" -> withStyle(SpanStyle(color = c.accent, fontWeight = FontWeight.W600)) { append(s.text) }
        "private" -> withStyle(SpanStyle(color = c.muted, fontWeight = FontWeight.W600)) { append(s.text) }
        else -> append(s.text)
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
    val avatar = @Composable { if (showHeader) Avatar(40.dp, picture = picture) else Spacer(Modifier.size(40.dp, 0.dp)) }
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
            if (showHeader) {
                Row(horizontalArrangement = Arrangement.spacedBy(space(2)), verticalAlignment = Alignment.Bottom) {
                    // Your own bubbles on the right carry only the time.
                    if (!(bubbles && right)) Txt(
                        if (compact) message.name.uppercase() else message.name,
                        if (bubbles) c.muted else c.text,
                        if (bubbles) 13.sp else if (compact) 12.5.sp else 16.sp,
                        Modifier.weight(1f, fill = false),
                        weight = if (bubbles) FontWeight.W600 else FontWeight.W700,
                        lineHeight = if (bubbles || compact) 17.sp else 21.sp,
                        letterSpacing = if (compact) 0.7.sp else TextUnit.Unspecified,
                        oneLine = true,
                    )
                    messageTime(message.createdAt)?.let { Txt(it, c.muted, if (compact) 11.sp else 13.sp, lineHeight = if (bubbles || compact) 17.sp else 21.sp) }
                }
            }
            val text = message.sealedNote?.let(::AnnotatedString) ?: message.spans?.let { spanned(it, c) } ?: AnnotatedString(message.text)
            val color = if (message.sealedNote == null) c.text else c.muted
            if (bubbles) {
                val shape = RoundedCornerShape(Radius.md + 10.dp)
                Txt(
                    text, color, 16.sp,
                    Modifier.padding(start = if (right) 40.dp else 0.dp, end = if (right) 0.dp else 40.dp)
                        .clip(shape).background(if (mine) c.accent.copy(alpha = 0.2f) else c.surfaceRaised).padding(10.dp),
                    lineHeight = 22.sp,
                )
            } else {
                Txt(text, color, if (compact) 16.5.sp else 16.sp, lineHeight = if (compact) 24.sp else 22.sp, align = if (right) TextAlign.End else TextAlign.Start)
            }
            if (message.links.isNotEmpty()) cards?.invoke()
            if (pinned) Txt("pinned", c.muted, 12.sp)
        }
        if (face && right) avatar()
    }
}

@Composable
private fun Composer(shell: Shell, connection: ServerConnection, channel: Channel, beside: Boolean) {
    val c = colors
    var text by remember(channel.id) { mutableStateOf("") }
    LaunchedEffect(connection.returned[channel.id]) { connection.returned.remove(channel.id)?.let { text = it } }
    val label = "Message #${shortChannelName(channel.name)}"
    val send = {
        val body = text.trim()
        shell.whenTermsAgreed {
            connection.send(channel.id, body)
            text = ""
        }
    }
    val bottom = if (beside) Bar.space() else 0.dp
    Column(
        Modifier.padding(WindowInsets.navigationBars.union(WindowInsets.ime).asPaddingValues())
            .padding(start = space(3), end = space(3), bottom = space(2) + bottom),
    ) {
        Row(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.xl)).background(c.surface).border(1.dp, c.border, RoundedCornerShape(Radius.xl))
                .padding(space(1.5f)),
            verticalAlignment = Alignment.Bottom,
            horizontalArrangement = Arrangement.spacedBy(space(1)),
        ) {
            BasicTextField(
                text,
                { text = it },
                Modifier.weight(1f).heightIn(max = 140.dp).semantics { contentDescription = label },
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
                        .semantics { contentDescription = "Send" }.clickable(role = Role.Button, onClick = send),
                    contentAlignment = Alignment.Center,
                ) { IconView(Icon.ArrowUpBold, 18.dp, c.onAccent) }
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
