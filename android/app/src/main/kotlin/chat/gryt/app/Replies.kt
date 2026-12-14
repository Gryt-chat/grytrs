package chat.gryt.app

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
    val author = parent?.let { if (it.sender == "system") "System" else it.name.ifEmpty { it.sender } } ?: "Someone"
    val quote = parent?.quote?.ifEmpty { null } ?: "a message"
    Row(
        Modifier.padding(bottom = 2.dp).then(if (onJump != null) Modifier.clickable(role = Role.Button, onClick = onJump) else Modifier)
            .semantics(mergeDescendants = true) { contentDescription = "Replying to $author: $quote" },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(1.5f)),
    ) {
        IconView(Icon.ArrowBendUpLeftBold, 12.dp, c.muted)
        Txt(author, c.text, 12.5.sp, weight = FontWeight.W600, oneLine = true)
        Txt(quote, c.muted, 12.5.sp, Modifier.weight(1f, fill = false), oneLine = true)
    }
}

@Composable
fun ReplyBar(parent: ChatMessage, onCancel: () -> Unit) {
    val author = if (parent.sender == "system") "System" else parent.name.ifEmpty { parent.sender }
    ComposerContext(Icon.ArrowBendUpLeftBold, "Replying to $author", parent.quote, "Cancel reply", onCancel)
}

@Composable
fun EditBar(message: ChatMessage, onCancel: () -> Unit) = ComposerContext(Icon.PencilSimpleFill, "Editing message", message.quote, "Stop editing", onCancel)

@Composable
private fun ComposerContext(icon: Icon, label: String, quote: String, cancel: String, onCancel: () -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(14.dp)
    Row(
        Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape)
            .padding(start = space(3), end = space(1.5f), top = space(1.5f), bottom = space(1.5f)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        IconView(icon, 15.dp, c.accent)
        Column(Modifier.weight(1f)) {
            Txt(label, c.accent, 13.sp, weight = FontWeight.W600, oneLine = true)
            if (quote.isNotEmpty()) Txt(quote, c.muted, 13.sp, oneLine = true)
        }
        Box(
            Modifier.size(28.dp).clip(CircleShape).clickable(role = Role.Button, onClick = onCancel).semantics { contentDescription = cancel },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.XBold, 15.dp, c.muted) }
    }
}
