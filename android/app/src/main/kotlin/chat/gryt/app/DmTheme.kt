package chat.gryt.app

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import kotlin.math.max
import kotlin.math.roundToInt
import org.json.JSONArray
import org.json.JSONObject

// A conversation's look with every colour worked out by the core; tile and backdrop are keys for dm_art.
data class DmLook(
    val sent: List<Color>, val screen: Boolean, val sentInk: Color, val received: Color, val receivedInk: Color, val background: List<Color>,
    val tile: String?, val backdrop: String?, val art: Boolean, val pill: Color?, val surface: Color, val tokens: Map<String, Color>, val picture: String?, val wash: Float,
)

data class DmTheme(val id: String, val name: String, val light: DmLook, val dark: DmLook)

data class DmThemeSection(val over: String?, val title: String, val note: String?, val themes: List<DmTheme>)

data class DmDraft(val target: DmTarget, val before: DmTheme?, val theme: DmTheme?, val trying: Boolean = false) {
    // Where the sheet was, for coming back to it after a no.
    var list = LazyListState()
    var full = mutableStateOf(false)

    fun with(theme: DmTheme?, trying: Boolean) = copy(theme = theme, trying = trying).also { it.list = list; it.full = full }
}

data class DmArtId(val key: String, val width: Int, val height: Int)

private fun hexes(a: JSONArray) = (0 until a.length()).map { parseHex(a.getString(it)) ?: Color.Gray }

// A gradient needs two colours.
private fun List<Color>.pair() = if (size == 1) this + this else this

private fun dmLook(e: JSONObject) = DmLook(
    hexes(e.getJSONArray("sent")).pair(), e.getBoolean("screen"), parseHex(e.getString("sent_ink")) ?: Color.White, parseHex(e.getString("received")) ?: Color.Gray,
    parseHex(e.getString("received_ink")) ?: Color.White, hexes(e.getJSONArray("background")).pair(), e.text("tile"), e.text("backdrop"), e.getBoolean("art"),
    e.optJSONObject("pill")?.let { p -> parseHex(p.getString("color"))?.copy(alpha = p.getDouble("alpha").toFloat()) },
    parseHex(e.getString("surface")) ?: Color.Gray, e.getJSONObject("tokens").colours(), e.text("picture"), e.getDouble("wash").toFloat(),
)

fun dmTheme(e: JSONObject?): DmTheme? = e?.let { DmTheme(it.getString("id"), it.getString("name"), dmLook(it.getJSONObject("light")), dmLook(it.getJSONObject("dark"))) }

fun dmThemeSections(e: JSONObject) = e.getJSONArray("sections").objects().map { s -> DmThemeSection(s.text("over"), s.getString("title"), s.text("note"), s.getJSONArray("themes").objects().mapNotNull(::dmTheme)) }

val LocalDmLook = compositionLocalOf<DmLook?> { null }

// The app's own colours, for showing what a chat looks like without its theme.
private val LocalUnworn = compositionLocalOf<GrytColors?> { null }
private val LocalChat = compositionLocalOf { mutableStateOf<LayoutCoordinates?>(null) }

@Composable
fun DmTheme.look() = if (colors.bg.luminance() < 0.5f) dark else light

// The open chat in its own colours, or the app theme's when it has none.
@Composable
fun DmThemed(shell: Shell, content: @Composable () -> Unit) {
    val look = (shell.worn ?: shell.appChat)?.look()
    CompositionLocalProvider(LocalColors provides (look?.let { colors.with(it.tokens) } ?: colors), LocalDmLook provides look, LocalUnworn provides colors, content = content)
}

// The bubble shows its slice of one gradient as tall as the chat, so the colours stay put while messages scroll through them.
@Composable
fun Modifier.bubbleFill(look: DmLook, mine: Boolean, shape: Shape): Modifier {
    if (!mine) return background(look.received, shape)
    if (!look.screen) return background(Brush.linearGradient(look.sent), shape)
    val chat = LocalChat.current
    var top by remember { mutableFloatStateOf(0f) }
    var height by remember { mutableFloatStateOf(0f) }
    val window = LocalWindowInfo.current.containerSize.height.toFloat()
    return onGloballyPositioned { me ->
        // Lifted out by the hold menu there's no chat around it, and the chat fills the window.
        if (chat.value == null) {
            top = me.positionInWindow().y
            height = window
        }
        chat.value?.takeIf { it.isAttached }?.let {
            top = it.localPositionOf(me, Offset.Zero).y
            height = it.size.height.toFloat()
        }
    }.drawBehind { drawOutline(shape.createOutline(size, layoutDirection, this), Brush.verticalGradient(look.sent, startY = -top, endY = max(height, size.height) - top)) }
}

