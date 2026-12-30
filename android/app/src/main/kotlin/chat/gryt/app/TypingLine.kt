package chat.gryt.app

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.keyframes
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr

// TS TypingLine: grows in over 160ms, three dots breathing on a 1240ms cycle.
@Composable
fun TypingLine(label: String?) {
    val c = colors
    var last by remember { mutableStateOf(label.orEmpty()) }
    if (label != null) last = label
    AnimatedVisibility(label != null, enter = expandVertically(tween(160)) + fadeIn(tween(160)), exit = shrinkVertically(tween(160)) + fadeOut(tween(160))) {
        Row(
            Modifier.padding(start = space(4), end = space(4), bottom = space(1)).background(c.surface.copy(alpha = 0.94f), CircleShape).padding(horizontal = 10.dp, vertical = 2.dp).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite; contentDescription = last },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(space(2)),
        ) {
            val breath = rememberInfiniteTransition(label = tr("typing"))
            Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                repeat(3) { i ->
                    val a by breath.animateFloat(0.3f, 0.3f, infiniteRepeatable(keyframes { durationMillis = 1240; 0.3f at i * 160; 1f at i * 160 + 380; 0.3f at i * 160 + 760 }), label = tr("dot"))
                    Box(Modifier.size(4.dp).graphicsLayer { alpha = a }.clip(CircleShape).background(c.muted))
                }
            }
            Txt(last, c.muted, 12.5.sp, oneLine = true)
        }
    }
}
