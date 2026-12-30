package chat.gryt.app

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.coerceAtMost
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import chat.gryt.core.tr
import kotlinx.coroutines.launch

private const val TALL = 0.94f
val SheetPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 20.dp)

// Pulling down past the top of what's in a sheet moves the sheet itself, and far enough or fast enough lets go of it.
class SheetPull(private val far: Float, private val away: suspend () -> Unit) : NestedScrollConnection {
    var down by mutableFloatStateOf(0f)
        private set

    fun by(dy: Float) { down = (down + dy).coerceAtLeast(0f) }

    suspend fun settle(speed: Float) {
        if (down > far || down > 0f && speed > 1500f) away()
        animate(down, 0f) { at, _ -> down = at }
    }

    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
        if (down <= 0f || available.y >= 0f) return Offset.Zero
        val used = available.y.coerceAtLeast(-down)
        by(used)
        return Offset(0f, used)
    }

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (available.y <= 0f || source != NestedScrollSource.UserInput) return Offset.Zero
        by(available.y)
        return Offset(0f, available.y)
    }

    override suspend fun onPreFling(available: Velocity): Velocity {
        if (down <= 0f) return Velocity.Zero
        settle(available.y)
        return available
    }
}

// Every bottom sheet. As tall as what's in it, or that much of the screen, and then it can be pulled up to nearly all of it.
@Composable
fun BottomSheet(onClose: () -> Unit, height: Float? = null, full: MutableState<Boolean>? = null, content: @Composable ColumnScope.() -> Unit) {
    val scope = rememberCoroutineScope()
    val close by rememberUpdatedState(onClose)
    val away = remember { Animatable(1f) }
    val own = remember { mutableStateOf(false) }
    var tall by full ?: own
    val far = with(LocalDensity.current) { 120.dp.toPx() }
    val leave = suspend {
        away.animateTo(1f, tween(180))
        close()
    }
    val pull = remember { SheetPull(far) { if (tall) tall = false else leave() } }
    val share by animateFloatAsState(if (tall) TALL else height ?: 0f, label = tr("sheet"))
    val shut: () -> Unit = { scope.launch { leave() } }
    LaunchedEffect(Unit) { away.animateTo(0f, tween(220)) }
    BackHandler(onBack = shut)
    BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.BottomCenter) {
        Box(Modifier.fillMaxSize().graphicsLayer { alpha = 1 - away.value }.background(Scrim).semantics { contentDescription = tr("Close") }.clickable(remember { MutableInteractionSource() }, null, onClick = shut))
        val under = WindowInsets.navigationBars.union(WindowInsets.ime).asPaddingValues()
        val most = maxHeight - WindowInsets.statusBars.asPaddingValues().calculateTopPadding() - 8.dp
        val keyboard = WindowInsets.ime.asPaddingValues().calculateBottomPadding()
        Column(
            Modifier.widthIn(max = 640.dp).fillMaxWidth().then(if (height == null) Modifier.heightIn(max = most) else Modifier.height((maxHeight * share + keyboard).coerceAtMost(most)))
                .graphicsLayer { translationY = pull.down + away.value * (size.height - pull.down) }
                .nestedScroll(pull)
                .draggable(rememberDraggableState { dy ->
                    if (height != null && pull.down == 0f && dy < 0f) tall = true
                    pull.by(dy)
                }, Orientation.Vertical, onDragStopped = { pull.settle(it) })
                .clip(RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)).background(colors.surface).clickable(remember { MutableInteractionSource() }, null) {}.padding(under),
        ) {
            Box(Modifier.fillMaxWidth().semantics { contentDescription = tr("Close") }.clickable(role = Role.Button, onClick = shut).padding(vertical = 10.dp), contentAlignment = Alignment.Center) {
                Box(Modifier.size(40.dp, 5.dp).clip(RoundedCornerShape(3.dp)).background(colors.border))
            }
            if (height == null) Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()), content = content) else content()
        }
    }
}

// For a sheet opened from inside a message, which has no room of its own to fill.
@Composable
fun FloatingSheet(onClose: () -> Unit, height: Float? = null, content: @Composable ColumnScope.() -> Unit) =
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) { BottomSheet(onClose, height, content = content) }
