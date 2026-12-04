package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.text.BasicText
import androidx.compose.ui.text.TextStyle
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

@Composable
fun ThemeEditorScreen(shell: Shell) {
    val c = colors
    val appearance = when (shell.appearance) {
        "light", "dark" -> shell.appearance
        else -> if (isSystemInDarkTheme()) "dark" else "light"
    }
    LaunchedEffect(appearance) { shell.openThemeEditor(appearance) }
    Column(Modifier.fillMaxSize().background(c.bg)) {
        YouHeader("Edit colours") { shell.youPage = YouPage.Theme }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(4))) {
            shell.themeEditor?.let { editor ->
                Txt("Editing the ${editor.appearance} half of ${editor.name}. A change here saves right away.", c.muted, 15.sp, lineHeight = 21.sp)
                editor.groups.forEach { group ->
                    val shape = RoundedCornerShape(Radius.md)
                    Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
                        Txt(group.title.uppercase(), c.muted, 13.sp, weight = FontWeight.W700, letterSpacing = 0.4.sp)
                        Column(Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape).padding(horizontal = space(3))) {
                            group.rows.forEachIndexed { index, row ->
                                if (index > 0) Box(Modifier.fillMaxWidth().height(1.dp).background(c.border))
                                ColourLine(row) { shell.editingColour = row }
                            }
                        }
                    }
                }
            }
            Spacer(Modifier.height(Bar.space()))
        }
    }
}

@Composable
private fun ColourLine(row: ColourRow, onClick: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).semantics { contentDescription = "${row.label}, colour picker" }.padding(vertical = space(3)),
        horizontalArrangement = Arrangement.spacedBy(space(3)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Swatch(row.value?.let(::parseHex), 28)
        Txt(row.label, c.text, 15.sp, weight = FontWeight.W500, modifier = Modifier.weight(1f))
        BasicText(row.value.orEmpty(), style = TextStyle(color = c.muted, fontSize = 13.sp, fontFamily = FontFamily.Monospace))
    }
}

@Composable
private fun Swatch(color: Color?, size: Int) {
    val shape = RoundedCornerShape(6.dp)
    Box(Modifier.size(size.dp).clip(shape).background(color ?: Color.Transparent).border(1.dp, colors.border, shape))
}

@Composable
fun ColourSheet(shell: Shell, row: ColourRow) {
    val c = colors
    val appearance = shell.themeEditor?.appearance ?: "dark"
    val start = remember(row) { hsvOf(row.value.orEmpty()) ?: floatArrayOf(0f, 0f, 0f) }
    var h by remember(row) { mutableFloatStateOf(start[0]) }
    var s by remember(row) { mutableFloatStateOf(start[1]) }
    var v by remember(row) { mutableFloatStateOf(start[2]) }
    var text by remember(row) { mutableStateOf(hexOf(h, s, v)) }
    fun commit() = shell.editColour(row, hexOf(h, s, v), appearance)
    val card = RoundedCornerShape(26.dp)
    Column(
        Modifier.fillMaxSize().background(Color(5, 6, 10, 158))
            .clickable(remember { MutableInteractionSource() }, null) { shell.editingColour = null }
            .padding(WindowInsets.systemBars.union(WindowInsets.ime).asPaddingValues())
            .padding(start = space(3.5f), end = space(3.5f), top = space(3), bottom = space(3.5f)),
        verticalArrangement = Arrangement.Bottom,
    ) {
        Column(
            Modifier.fillMaxWidth().clip(card).background(c.surface).border(1.dp, c.border, card)
                .clickable(remember { MutableInteractionSource() }, null) {}.padding(space(5)),
            verticalArrangement = Arrangement.spacedBy(space(4)),
        ) {
            Txt(row.label, c.text, 19.sp, weight = FontWeight.W700)
            Box(
                Modifier.fillMaxWidth().height(160.dp).clip(RoundedCornerShape(Radius.md)).semantics { contentDescription = "Saturation and brightness" }
                    .drawBehind {
                        drawRect(Color.hsv(h, 1f, 1f))
                        drawRect(Brush.horizontalGradient(listOf(Color.White, Color.White.copy(alpha = 0f))))
                        drawRect(Brush.verticalGradient(listOf(Color.Transparent, Color.Black)))
                        thumb(Offset(s * size.width, (1 - v) * size.height))
                    }
                    .pointerInput(row) {
                        track({ p ->
                            s = (p.x / size.width).coerceIn(0f, 1f)
                            v = 1 - (p.y / size.height).coerceIn(0f, 1f)
                            text = hexOf(h, s, v)
                        }) { commit() }
                    },
            )
            Box(
                Modifier.fillMaxWidth().height(28.dp).clip(CircleShape).semantics { contentDescription = "Hue" }
                    .drawBehind {
                        drawRect(Brush.horizontalGradient((0..6).map { Color.hsv(it * 60f, 1f, 1f) }))
                        thumb(Offset(h / 360f * size.width, size.height / 2))
                    }
                    .pointerInput(row) {
                        track({ p ->
                            h = (p.x / size.width).coerceIn(0f, 1f) * 359.9f
                            text = hexOf(h, s, v)
                        }) { commit() }
                    },
            )
            Row(horizontalArrangement = Arrangement.spacedBy(space(3)), verticalAlignment = Alignment.CenterVertically) {
                Swatch(Color.hsv(h, s, v), 36)
                ImportField(text, "#000000", "Hex value") { typed ->
                    text = typed
                    hsvOf(typed)?.takeIf { hexOf(it[0], it[1], it[2]) != hexOf(h, s, v) }?.let {
                        h = it[0]; s = it[1]; v = it[2]
                        commit()
                    }
                }
            }
        }
    }
}

private fun DrawScope.thumb(at: Offset) {
    drawCircle(Color.Black.copy(alpha = 0.3f), 12.dp.toPx(), at, style = Stroke(1.dp.toPx()))
    drawCircle(Color.White, 10.dp.toPx(), at, style = Stroke(3.dp.toPx()))
}

private suspend fun androidx.compose.ui.input.pointer.PointerInputScope.track(move: (Offset) -> Unit, done: () -> Unit) = awaitEachGesture {
    val down = awaitFirstDown()
    move(down.position)
    drag(down.id) { move(it.position); it.consume() }
    done()
}

private fun hsvOf(hex: String): FloatArray? {
    var t = hex.trim().lowercase().removePrefix("#")
    if (t.length == 3) t = t.map { "$it$it" }.joinToString("")
    if (t.length != 6 || t.any { it !in "0123456789abcdef" }) return null
    return FloatArray(3).also { android.graphics.Color.colorToHSV(android.graphics.Color.parseColor("#$t"), it) }
}

private fun hexOf(h: Float, s: Float, v: Float) = "#%06x".format(android.graphics.Color.HSVToColor(floatArrayOf(h, s, v)) and 0xffffff)
