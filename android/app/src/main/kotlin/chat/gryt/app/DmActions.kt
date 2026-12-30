package chat.gryt.app

import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import chat.gryt.core.trn
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

private val REPLY_AT = 64.dp
val BADGE_DROP = 16.dp

// Drag a bubble towards the middle to reply. It follows the finger as far as it goes; the icon stops where it's shown.
class DmPull(val distance: Animatable<Float, *>, val at: Float, val left: Boolean) {
    val shown get() = (distance.value / at).coerceIn(0f, 1f)
}

@Composable
fun rememberDmPull(left: Boolean): DmPull {
    val at = with(LocalDensity.current) { REPLY_AT.toPx() }
    return remember(left, at) { DmPull(Animatable(0f), at, left) }
}

@Composable
fun Modifier.dmPull(pull: DmPull, onReply: (() -> Unit)?): Modifier {
    if (onReply == null) return this
    val reply by rememberUpdatedState(onReply)
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    return pointerInput(pull) {
        val way = if (pull.left) -1f else 1f
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            var distance = 0f
            val start = awaitHorizontalTouchSlopOrCancellation(down.id) { change, over ->
                if (over * way > 0f) {
                    change.consume()
                    distance = over * way
                }
            } ?: return@awaitEachGesture
            val ended = horizontalDrag(start.id) { change ->
                val next = (distance + change.positionChange().x * way).coerceAtLeast(0f)
                if (distance < pull.at && next >= pull.at) haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                distance = next
                change.consume()
                scope.launch { pull.distance.snapTo(next) }
            }
            if (ended && distance >= pull.at) reply()
            scope.launch { pull.distance.animateTo(0f, spring(dampingRatio = 0.75f, stiffness = 320f)) }
        }
    }
}

fun Modifier.pulled(pull: DmPull) = offset { IntOffset((if (pull.left) -pull.distance.value else pull.distance.value).roundToInt(), 0) }

@Composable
fun BoxScope.DmReplyIcon(pull: DmPull) {
    if (pull.distance.value <= 0f) return
    val away = with(LocalDensity.current) { 40.dp.toPx() } * if (pull.left) 1 else -1
    Box(
        Modifier.align(if (pull.left) Alignment.CenterEnd else Alignment.CenterStart).padding(start = 62.dp, end = 18.dp).size(32.dp).graphicsLayer {
            alpha = pull.shown
            translationX = (1 - pull.shown) * away
            scaleX = if (pull.shown == 1f) 1f else 0.85f
            scaleY = scaleX
        }.clip(CircleShape).background(colors.surfaceRaised),
        contentAlignment = Alignment.Center,
    ) { IconView(Icon.ArrowBendUpLeftBold, 18.dp, colors.text) }
}

private var heldInside: PointerId? = null

// For something with a hold of its own inside a held message, so only the inner one fires.
fun Modifier.ownHold() = pointerInput(Unit) {
    awaitEachGesture {
        heldInside = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial).id
        do { val event = awaitPointerEvent() } while (event.changes.any { it.pressed })
        heldInside = null
    }
}

// Watches before the message's own buttons, so a hold works on a picture and doesn't open it too.
@Composable
fun Modifier.onHold(key: Any, onHold: (Offset) -> Unit): Modifier {
    val hold by rememberUpdatedState(onHold)
    val haptics = LocalHapticFeedback.current
    return pointerInput(key) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            val let = withTimeoutOrNull(350) {
                while (true) {
                    val change = awaitPointerEvent(PointerEventPass.Initial).changes.firstOrNull { it.id == down.id } ?: break
                    if (!change.pressed || (change.position - down.position).getDistance() > viewConfiguration.touchSlop) break
                }
                true
            }
            if (let != null || heldInside == down.id) return@awaitEachGesture
            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            hold(down.position)
            do {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                event.changes.forEach { it.consume() }
            } while (event.changes.any { it.pressed })
        }
    }
}