// In a themed bubble everything is the bubble's own ink, the one colour known to read on it.
@Composable
fun BubbleInk(look: DmLook?, mine: Boolean, content: @Composable () -> Unit) {
    val ink = look?.let { if (mine) it.sentInk else it.receivedInk } ?: return content()
    val faint = ink.copy(alpha = 0.12f)
    CompositionLocalProvider(LocalColors provides colors.copy(text = ink, muted = ink, accent = ink, accentText = ink, surface = faint, surfaceHover = faint, border = ink.copy(alpha = 0.25f), inked = true), content = content)
}

// Keeps text with no bubble readable on a pattern or a picture.
@Composable
fun Modifier.onPill(always: Boolean = true): Modifier {
    val look = LocalDmLook.current
    val pill = look?.pill?.takeIf { always || look.art } ?: return this
    return background(pill, RoundedCornerShape(Radius.full)).padding(horizontal = 10.dp, vertical = 2.dp)
}

// Fills w by h from the top and crops what sticks out evenly.
fun DrawScope.cover(image: ImageBitmap, w: Int, h: Int, alpha: Float = 1f, top: Int = 0) {
    val s = max(w.toFloat() / image.width, h.toFloat() / image.height)
    val (sw, sh) = (w / s).roundToInt().coerceIn(1, image.width) to (h / s).roundToInt().coerceIn(1, image.height)
    drawImage(image, IntOffset((image.width - sw) / 2, (image.height - sh) / 2), IntSize(sw, sh), IntOffset(0, top), IntSize(w, h), alpha)
}

private fun melt(color: Color, from: Float, to: Float) =
    Brush.verticalGradient(listOf(0f, 0.1f, 0.35f, 0.7f, 1f).map { color.copy(alpha = it) }.let { if (from < to) it else it.asReversed() }, minOf(from, to), maxOf(from, to))

// The chat with its theme behind it, drawn at the window's size from the top so the keyboard coming up doesn't move it.
@Composable
fun DmBackdrop(shell: Shell, modifier: Modifier, content: @Composable () -> Unit) {
    val c = colors
    val look = LocalDmLook.current
    val chat = remember { mutableStateOf<LayoutCoordinates?>(null) }
    val window = LocalWindowInfo.current.containerSize
    val image = if (look == null) null else look.picture?.let(shell::image) ?: look.backdrop?.let { shell.dmArt(it, window.width, window.height) }
    // What the header and the lower half of the message box cover, so a painted theme fits between them.
    val density = LocalDensity.current
    val (top, bottom) = if (look?.art == true) with(density) { WindowInsets.statusBars.getTop(this) + 52.dp.roundToPx() to WindowInsets.navigationBars.getBottom(this) + 29.5.dp.roundToPx() } else 0 to 0
    val fit = window.height - top - bottom
    // The preview stays under the picture while that fades in.
    val preview = look?.tile?.takeIf { it != look.backdrop }?.let { shell.dmArt(it, 300, 300) }
    val shown by key(look?.backdrop) { animateFloatAsState(if (image == null) 0f else 1f, tween(200)) }
    // Cozy and Compact write straight on the picture, so there it stays faint.
    val wash = when { look == null || image == null && preview == null -> 0f; look.art && shell.messageLayout != "bubbles" -> 0.85f; look.picture != null -> look.wash; else -> 0f }
    Box(
        modifier.onGloballyPositioned { chat.value = it }.clipToBounds().drawBehind {
            if (look == null) return@drawBehind
            if (look.background.isNotEmpty()) drawRect(Brush.linearGradient(look.background))
            preview?.let { cover(it, size.width.roundToInt(), fit, top = top) }
            image?.let { cover(it, size.width.roundToInt(), fit, if (preview == null) 1f else shown, top) }
            // Melts into the header above and the solid strip under the message box.
            if (look.art) {
                val (up, down) = 56.dp.toPx() to 96.dp.toPx()
                drawRect(melt(c.bg, top + up, top.toFloat()), Offset(0f, top.toFloat()), Size(size.width, up))
                drawRect(melt(c.surface, top + fit - down, (top + fit).toFloat()), Offset(0f, top + fit - down), Size(size.width, down))
            }
            if (wash > 0f) drawRect(look.surface.copy(alpha = wash))
        },
    ) { CompositionLocalProvider(LocalChat provides chat, content = content) }
}

