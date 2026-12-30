package chat.gryt.app

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.msg
import chat.gryt.core.tr
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import kotlin.math.roundToInt

@Composable
fun SettingsLabel(text: String, value: String = "") = Row(Modifier.fillMaxWidth()) {
    Txt(text, colors.text, 13.sp, Modifier.weight(1f), weight = FontWeight.W600)
    if (value.isNotEmpty()) Txt(value, colors.muted, 13.sp)
}

@Composable
fun SettingsSegment(options: List<JSONObject>, value: String, pick: (String) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Row(Modifier.fillMaxWidth().clip(shape).background(c.surfaceRaised).padding(4.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        options.forEach { o ->
            val on = o.getString("value") == value
            Box(
                Modifier.weight(1f).heightIn(min = 40.dp).clip(RoundedCornerShape(Radius.md - 4.dp)).background(if (on) c.surfaceHover else Color.Transparent)
                    .selectable(on, role = Role.RadioButton) { pick(o.getString("value")) }.padding(horizontal = 4.dp),
                contentAlignment = Alignment.Center,
            ) { Txt(o.getString("label"), if (on) c.text else c.muted, 14.sp, weight = FontWeight.W600, align = TextAlign.Center, oneLine = true) }
        }
    }
}

@Composable
fun SettingsChips(p: JSONObject, pick: (String) -> Unit) {
    val c = colors
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        p.getJSONArray("options").objects().forEach { o ->
            val on = o.getString("value") == p.getString("value")
            Row(
                Modifier.heightIn(min = 44.dp).clip(CircleShape).background(if (on) c.accent else c.surface).selectable(on, role = Role.RadioButton) { pick(o.getString("value")) }.padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(space(2)), verticalAlignment = Alignment.CenterVertically,
            ) {
                o.text("glyph")?.let { IconView(it, 18.dp, if (on) c.onAccent else c.muted) }
                Txt(o.getString("label"), if (on) c.onAccent else c.muted, 14.sp, weight = FontWeight.W600)
            }
        }
    }
}

@Composable
private fun drawn(shell: Shell, o: JSONObject): ImageBitmap? {
    o.text("picture")?.let { return shell.image(it) }
    val png = o.text("png") ?: return null
    return produceState<ImageBitmap?>(null, png) { value = withContext(Dispatchers.Default) { pngOf(png) } }.value
}

// The names of what's further down, to go straight there.
@Composable
fun SettingsJump(titles: List<String>, go: (String) -> Unit) = Row(Modifier.fillMaxWidth().padding(top = space(3)).horizontalScroll(rememberScrollState()).padding(horizontal = space(4)), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
    titles.forEach {
        Box(Modifier.heightIn(min = 40.dp).clip(CircleShape).background(colors.surface).clickable(role = Role.Button) { go(it) }.padding(horizontal = 16.dp), contentAlignment = Alignment.Center) { Txt(it, colors.muted, 14.sp, weight = FontWeight.W600) }
    }
}

fun tileRows(p: JSONObject) = (p.getJSONArray("options").objects() + listOfNotNull(JSONObject().takeIf { p.text("more") != null })).chunked(p.getInt("columns"))

@Composable
fun SettingsTiles(shell: Shell, connection: ServerConnection, p: JSONObject, pick: (String) -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
    val rows = tileRows(p)
    if (rows.first().any { it.has("emoji") }) SettingsLabel(p.getString("label"))
    rows.forEach { TileRow(shell, connection, p, it, pick) }
}

@Composable
fun TileRow(shell: Shell, connection: ServerConnection, p: JSONObject, row: List<JSONObject>, pick: (String) -> Unit) {
    val c = colors
    val columns = p.getInt("columns")
    val value = p.getString("value")
    val square = RoundedCornerShape(Radius.md)
    var more by remember { mutableStateOf(false) }
    Row(horizontalArrangement = Arrangement.spacedBy(space(2))) {
        row.forEach { o ->
            val add = !o.has("value")
            val on = !add && o.getString("value") == value
            val tap = Modifier.weight(1f).clip(square).selectable(on, role = if (add) Role.Button else Role.RadioButton) {
                if (!add) return@selectable pick(o.getString("value"))
                connection.ask(JSONObject(mapOf("type" to "emoji_picker")))
                more = true
            }.semantics { contentDescription = if (add) tr("More emoji") else o.getString("label") }
            val (glyph, emoji) = o.text("glyph") to o.text("emoji")
            if (add || glyph != null || emoji != null) Box(tap.aspectRatio(1f).background(if (on) c.accent else c.surfaceRaised), contentAlignment = Alignment.Center) {
                if (emoji != null) EmojiGlyph(emoji, 22, connection.emojiPicture(emoji)?.let { shell.image(it) })
                else if (glyph != null) IconView(glyph, 22.dp, if (on) c.onAccent else c.text)
                else IconView(Icon.PlusBold, 18.dp, c.text)
            } else Column(tap.padding(4.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Box(Modifier.fillMaxWidth().aspectRatio(if (columns == 3) 110f / 68 else 1f)) {
                    Box(Modifier.matchParentSize().clip(square).background(c.surfaceRaised)) { drawn(shell, o)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) } }
                    if (on) {
                        Box(Modifier.matchParentSize().border(2.dp, c.accent, square))
                        Box(Modifier.align(Alignment.TopEnd).padding(4.dp).size(22.dp).clip(CircleShape).background(c.accent), contentAlignment = Alignment.Center) { IconView(Icon.CheckBold, 12.dp, c.onAccent) }
                    }
                }
                Txt(o.getString("label"), if (on) c.text else c.muted, 12.sp, oneLine = true)
            }
        }
        repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
    }
    if (more) EmojiPicker(shell, connection, msg("Emoji"), { more = false }) { pick(it) }
}