// Sits on the bubble's lower edge. A tap shows who reacted.
@Composable
fun DmReactions(shell: Shell, connection: ServerConnection, message: ChatMessage, modifier: Modifier) {
    val c = colors
    var open by remember { mutableStateOf(false) }
    val count = message.reactions.sumOf { it.count }
    Row(
        modifier.clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
            .semantics(mergeDescendants = true) { contentDescription = trf("Reactions: {reactions}", "reactions" to message.reactions.joinToString(", ") { it.label }) }
            .clickable(role = Role.Button) { open = true }.widthIn(min = 28.dp).height(24.dp).padding(horizontal = 6.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(3.dp, Alignment.CenterHorizontally),
    ) {
        message.reactions.take(4).forEach { EmojiGlyph(it.src, 14, shell.movingImage(connection.emojiPicture(it.src))) }
        if (count > 1) Txt("$count", c.text, 12.sp, weight = FontWeight.W600)
    }
    if (open && message.reactions.isNotEmpty()) DmReactionSheet(shell, connection, message) { open = false }
}

@Composable
private fun DmReactionSheet(shell: Shell, connection: ServerConnection, message: ChatMessage, onClose: () -> Unit) {
    val c = colors
    val can = connection.may(message.conversation, "add_reactions")
    FloatingSheet(onClose, 0.55f) {
        Txt(tr("Reactions"), c.text, 17.sp, Modifier.align(Alignment.CenterHorizontally).padding(top = 6.dp, bottom = 12.dp).semantics { heading() }, weight = FontWeight.W700)
        Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState())) {
            message.reactions.forEach { r ->
                r.people.forEach { p ->
                    val mine = can && p.id == connection.me
                    Row(
                        Modifier.fillMaxWidth().then(if (mine) Modifier.clickable(role = Role.Button) { connection.react(message, r.src) } else Modifier).semantics(mergeDescendants = true) {}
                            .heightIn(min = 60.dp).padding(horizontal = 16.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Avatar(44.dp, picture = shell.picture(connection, p.id))
                        Column(Modifier.weight(1f)) {
                            Txt(p.nickname.orEmpty(), c.text, 16.sp, weight = FontWeight.W600, oneLine = true)
                            if (mine) Txt(tr("Tap to remove"), c.muted, 13.sp)
                        }
                        EmojiGlyph(r.src, 28, shell.movingImage(connection.emojiPicture(r.src)))
                    }
                }
                val unnamed = r.count - r.people.size
                if (unnamed > 0) Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Txt(if (r.people.isEmpty()) trn(unnamed, "{count} person", "{count} people") else trf("and {count} more", "count" to unnamed), c.muted, 15.sp, Modifier.weight(1f))
                    EmojiGlyph(r.src, 28, shell.movingImage(connection.emojiPicture(r.src)))
                }
            }
        }
    }
}

fun replyLabel(message: ChatMessage, parent: ChatMessage?, me: String?, group: Boolean): String {
    val mine = message.sender == me
    val name = message.name
    return when {
        parent == null -> if (mine) tr("You replied to a message") else if (group) trf("{name} replied to a message", "name" to name) else tr("Replied to a message")
        parent.sender == message.sender -> if (mine) tr("You replied to yourself") else if (group) trf("{name} replied to themself", "name" to name) else tr("Replied to themself")
        parent.sender == me -> if (group) trf("{name} replied to you", "name" to name) else tr("Replied to you")
        !group -> if (mine) tr("You replied") else tr("Replied")
        mine -> trf("You replied to {author}", "author" to parent.name)
        else -> trf("{name} replied to {author}", "name" to name, "author" to parent.name)
    }
}

// What a message answers, faded above it with a line down the side.
@Composable
fun DmQuote(shell: Shell, connection: ServerConnection, message: ChatMessage, parent: ChatMessage?, group: Boolean, right: Boolean, jump: (() -> Unit)?) {
    val c = colors
    val line = @Composable { Box(Modifier.fillMaxHeight().width(4.dp).clip(CircleShape).background(c.text.copy(alpha = 0.3f))) }
    Column(
        Modifier.padding(bottom = 6.dp).then(if (jump != null) Modifier.clickable(remember { MutableInteractionSource() }, null, role = Role.Button, onClick = jump) else Modifier)
            .semantics(mergeDescendants = true) { contentDescription = trf("Replying to {author}: {quote}", "author" to (parent?.name ?: tr("Someone")), "quote" to (parent?.quote?.ifEmpty { null } ?: tr("a message"))) },
        horizontalAlignment = if (right) Alignment.End else Alignment.Start, verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Txt(replyLabel(message, parent, connection.me, group), c.text, 12.5.sp, Modifier.onPill())
        if (parent != null) Row(Modifier.height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            if (!right) line()
            val file = connection.opened(parent.files, shell.sealedDir).firstOrNull()
            Box(Modifier.weight(1f, fill = false)) {
                if (file?.state == "image") {
                    val ratio = if (file.width > 0 && file.height > 0) file.height.toFloat() / file.width else 0.75f
                    Box(Modifier.alpha(0.6f)) { Picture(shell, file, 86.dp to (86 * ratio).coerceIn(48f, 152f).dp) { jump?.invoke() } }
                } else Row(
                    Modifier.clip(RoundedCornerShape(18.dp)).background(c.surfaceRaised.copy(alpha = 0.85f)).padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    if (parent.text.isEmpty() && file != null) {
                        IconView(if (file.voice != null) Icon.MicrophoneFill else if (file.state == "video") Icon.PlayFill else Icon.FileFill, 16.dp, c.muted)
                        Txt(if (file.voice != null) tr("Voice message") else if (file.state == "video") tr("Video") else file.name, c.muted, 15.sp, oneLine = true)
                    } else Txt(parent.text.replace(MENTION, "$1").ifEmpty { tr("Encrypted message") }, c.muted, 15.sp, lineHeight = 20.sp, maxLines = 3)
                }
            }
            if (right) line()
        }
    }
}