// A channel or a thread in the app theme's colours, with its picture behind. No other screen shows the picture.
@Composable
fun ChatGround(shell: Shell, modifier: Modifier, content: @Composable () -> Unit) =
    DmThemed(shell) { DmBackdrop(shell, Modifier.fillMaxSize().behindHeld(shell).background(colors.bg).then(modifier), content) }

@Composable
fun DmThemeRow(theme: DmTheme?, onClick: () -> Unit) {
    val c = colors
    val name = theme?.name ?: tr("Default")
    Row(
        Modifier.fillMaxWidth().semantics { contentDescription = trf("Theme, {name}", "name" to name) }.clickable(role = Role.Button, onClick = onClick).padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        IconView(Icon.PaletteFill, 18.dp, c.muted)
        Txt(tr("Theme"), c.text, 15.sp, Modifier.weight(1f))
        Box(Modifier.size(16.dp).background(Brush.verticalGradient(theme?.look()?.sent ?: listOf(c.accent, c.accent)), RoundedCornerShape(Radius.full)))
        Txt(name, c.muted, 14.sp)
    }
}

@Composable
fun DmThemeSheet(shell: Shell) {
    val c = colors
    val picked = shell.dmDraft?.theme
    BottomSheet(shell::closeDmThemes, 0.48f, shell.dmDraft?.full) {
        BackHandler(shell.making != null) { shell.stopMaking() }
        if (shell.making != null) ThemeMaker(shell, Modifier.weight(1f)) else LazyColumn(Modifier.weight(1f).padding(horizontal = 16.dp), shell.dmDraft?.list ?: rememberLazyListState(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            item { Txt(tr("Theme"), c.text, 20.sp, weight = FontWeight.W700) }
            val own = listOfNotNull(null to tr("Default"), picked?.takeIf { it.name == "Custom" }?.let { it to tr("Custom") })
            shell.dmThemes.forEachIndexed { at, section ->
                item {
                    Column(Modifier.padding(top = 6.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        section.over?.let { Txt(it, c.text, 16.sp, Modifier.padding(top = 12.dp), weight = FontWeight.W700) }
                        Txt(section.title, c.muted, 13.sp, weight = FontWeight.W700)
                        section.note?.let { Txt(it, c.muted, 13.sp, lineHeight = 18.sp) }
                    }
                }
                // The first section starts with the chat's own look.
                val tiles = (if (at == 0) own + (null to PICTURES) else emptyList()) + section.themes.map { it to it.name }
                tiles.chunked(3).forEach { row ->
                    item {
                        TileRow {
                            row.forEach { (theme, name) -> if (name == PICTURES) ThemeMakerTile(shell, Modifier.weight(1f)) else Tile(shell, name, theme?.look(), picked?.id == theme?.id, Modifier.weight(1f)) { shell.tryDmTheme(theme) } }
                            repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
                        }
                    }
                }
            }
        }
    }
}

// While a theme is tried on, the chat shrinks to a picture of itself that can't be used.
@Composable
fun ThemeTrial(shell: Shell, chat: @Composable () -> Unit) {
    val on = shell.dmDraft?.trying == true
    val c = LocalUnworn.current ?: colors
    val size by animateFloatAsState(if (on) 0.78f else 1f)
    Box(Modifier.fillMaxSize().background(if (on) c.bg else Color.Transparent)) {
        val card = RoundedCornerShape(40.dp)
        Box(Modifier.fillMaxSize().graphicsLayer { scaleX = size; scaleY = size; clip = size < 1f; shape = card }.then(if (on) Modifier.border(2.dp, c.border, card).clearAndSetSemantics {} else Modifier)) { chat() }
        if (!on) return@Box
        Box(Modifier.fillMaxSize().pointerInput(Unit) { awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } } })
        Column(Modifier.align(Alignment.TopCenter).padding(top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Txt(tr("Theme preview"), c.muted, 13.sp, weight = FontWeight.W600)
            Txt(shell.dmDraft?.theme?.name ?: tr("Default"), c.text, 20.sp, weight = FontWeight.W700)
        }
        Box(Modifier.align(Alignment.BottomCenter)) { DmThemeAsk(shell) }
    }
}

@Composable
private fun DmThemeAsk(shell: Shell) {
    val c = colors
    BackHandler { shell.settleDmTheme(false) }
    Row(
        Modifier.fillMaxWidth().padding(WindowInsets.navigationBars.asPaddingValues()).padding(horizontal = 12.dp).padding(bottom = 8.dp)
            .background(c.surface, RoundedCornerShape(Radius.full)).border(1.dp, c.border, RoundedCornerShape(Radius.full)).padding(start = 20.dp, top = 8.dp, end = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Txt(tr("Use this theme?"), c.text, 16.sp, Modifier.weight(1f), weight = FontWeight.W700)
        GrytButton(tr("No"), Tone.Neutral) { shell.settleDmTheme(false) }
        GrytButton(tr("Yes")) { shell.settleDmTheme(true) }
    }
}

@Composable
fun TileRow(content: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit) = Row(horizontalArrangement = Arrangement.spacedBy(12.dp), content = content)

// A small chat without words: whose bubble, how wide, and whether it starts a new group. The desktop draws the same one.
private val BUBBLES = listOf(
    Triple(false, 0.58f, false), Triple(false, 0.4f, false), Triple(true, 0.62f, true), Triple(true, 0.46f, false), Triple(false, 0.5f, true),
    Triple(true, 0.66f, true), Triple(true, 0.52f, false), Triple(true, 0.36f, false), Triple(false, 0.44f, true),
)

private fun DrawScope.chat(own: List<Color>, theirs: Color, screen: Boolean) {
    var y = size.height * 0.06f
    for ((mine, share, apart) in BUBBLES) {
        y += size.height * if (apart) 0.04f else 0.018f
        val box = Size(size.width * 0.88f * share, size.height * 0.07f)
        val at = Offset(if (mine) size.width * 0.94f - box.width else size.width * 0.06f, y)
        val end = Offset(at.x + box.width, at.y + box.height)
        // One gradient runs down the whole chat, so each bubble shows the part it sits on.
        val fill = if (!mine) SolidColor(theirs) else if (screen) Brush.verticalGradient(own, 0f, size.height) else Brush.linearGradient(own, at, end)
        drawRoundRect(fill, at, box, CornerRadius(box.height / 2))
        y = end.y
    }
}

@Composable
fun Tile(shell: Shell, name: String, look: DmLook?, on: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Column(
        modifier.semantics(mergeDescendants = true) { contentDescription = name; selected = on }.clickable(remember { MutableInteractionSource() }, null, role = Role.Button, onClick = onClick),
        verticalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        val plain = LocalUnworn.current ?: c
        BoxWithConstraints(Modifier.fillMaxWidth().aspectRatio(0.6f).clip(shape).background(plain.bg)) {
            val (w, h) = with(LocalDensity.current) { maxWidth.roundToPx() to maxHeight.roundToPx() }
            val image = look?.picture?.let(shell::image) ?: look?.tile?.let { shell.dmArt(it, w, h) }
            Box(
                Modifier.fillMaxSize().drawBehind {
                    look?.background?.takeIf { it.isNotEmpty() }?.let { drawRect(Brush.linearGradient(it)) }
                    image?.let { cover(it, w, h) }
                    // A picture speaks for itself; a theme that's only colours needs bubbles to show them.
                    if (look?.art != true) chat(look?.sent ?: List(2) { plain.accent.copy(alpha = 0.4f) }, look?.received ?: plain.surfaceRaised, look?.screen == true)
                },
            )
            Box(Modifier.fillMaxWidth().fillMaxHeight().border(if (on) 2.5.dp else 1.dp, if (on) c.text else c.border, shape))
            if (on) Box(Modifier.align(Alignment.TopEnd).padding(6.dp).size(18.dp).background(c.text, RoundedCornerShape(Radius.full)), contentAlignment = Alignment.Center) { IconView(Icon.CheckBold, 11.dp, c.bg) }
        }
        Txt(name, c.text, 12.sp, weight = if (on) FontWeight.W700 else FontWeight.W500, oneLine = true)
    }
}