@Composable
fun SettingsColours(p: JSONObject, pick: (String) -> Unit) {
    val c = colors
    var choosing by remember { mutableStateOf(false) }
    val label = p.getString("label")
    val value = p.getString("value")
    val options = p.getJSONArray("options").objects()
    val own = value.isNotEmpty() && options.none { it.getString("value") == value }
    val dot = @Composable { said: String, fill: Color, on: Boolean, icon: Icon?, act: () -> Unit ->
        Box(
            Modifier.size(44.dp).then(if (on) Modifier.border(2.dp, c.text, CircleShape) else Modifier).padding(3.dp).clip(CircleShape)
                .selectable(on, role = Role.RadioButton, onClick = act).semantics { contentDescription = said }.background(fill),
            contentAlignment = Alignment.Center,
        ) { if (icon != null) IconView(icon, 15.dp, c.text) else if (on) IconView(Icon.CheckBold, 15.dp, Color.Black) }
    }
    val dots = buildList<@Composable () -> Unit> {
        p.text("none")?.let { add { dot(it, c.surfaceHover, value.isEmpty(), Icon.XBold) { pick("") } } }
        options.forEach { o -> add { dot(o.getString("label"), parseHex(o.getString("value")) ?: Color.Transparent, o.getString("value") == value, null) { pick(o.getString("value")) } } }
        add { dot(tr("Any other colour"), if (own) parseHex(value) ?: c.surfaceHover else c.surfaceHover, own, if (own) null else Icon.PlusBold) { choosing = true } }
    }
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (label.isNotEmpty()) SettingsLabel(label)
        dots.chunked(6).forEach { row ->
            Row(Modifier.fillMaxWidth()) {
                row.forEach { Box(Modifier.weight(1f), contentAlignment = Alignment.Center) { it() } }
                repeat(6 - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
    if (choosing) ColourSheet(label.ifEmpty { tr("Colour") }, value.ifEmpty { options.first().getString("value") }, { choosing = false }, pick)
}

@Composable
fun GrytSlider(value: Int, range: IntRange, step: Int, said: String, done: () -> Unit = {}, set: (Int) -> Unit) {
    val c = colors
    val pick by rememberUpdatedState(set)
    val end by rememberUpdatedState(done)
    val span = range.last - range.first
    BoxWithConstraints(
        Modifier.fillMaxWidth().height(48.dp)
            .semantics {
                contentDescription = said
                progressBarRangeInfo = ProgressBarRangeInfo(value.toFloat(), range.first.toFloat()..range.last.toFloat(), span / step - 1)
                setProgress { pick(range.first + ((it - range.first) / step).roundToInt() * step); end(); true }
            }
            .pointerInput(range, step) {
                awaitEachGesture {
                    val at = { x: Float -> pick(range.first + ((x / size.width).coerceIn(0f, 1f) * span / step).roundToInt() * step) }
                    val down = awaitFirstDown()
                    down.consume()
                    at(down.position.x)
                    drag(down.id) { it.consume(); at(it.position.x) }
                    end()
                }
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        val part = (value - range.first) / span.toFloat()
        Box(Modifier.fillMaxWidth().height(6.dp).clip(CircleShape).background(c.surfaceHover))
        Box(Modifier.fillMaxWidth(part).height(6.dp).clip(CircleShape).background(c.accent))
        Box(Modifier.offset(x = (maxWidth - 24.dp) * part).size(24.dp).clip(CircleShape).background(c.accent))
    }
}

// Folded, with how much of it is on, so a long page can be looked over first.
@Composable
fun SettingsGroup(p: JSONObject, row: @Composable (JSONObject) -> Unit) {
    val c = colors
    var open by remember { mutableStateOf(false) }
    val turn by animateFloatAsState(if (open) 90f else 0f, label = tr("fold"))
    Column {
        Row(Modifier.fillMaxWidth().heightIn(min = 44.dp).clickable(role = Role.Button) { open = !open }.semantics { stateDescription = if (open) tr("Open") else tr("Closed") }, verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Txt(p.getString("label"), c.text, 15.sp, weight = FontWeight.W600)
                Txt(p.getString("text"), c.muted, 12.sp)
            }
            IconView(Icon.CaretRightBold, 14.dp, c.muted, Modifier.rotate(turn))
        }
        AnimatedVisibility(open) {
            Column(Modifier.padding(top = space(2)), verticalArrangement = Arrangement.spacedBy(14.dp)) { p.getJSONArray("parts").objects().forEach { key(it.getString("key")) { row(it) } } }
        }
    }
}

@Composable
fun SettingsLink(shell: Shell, p: JSONObject, act: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().heightIn(min = 40.dp).clickable(role = Role.Button, onClick = act),
        horizontalArrangement = Arrangement.spacedBy(space(3)), verticalAlignment = Alignment.CenterVertically,
    ) {
        p.text("emoji")?.let { EmojiGlyph(it, 20, null) }
        if (p.text("picture") != null || p.text("png") != null) Box(Modifier.size(40.dp).clip(RoundedCornerShape(10.dp)).background(c.surfaceRaised)) { drawn(shell, p)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) } }
        Column(Modifier.weight(1f)) {
            Txt(p.getString("label"), c.text, 15.sp, weight = FontWeight.W600, oneLine = true)
            p.text("text")?.let { Txt(it, c.muted, 12.sp) }
        }
        p.text("dot")?.let(::parseHex)?.let { Box(Modifier.size(12.dp).clip(CircleShape).background(it)) }
        IconView(Icon.CaretRightBold, 14.dp, c.muted)
    }
}