private val BAR = 62.dp
val HOLD_ROW = 50.dp
private val HEAD = 40.dp
private val GAP = 12.dp

// Where the emoji row starts so everything fits, and how much a tall message has to shrink.
fun holdSpot(top: Float, height: Float, bar: Float, menu: Float, gap: Float, from: Float, to: Float): Pair<Float, Float> {
    val scale = minOf(1f, maxOf(to - from - bar - menu - gap, 80f) / maxOf(height, 1f))
    return maxOf(from, minOf(top - bar, to - bar - height * scale - gap - menu)) to scale
}

// The held message stays where it was, with emoji over it and what you can do under it, over a blurred chat.
@Composable
fun DmHoldMenu(shell: Shell, connection: ServerConnection, held: Held, bounds: Rect, place: MessagePlace, actions: List<Action>, onClose: () -> Unit) {
    val c = colors
    val m = held.message
    val mine = m.sender == connection.me
    val right = mine && shell.ownSide == "right"
    val react = canReact(connection, m)
    val up = remember { Animatable(0f) }
    val focus = LocalFocusManager.current
    LaunchedEffect(m.id) {
        focus.clearFocus()
        up.animateTo(1f, spring(dampingRatio = 0.78f, stiffness = 430f))
    }
    BackHandler(onBack = onClose)
    BoxWithConstraints(Modifier.fillMaxSize().alpha(up.value.coerceIn(0f, 1f)).background(holdCover()).clickable(remember { MutableInteractionSource() }, null, onClickLabel = tr("Close"), onClick = onClose)) {
        val density = LocalDensity.current
        val (w, h) = with(density) { bounds.width.toDp() to bounds.height.toDp() }
        val bar = if (react) BAR + GAP else 0.dp
        val drop = if (m.reactions.isEmpty()) 0.dp else BADGE_DROP
        val menu = drop + HEAD + HOLD_ROW * actions.size + 8.dp
        val from = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 8.dp
        val to = maxHeight - WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() - 8.dp
        val (top, scale) = holdSpot(with(density) { bounds.top.toDp() }.value, h.value, bar.value, menu.value, GAP.value, from.value, to.value)
        val grow = { y: Float -> Modifier.graphicsLayer {
            scaleX = 0.7f + 0.3f * up.value
            scaleY = scaleX
            transformOrigin = TransformOrigin(if (right) 1f else 0f, y)
        } }
        Column(
            Modifier.offset(y = top.dp).fillMaxWidth().padding(horizontal = 10.dp),
            horizontalAlignment = if (right) Alignment.End else Alignment.Start, verticalArrangement = Arrangement.spacedBy(GAP),
        ) {
            if (react) Row(grow(1f).fillMaxWidth().shadow(12.dp, CircleShape).background(c.surface, CircleShape).height(BAR).padding(horizontal = 14.dp)) {
                connection.quickReactions.forEach { src ->
                    val on = m.reactions.any { it.src == src && it.mine }
                    Box(
                        Modifier.weight(1f).fillMaxHeight().semantics { contentDescription = if (on) trf("Remove {emoji}", "emoji" to src) else trf("React with {emoji}", "emoji" to src) }.clickable(remember { MutableInteractionSource() }, null, role = Role.Button) { onClose(); connection.react(m, src, record = true) },
                        contentAlignment = Alignment.Center,
                    ) {
                        EmojiGlyph(src, 28, shell.movingImage(connection.emojiPicture(src)))
                        if (on) Box(Modifier.align(Alignment.BottomCenter).padding(bottom = 5.dp).size(4.dp).background(c.muted, CircleShape))
                    }
                }
                Box(
                    Modifier.weight(1f).fillMaxHeight().semantics { contentDescription = tr("More emoji") }.clickable(remember { MutableInteractionSource() }, null, role = Role.Button) { onClose(); connection.pickEmoji(m) },
                    contentAlignment = Alignment.Center,
                ) { IconView(Icon.PlusBold, 20.dp, c.muted) }
            }
            Box(Modifier.padding(bottom = drop).size(w * scale, h * scale)) {
                Box(
                    Modifier.wrapContentSize(if (right) Alignment.TopEnd else Alignment.TopStart, unbounded = true).requiredSize(w, h).graphicsLayer {
                        scaleX = scale
                        scaleY = scale
                        transformOrigin = TransformOrigin(if (right) 1f else 0f, 0f)
                    },
                ) { DmBody(shell, connection, m, place, right, mine) }
                Box(Modifier.matchParentSize().clickable(remember { MutableInteractionSource() }, null) {})
            }
            val at = messageInstant(m.createdAt)
            HoldList("${dayLabel(at)} ${messageTime(at.toString())}", 190.dp, actions, grow(0f), onClose)
        }
    }
}

