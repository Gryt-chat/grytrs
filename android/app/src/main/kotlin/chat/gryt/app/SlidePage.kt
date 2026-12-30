package chat.gryt.app

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.EaseOut
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitHorizontalTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.layer.GraphicsLayer
import androidx.compose.ui.graphics.layer.drawLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalGraphicsContext
import androidx.compose.ui.unit.dp
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.abs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

const val SLIDE = 250
private val HOME = spring<Float>(dampingRatio = 0.9f, stiffness = 440f)

// Past the middle, or on its way there when the finger lets go.
fun leaves(at: Float, speed: Float, width: Float) = at + speed * 0.2f > width / 2

// Nothing on top that back should close before the page.
val Shell.bare get() = sheet == null && moderating == null && editingColour == null && !importingTheme && !addingLanguage && !switcherOpen && !addServerOpen

private enum class Going { No, Off, Under }

// Where a page is, 0 in place and 1 off to the right. The layer keeps its last picture.
private class Slide(val id: Any, val layer: GraphicsLayer, at: Float) {
    var x by mutableFloatStateOf(at)
    var going by mutableStateOf(Going.No)
    private var move: Job? = null

    fun put(at: Float) {
        move?.cancel()
        x = at.coerceIn(0f, 1f)
    }

    suspend fun to(end: Float, spec: AnimationSpec<Float>) = animate(x, end, animationSpec = spec) { v, _ -> x = v }

    fun home(scope: CoroutineScope, spec: AnimationSpec<Float>) {
        move?.cancel()
        move = scope.launch { to(0f, spec) }
    }
}

// A page over the one it was opened from. It slides in from the right, follows a drag or the back gesture, and slides off.
@Composable
fun <T : Any> SlidePage(target: T?, id: (T) -> Any, back: () -> Unit, backs: Boolean = true, page: @Composable (T) -> Unit) {
    val graphics = LocalGraphicsContext.current
    val now = target?.let(id)
    // Already open when the app starts or turns, so it's simply there.
    val pages = remember { mutableStateListOf<Slide>().apply { now?.let { add(Slide(it, graphics.createGraphicsLayer(), 0f)) } } }
    val top = pages.lastOrNull { it.going == Going.No }
    if (top?.id != now) {
        top?.going = if (now == null) Going.Off else Going.Under
        now?.let { pages.add(Slide(it, graphics.createGraphicsLayer(), 1f)) }
    }
    for (p in pages) key(p) {
        DisposableEffect(p) { onDispose { graphics.releaseGraphicsLayer(p.layer) } }
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = if (p.x > 0f) 0.2f * (1 - p.x) else 0f }.background(Color.Black))
        if (p.going == Going.No && target != null) Live(p, back, backs) { page(target) }
        else {
            // Only a picture on its way out, so taps reach the page behind it.
            LaunchedEffect(p) {
                if (p.going == Going.Off) p.to(1f, tween(SLIDE, easing = EaseOut)) else delay(SLIDE.toLong())
                pages.remove(p)
            }
            Box(Modifier.fillMaxSize().moved(p).drawBehind { drawLayer(p.layer) })
        }
    }
}

private fun Modifier.moved(p: Slide) = graphicsLayer { translationX = p.x * size.width }.drawBehind {
    val edge = 16.dp.toPx()
    if (p.x > 0f) drawRect(Brush.horizontalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.18f)), -edge, 0f), Offset(-edge, 0f), Size(edge, size.height))
}

@Composable
private fun Live(p: Slide, back: () -> Unit, backs: Boolean, content: @Composable () -> Unit) {
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val leave by rememberUpdatedState(back)
    LaunchedEffect(p) { if (p.x > 0f) p.home(scope, tween(SLIDE, easing = EaseOut)) }
    PredictiveBackHandler(backs) { events ->
        try {
            events.collect { p.put(it.progress) }
            focus.clearFocus()
            leave()
            p.home(scope, HOME)
        } catch (e: CancellationException) {
            p.home(scope, HOME)
            throw e
        }
    }
    Box(Modifier.fillMaxSize().pointerInput(p) {
        awaitEachGesture {
            val down = awaitFirstDown(requireUnconsumed = false)
            // The page's own bubbles, lists and message box see the drag first and take it by consuming it.
            val start = awaitHorizontalTouchSlopOrCancellation(down.id) { change, over ->
                if (over > 0f && change.position.x - down.position.x > abs(change.position.y - down.position.y) * 1.5f) change.consume()
            } ?: return@awaitEachGesture
            focus.clearFocus()
            val speed = VelocityTracker()
            speed.addPointerInputChange(start)
            val ended = horizontalDrag(start.id) {
                speed.addPointerInputChange(it)
                p.put(p.x + it.positionChange().x / size.width)
                it.consume()
            }
            val width = size.width.toFloat()
            if (ended && leaves(p.x * width, speed.calculateVelocity().x, width)) leave()
            // A page that asks before it goes, like one with unsaved words, stays and comes back here.
            p.home(scope, HOME)
        }
    }) {
        Box(Modifier.fillMaxSize().moved(p).drawWithContent {
            p.layer.record { this@drawWithContent.drawContent() }
            drawLayer(p.layer)
        }) { content() }
    }
}

// Keeps a drag that starts here, like one moving the cursor, from sliding the page.
fun Modifier.keepsDrags() = pointerInput(Unit) {
    awaitEachGesture { awaitHorizontalTouchSlopOrCancellation(awaitFirstDown(requireUnconsumed = false).id) { change, _ -> change.consume() } }
}
