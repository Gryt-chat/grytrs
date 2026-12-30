package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import chat.gryt.core.msg

val MESSAGE_LAYOUTS = listOf(
    Triple("cozy", msg("Cozy"), msg("Avatars, and a run of messages from one person grouped under one name.")),
    Triple("compact", msg("Compact"), msg("No avatars. More room for the words, and more of them on screen.")),
    Triple("bubbles", msg("Bubbles"), msg("Each message in its own bubble.")),
)

val OWN_SIDES = listOf(
    Triple("left", msg("On the left"), msg("With everyone else's.")),
    Triple("right", msg("On the right"), msg("Easier to spot what you said.")),
)

private data class PreviewRow(val color: Color, val width: Dp, val mine: Boolean)

private val PREVIEW_ROWS = listOf(
    PreviewRow(Color(0xFFE58AA8), 44.dp, false),
    PreviewRow(Color(0xFFE8A96B), 32.dp, true),
    PreviewRow(Color(0xFF8CC0EA), 52.dp, false),
)

@Composable
fun MessageStylePreview(layout: String, side: String) {
    val c = colors
    Column(
        Modifier.width(96.dp).clip(RoundedCornerShape(Radius.md)).background(c.surfaceRaised).padding(8.dp).clearAndSetSemantics {},
        verticalArrangement = Arrangement.spacedBy(if (layout == "compact") 7.dp else 8.dp),
    ) {
        for (r in PREVIEW_ROWS) {
            val right = r.mine && side == "right"
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(if (layout == "compact") 3.dp else 4.dp),
                verticalAlignment = if (layout == "cozy") Alignment.Top else Alignment.CenterVertically,
            ) {
                if (right) Spacer(Modifier.weight(1f))
                when (layout) {
                    "compact" -> {
                        Pill(6.dp, c.border, 3.dp)
                        Pill(10.dp, r.color)
                        Pill(r.width - 10.dp, c.muted)
                    }
                    "bubbles" -> {
                        if (!right) Dot(r.color)
                        Pill(r.width, if (r.mine) c.accent else c.border, 10.dp)
                    }
                    else -> {
                        if (right) Lines(r.width, true)
                        Dot(r.color)
                        if (!right) Lines(r.width, false)
                    }
                }
            }
        }
    }
}

@Composable
private fun Pill(width: Dp, color: Color, height: Dp = 4.dp) {
    Spacer(Modifier.size(width, height).clip(RoundedCornerShape(height / 2)).background(color))
}

@Composable
private fun Dot(color: Color) {
    Spacer(Modifier.size(10.dp).clip(CircleShape).background(color))
}

@Composable
private fun Lines(width: Dp, right: Boolean) {
    val c = colors
    Column(horizontalAlignment = if (right) Alignment.End else Alignment.Start, verticalArrangement = Arrangement.spacedBy(3.dp)) {
        Pill(14.dp, c.border)
        Pill(width, c.muted)
    }
}