@Composable
fun SettingsPreview(shell: Shell, connection: ServerConnection, preview: JSONObject) {
    val c = colors
    val at = connection.channels.indexOfFirst { it.id == preview.text("id") }
    val channel = connection.channels.getOrNull(at)
    when (preview.getString("kind")) {
        // The channel between its neighbours, the way the list has it.
        "channels" -> if (channel != null) AdminCard {
            val from = (at - 1).coerceIn(0, maxOf(0, connection.channels.size - 3))
            connection.channels.drop(from).take(3).forEach {
                Row(horizontalArrangement = Arrangement.spacedBy(space(3)), verticalAlignment = Alignment.CenterVertically) {
                    ChannelGlyph(it, 20.dp, c.muted)
                    Txt(it.name, if (it === channel) c.text else c.muted, 15.sp, weight = if (it === channel) FontWeight.W600 else FontWeight.W400, oneLine = true)
                }
            }
        }
        "server" -> shell.server?.let { server ->
            val shape = RoundedCornerShape(Radius.lg)
            Box(Modifier.fillMaxWidth().height(130.dp).clip(shape).background(c.surface)) {
                ServerBanner(shell, server.look, Modifier.matchParentSize())
                Row(Modifier.align(Alignment.BottomStart).padding(14.dp), horizontalArrangement = Arrangement.spacedBy(space(3)), verticalAlignment = Alignment.CenterVertically) {
                    ServerIcon(shell, server, 48.dp)
                    Txt(server.name.ifEmpty { server.host }, if (server.look?.banner != null) Color.White else cardColor(server.look?.ink) ?: c.text, 20.sp, weight = FontWeight.W700, oneLine = true)
                }
            }
        }
        "card" -> connection.members.firstOrNull { it.id == preview.text("id") }?.let { CardPreview(shell, connection, it, preview.text("text").orEmpty()) }
        "owl" -> Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) { Box(Modifier.size(180.dp).clip(CircleShape)) { drawn(shell, preview)?.let { Image(it, null, Modifier.fillMaxSize()) } } }
        "wide" -> Box(Modifier.fillMaxWidth().aspectRatio(16f / 9).clip(RoundedCornerShape(Radius.lg)).background(c.surfaceRaised)) { drawn(shell, preview)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) } }
        "picture" -> Box(Modifier.size(88.dp).clip(RoundedCornerShape(Radius.lg)).background(c.surfaceRaised)) { drawn(shell, preview)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) } }
        "poster" -> if (channel != null) {
            AskPoster(shell, connection, channel)
            val poster = connection.posters[channel.id]?.takeIf { channel.look.poster != null }
            if (poster != null) PosterView(shell, channel, poster, 0.dp)
            else Box(Modifier.fillMaxWidth().heightIn(min = 60.dp), contentAlignment = Alignment.Center) { Txt(preview.text("text").orEmpty(), c.muted, 14.sp, align = TextAlign.Center) }
        }
    }
}

// Smaller than life, so there's room for what changes it.
@Composable
private fun CardPreview(shell: Shell, connection: ServerConnection, member: Member, turn: String) = Box(
    Modifier.fillMaxWidth().layout { measurable, limits ->
        val card = measurable.measure(limits.copy(minWidth = 0, maxHeight = androidx.compose.ui.unit.Constraints.Infinity))
        layout(limits.maxWidth, (card.height * CARD_SCALE).roundToInt()) {
            card.placeWithLayer((limits.maxWidth - card.width) / 2, 0) { scaleX = CARD_SCALE; scaleY = CARD_SCALE; transformOrigin = TransformOrigin(0.5f, 0f) }
        }
    },
) { MemberCard(shell, member, connection, 330.dp, draft = turn) }

private const val CARD_SCALE = 0.74f
