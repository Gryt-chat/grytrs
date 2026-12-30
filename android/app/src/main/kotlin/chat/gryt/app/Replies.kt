package chat.gryt.app

import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.union
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.Dp
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.heightIn
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

private const val REPLY_AT = 64f
private const val MAX_PULL = 96f

fun canReplyTo(m: ChatMessage) = m.sender != "system"

// Drag a message right to reply, the quick version of hold, then Reply.
@Composable
fun SwipeToReply(enabled: Boolean, onReply: () -> Unit, content: @Composable () -> Unit) {
    if (!enabled) return content()
    val reply by rememberUpdatedState(onReply)
    val scope = rememberCoroutineScope()
    val dx = remember { Animatable(0f) }
    val (at, max) = with(LocalDensity.current) { REPLY_AT.dp.toPx() to MAX_PULL.dp.toPx() }
    val settle = { scope.launch { dx.animateTo(0f, spring(dampingRatio = 0.6f, stiffness = 220f)) } }
    Box(Modifier.pointerInput(Unit) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            if (down.position.x < 56.dp.toPx()) return@awaitEachGesture
            var distance = 0f
            val start = awaitHorizontalTouchSlopOrCancellation(down.id) { change, over ->
                if (over > 0f) {
                    change.consume()
                    distance = over.coerceAtMost(max)
                }
            } ?: return@awaitEachGesture
            val ended = horizontalDrag(start.id) { change ->
                distance = (distance + change.positionChange().x).coerceIn(0f, max)
                change.consume()
                val next = distance
                scope.launch { dx.snapTo(next) }
            }
            if (ended && distance >= at) reply()
            settle()
        }
    }) {
        val shown = ((dx.value - 12f) / (at - 12f)).coerceIn(0f, 1f)
        Box(Modifier.matchParentSize().padding(start = space(3)), contentAlignment = Alignment.CenterStart) {
            Box(
                Modifier.size(32.dp).graphicsLayer {
                    alpha = shown
                    val scale = 0.8f + 0.2f * ((dx.value - at * 7 / 8) / (at / 8)).coerceIn(0f, 1f)
                    scaleX = scale
                    scaleY = scale
                }.clip(CircleShape).background(colors.surfaceRaised),
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.ArrowBendUpLeftBold, 18.dp, colors.text) }
        }
        Box(Modifier.offset { IntOffset(dx.value.roundToInt(), 0) }) { content() }
    }
}

// What a message answers. One line, always; the parent may not be loaded, and then it says "a message".
@Composable
fun ReplyStub(parent: ChatMessage?, onJump: (() -> Unit)?) {
    val c = colors
    val author = parent?.let { if (it.sender == "system") tr("System") else it.name.ifEmpty { it.sender } } ?: tr("Someone")
    val quote = parent?.quote?.ifEmpty { null } ?: tr("a message")
    Row(
        Modifier.padding(bottom = 2.dp).then(if (onJump != null) Modifier.clickable(role = Role.Button, onClick = onJump) else Modifier)
            .semantics(mergeDescendants = true) { contentDescription = trf("Replying to {author}: {quote}", "author" to author, "quote" to quote) },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(1.5f)),
    ) {
        IconView(Icon.ArrowBendUpLeftBold, 12.dp, c.muted)
        Txt(author, c.text, 12.5.sp, weight = FontWeight.W600, oneLine = true)
        Txt(quote, c.muted, 12.5.sp, Modifier.weight(1f, fill = false), oneLine = true)
    }
}

@Composable
fun ReplyBar(shell: Shell, parent: ChatMessage, mine: Boolean, onCancel: () -> Unit) {
    val author = if (parent.sender == "system") tr("System") else parent.name.ifEmpty { parent.sender }
    ComposerContext(if (mine) tr("Replying to yourself") else trf("Replying to {author}", "author" to author), parent.quote, tr("Cancel reply"), onCancel, shell.image(parent.files.firstOrNull { it.state == "image" }?.url, PICTURE))
}

@Composable
fun EditBar(message: ChatMessage, onCancel: () -> Unit) = ComposerContext(tr("Editing message"), message.quote, tr("Stop editing"), onCancel)

@Composable
private fun ComposerContext(label: String, quote: String, cancel: String, onCancel: () -> Unit, picture: ImageBitmap? = null) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().heightIn(min = 44.dp).padding(start = space(2)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(label, c.text, 14.sp, oneLine = true)
            if (quote.isNotEmpty()) Txt(quote, c.text, 14.sp, oneLine = true)
        }
        picture?.let { Image(it, null, Modifier.size(38.dp).clip(RoundedCornerShape(8.dp)), contentScale = ContentScale.Crop) }
        Box(
            Modifier.size(40.dp).clip(CircleShape).clickable(role = Role.Button, onClick = onCancel).semantics { contentDescription = cancel },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.XBold, 18.dp, c.text) }
    }
}

// Solid from the middle of the box down, so messages show in the curve above it. While replying or editing it covers the line above too.
@Composable
fun Modifier.composerGround(on: Boolean, middle: Dp): Modifier {
    val c = colors
    // A painted theme's surface is the colour at the bottom of its picture.
    val ground = if (LocalDmLook.current?.art == true) c.surface else c.bg
    val density = LocalDensity.current
    val solid = WindowInsets.navigationBars.union(WindowInsets.ime).getBottom(density) + with(density) { middle.toPx() }
    return drawBehind {
        val top = if (on) 0f else size.height - solid
        drawRect(ground, Offset(0f, top), Size(size.width, size.height - top))
        if (on) drawLine(c.border, Offset.Zero, Offset(size.width, 0f), 1.dp.toPx())
    }.padding(top = if (on) space(2) else 0.dp)
}

// What's in the chat, with the message box over its lower end. The content gets the height that's covered.
@Composable
fun OverComposer(modifier: Modifier, box: @Composable () -> Unit, content: @Composable BoxScope.(Dp) -> Unit) {
    val density = LocalDensity.current
    var below by remember { mutableStateOf(0.dp) }
    Box(modifier) {
        content(below)
        Column(Modifier.align(Alignment.BottomCenter).fillMaxWidth().onSizeChanged { below = with(density) { it.height.toDp() } }) { box() }
    }
}