// Before Android 12 there's no blur, so the cover has to hide what's behind by itself.
@Composable
private fun holdCover() = (if (colors.bg.luminance() < 0.5f) Color.Black else colors.bg).copy(alpha = if (Build.VERSION.SDK_INT >= 31) 0.6f else 0.94f)

fun Modifier.behindLift(shell: Shell) = if (shell.heldDm != null || shell.heldServer != null) blur(32.dp) else this

// What you hold lifts out of a blurred screen, with what you can do under it.
@Composable
fun HoldLift(bounds: Rect, actions: List<Action>, onClose: () -> Unit, held: @Composable () -> Unit) {
    val up = remember { Animatable(0f) }
    LaunchedEffect(Unit) { up.animateTo(1f, spring(dampingRatio = 0.78f, stiffness = 430f)) }
    BackHandler(onBack = onClose)
    BoxWithConstraints(Modifier.fillMaxSize().alpha(up.value.coerceIn(0f, 1f)).background(holdCover()).clickable(remember { MutableInteractionSource() }, null, onClickLabel = tr("Close"), onClick = onClose)) {
        val density = LocalDensity.current
        val (x, y) = with(density) { bounds.left.toDp() to bounds.top.toDp() }
        val (w, h) = with(density) { bounds.width.toDp() to bounds.height.toDp() }
        val from = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 8.dp
        val to = maxHeight - WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() - 8.dp
        val (top, _) = holdSpot(y.value, h.value, 0f, (HOLD_ROW * actions.size + 16.dp).value, GAP.value, from.value, to.value)
        Box(Modifier.offset(x, top.dp).size(w, h)) {
            held()
            Box(Modifier.matchParentSize().clickable(remember { MutableInteractionSource() }, null) {})
        }
        HoldList(
            null, 240.dp, actions,
            Modifier.offset(maxOf(x, 14.dp), top.dp + h + GAP).graphicsLayer {
                scaleX = 0.7f + 0.3f * up.value
                scaleY = scaleX
                transformOrigin = TransformOrigin(0f, 0f)
            },
            onClose,
        )
    }
}

@Composable
fun HoldList(title: String?, width: Dp, actions: List<Action>, modifier: Modifier, onClose: () -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(20.dp)
    Column(modifier.width(width).shadow(12.dp, shape).clip(shape).background(c.surface).border(1.dp, c.border, shape).padding(top = if (title == null) 8.dp else 0.dp, bottom = 8.dp)) {
        title?.let { Box(Modifier.height(HEAD).padding(horizontal = 18.dp), contentAlignment = Alignment.CenterStart) { Txt(it, c.muted, 13.sp) } }
        actions.forEach { (label, icon, danger, run) ->
            Row(
                Modifier.fillMaxWidth().height(HOLD_ROW).clickable(role = Role.Button) { onClose(); run() }.padding(horizontal = 18.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                IconView(icon, 21.dp, if (danger) c.dangerText else c.text)
                Txt(label, if (danger) c.dangerText else c.text, 17.sp)
            }
        }
    }
}
