package chat.gryt.app

import androidx.core.view.WindowCompat
import androidx.compose.ui.platform.LocalView
import androidx.compose.runtime.SideEffect
import android.app.Activity
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp

data class GrytColors(
    val bg: Color,
    val surface: Color,
    val surfaceRaised: Color,
    val surfaceHover: Color,
    val border: Color,
    val text: Color,
    val muted: Color,
    val accent: Color,
    val onAccent: Color,
    val danger: Color,
    val warning8: Color,
    val success: Color,
    val neutralAlpha3: Color,
    val barFill: Color,
    val capsule: Color,
    val avatarRing: Color,
)

private fun hex(v: Long) = Color(0xFF000000 or v)

val DarkColors = GrytColors(
    bg = hex(0x111318), surface = hex(0x1a1d24), surfaceRaised = hex(0x1e2028), surfaceHover = hex(0x363c4a),
    border = hex(0x2b303d), text = hex(0xe0e0e6), muted = hex(0x888888), accent = hex(0x968ff8), onAccent = hex(0x0c0a20),
    danger = hex(0xf87171), warning8 = hex(0xfbbf24), success = hex(0x4ade80), neutralAlpha3 = Color(188, 210, 255, 26),
    barFill = Color(0, 0, 0, 114), capsule = Color(255, 255, 255, 36), avatarRing = Color(255, 255, 255, 230),
)

val LightColors = GrytColors(
    bg = hex(0xf1f2f7), surface = hex(0xffffff), surfaceRaised = hex(0xf7f8fb), surfaceHover = hex(0xedeff4),
    border = hex(0xdadde6), text = hex(0x1f2129), muted = hex(0x5b5d65), accent = hex(0x968ff8), onAccent = hex(0x0c0a20),
    danger = hex(0xf87171), warning8 = hex(0xfbbf24), success = hex(0x4ade80), neutralAlpha3 = Color(0, 61, 66, 4),
    barFill = Color(255, 255, 255, 148), capsule = Color(0, 0, 0, 20), avatarRing = Color(0, 0, 0, 38),
)

object Radius {
    val md = 12.dp
    val lg = 20.dp
    val xl = 28.dp
    val full = 999.dp
}

fun space(steps: Float) = (steps * 4).dp
fun space(steps: Int) = (steps * 4).dp

val Atkinson = FontFamily(
    Font(R.font.atkinson_regular, FontWeight.W400),
    Font(R.font.atkinson_medium, FontWeight.W500),
    Font(R.font.atkinson_semibold, FontWeight.W600),
    Font(R.font.atkinson_bold, FontWeight.W700),
    Font(R.font.atkinson_extrabold, FontWeight.W800),
    Font(R.font.atkinson_italic, FontWeight.W400, FontStyle.Italic),
    Font(R.font.atkinson_bold_italic, FontWeight.W700, FontStyle.Italic),
)

val UNTRIMMED = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None)

val LocalColors = staticCompositionLocalOf { DarkColors }

class Palette(val dark: Map<String, Color>, val light: Map<String, Color>)

private fun GrytColors.with(t: Map<String, Color>) = copy(
    bg = t["bg"] ?: bg, surface = t["surface"] ?: surface, surfaceRaised = t["surfaceRaised"] ?: surfaceRaised,
    surfaceHover = t["surfaceHover"] ?: surfaceHover, border = t["border"] ?: border, text = t["text"] ?: text, muted = t["muted"] ?: muted,
    accent = t["accent"] ?: accent, onAccent = t["onAccent"] ?: onAccent, danger = t["danger"] ?: danger, warning8 = t["warning"] ?: warning8,
    success = t["success"] ?: success,
)

@Composable
fun GrytTheme(appearance: String, palette: Palette?, content: @Composable () -> Unit) {
    val dark = when (appearance) { "light" -> false; "dark" -> true; else -> isSystemInDarkTheme() }
    val view = LocalView.current
    SideEffect {
        val window = (view.context as? Activity)?.window ?: return@SideEffect
        WindowCompat.getInsetsController(window, view).run { isAppearanceLightStatusBars = !dark; isAppearanceLightNavigationBars = !dark }
    }
    val base = if (dark) DarkColors else LightColors
    CompositionLocalProvider(LocalColors provides (palette?.let { base.with(if (dark) it.dark else it.light) } ?: base), content = content)
}

val colors: GrytColors
    @Composable get() = LocalColors.current

@Composable
fun Txt(
    text: String,
    color: Color,
    size: TextUnit,
    modifier: Modifier = Modifier,
    weight: FontWeight = FontWeight.W400,
    lineHeight: TextUnit = TextUnit.Unspecified,
    align: TextAlign = TextAlign.Unspecified,
    letterSpacing: TextUnit = TextUnit.Unspecified,
    oneLine: Boolean = false,
    maxLines: Int = if (oneLine) 1 else Int.MAX_VALUE,
) = Txt(AnnotatedString(text), color, size, modifier, weight, lineHeight, align, letterSpacing, oneLine, maxLines)

@Composable
fun Txt(
    text: AnnotatedString,
    color: Color,
    size: TextUnit,
    modifier: Modifier = Modifier,
    weight: FontWeight = FontWeight.W400,
    lineHeight: TextUnit = TextUnit.Unspecified,
    align: TextAlign = TextAlign.Unspecified,
    letterSpacing: TextUnit = TextUnit.Unspecified,
    oneLine: Boolean = false,
    maxLines: Int = if (oneLine) 1 else Int.MAX_VALUE,
) {
    BasicText(
        text,
        modifier,
        style = TextStyle(color = color, fontSize = size, fontWeight = weight, fontFamily = Atkinson, lineHeight = lineHeight, textAlign = align, letterSpacing = letterSpacing, lineHeightStyle = UNTRIMMED),
        maxLines = maxLines,
        overflow = if (maxLines < Int.MAX_VALUE) TextOverflow.Ellipsis else TextOverflow.Clip,
    )
}
