package chat.gryt.app

import android.util.Base64
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject
import kotlin.math.roundToInt

// How the server's channel is drawn. Glyphs are SVG path data in a 256 box, and type is chat, voice, forum, automated or readme.
data class ChannelLook(
    val type: String = "chat", val glyph: String? = null, val tint: String? = null, val tintLight: String? = null, val locked: Boolean = false,
    val textInVoice: Boolean = false, val badges: List<ChannelBadge> = emptyList(), val poster: String? = null,
)

data class ChannelBadge(val label: String, val glyph: String?)

data class ChannelKind(val id: String, val label: String, val hint: String, val glyph: String)

class ChannelPoster(val layout: String, val label: String, val words: Boolean, val ink: Color, val shade: Float, val art: ImageBitmap?, val picture: String?, val mark: Color?)

data class WebhookCard(
    val title: String?, val url: String?, val color: String?, val author: String?, val authorUrl: String?, val blocks: List<MdBlock>?,
    val fields: List<Pair<String, String>>, val thumbnail: String?, val image: String?, val footer: String?, val timestamp: String?,
)

data class SidebarRow(val id: String, val kind: String, val depth: Int = 0, val parent: String? = null, val label: String? = null, val spacer: Int? = null, val channelId: String? = null, val up: Boolean = false, val down: Boolean = false)

// The list the way it's cut up on screen: runs of channels in one card, with folders, lines and gaps between them.
data class ListBlock(val row: SidebarRow, val channels: List<Channel> = emptyList())

fun listBlocks(channels: List<Channel>, sidebar: List<SidebarRow>, hiding: Boolean = false, closed: (String) -> Boolean): List<ListBlock> {
    val byId = channels.associateBy { it.id }
    val out = mutableListOf<ListBlock>()
    for (row in if (sidebar.isEmpty() && !hiding) channels.map { SidebarRow(it.id, "channel", channelId = it.id) } else sidebar) {
        if (row.depth > 0 && row.parent != null && closed(row.parent)) continue
        if (row.kind != "channel") {
            out += ListBlock(row)
            continue
        }
        val channel = byId[row.channelId] ?: continue
        val last = out.lastOrNull()?.takeIf { it.row.kind == "channel" && it.row.depth == row.depth }
        if (last != null) out[out.lastIndex] = last.copy(channels = last.channels + channel) else out += ListBlock(row, listOf(channel))
    }
    return out
}

fun channelLook(o: JSONObject) = ChannelLook(
    o.optString("type", "chat"), o.text("glyph"), o.text("tint"), o.text("tint_light"), o.optBoolean("locked"), o.optBoolean("text_in_voice"),
    o.optJSONArray("badges")?.objects()?.map { ChannelBadge(it.getString("label"), it.text("glyph")) }.orEmpty(), o.text("poster"),
)

fun sidebarRow(o: JSONObject) = SidebarRow(
    o.getString("id"), o.optString("kind"), o.optInt("depth"), o.text("parent"), o.text("label"), o.optInt("spacer_height", -1).takeIf { it >= 0 }, o.optJSONObject("channel")?.getString("id"),
    o.optBoolean("up"), o.optBoolean("down"),
)

fun channelPoster(o: JSONObject): ChannelPoster {
    val art = o.text("png")?.let { Base64.decode(it, Base64.DEFAULT) }?.let { android.graphics.BitmapFactory.decodeByteArray(it, 0, it.size) }?.asImageBitmap()
    return ChannelPoster(o.optString("layout"), o.optString("label"), o.optBoolean("words", true), o.text("ink")?.let(::parseHex) ?: Color.White, o.optDouble("shade", 0.0).toFloat(), art, o.text("picture"), o.text("mark")?.let(::parseHex))
}

fun webhookCards(o: JSONObject): List<WebhookCard> = o.optJSONArray("cards")?.objects()?.map {
    WebhookCard(
        it.text("title"), it.text("url"), it.text("color"), it.text("author"), it.text("author_url"), if (it.isNull("blocks")) null else blocks(it),
        it.getJSONArray("fields").objects().map { f -> f.optString("name") to f.optString("value") }, it.text("thumbnail"), it.text("image"), it.text("footer"), it.text("timestamp"),
    )
}.orEmpty()

fun ServerConnection.canWrite(channel: Channel, key: String) = may(channel.id, "send_messages") || editing[key] != null

// The channel's own icon in its own colour, or its kind's.
@Composable
fun ChannelGlyph(channel: Channel, size: Dp, color: Color, lock: Boolean = false) {
    val look = channel.look
    val tint = if (colors.bg.luminance() < 0.5f) look.tint else look.tintLight
    IconView(if (lock && look.locked) Icon.LockSimpleFill.path else look.glyph ?: Icon.HashBold.path, size, tint?.let(::parseHex) ?: color)
}

@Composable
fun ChannelBadges(badges: List<ChannelBadge>) {
    val c = colors
    for (badge in badges) Box(Modifier.semantics { contentDescription = badge.label }) {
        if (badge.glyph != null) IconView(badge.glyph, 15.dp, c.muted)
        else Txt(badge.label, c.muted, 9.sp, Modifier.border(1.dp, c.border, RoundedCornerShape(4.dp)).padding(horizontal = 3.dp, vertical = 1.dp), weight = FontWeight.W700)
    }
}

// What stands in the message box's place for somebody who can't post here.
@Composable
fun AgreeFirstLine(shell: Shell, connection: ServerConnection, gate: Pair<String, String>, beside: Boolean) = Row(
    Modifier.fillMaxWidth().background(colors.bg).padding(WindowInsets.navigationBars.asPaddingValues()).padding(space(3)).padding(bottom = if (beside) Bar.space() else 0.dp),
    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3)),
) {
    IconView(Icon.ListChecksFill, 20.dp, colors.accentText)
    Txt("Agree to the rules to write here.", colors.text, 15.sp, Modifier.weight(1f), weight = FontWeight.W600)
    GrytButton("Read the rules", size = ButtonSize.Small) {
        connection.readmePage = gate.second
        shell.channelId = gate.first
    }
}

@Composable
fun ReadOnlyLine(beside: Boolean) = Txt(
    "You can read here, but not post.", colors.muted, 15.sp,
    Modifier.fillMaxWidth().background(colors.bg).padding(WindowInsets.navigationBars.asPaddingValues()).padding(space(3)).padding(bottom = if (beside) Bar.space() else 0.dp).wrapContentWidth(), align = TextAlign.Center,
)

private val POSTER_HEIGHT = 190.dp

@Composable
fun AskPoster(shell: Shell, connection: ServerConnection, channel: Channel) {
    val light = colors.bg.luminance() >= 0.5f
    val width = paneWidth().value.coerceIn(1f, 1200f)
    val scale = LocalDensity.current.density
    LaunchedEffect(connection, channel.id, channel.look.poster, light, width) {
        if (channel.look.poster != null) connection.ask(
            JSONObject().put("type", "channel_poster").put("channel_id", channel.id).put("server", shell.serverName(connection.server.host))
                .put("width", width.toDouble()).put("height", POSTER_HEIGHT.value * 1.3).put("scale", scale.toDouble()).put("light", light),
        )
    }
}

// The poster's fill and pattern, or its own picture. Drawn, since paint() would grow a box to the picture's height.
@Composable
private fun Modifier.posterArt(shell: Shell, poster: ChannelPoster): Modifier {
    val art = if (poster.picture != null) shell.image(poster.picture) else poster.art
    return drawBehind { if (art == null) drawRect(Color.Black) else cover(art, size.width.roundToInt(), size.height.roundToInt()) }
}

// The start of a channel that has a poster: its name and description over the picture.
@Composable
fun PosterView(shell: Shell, channel: Channel, poster: ChannelPoster) {
    val c = colors
    val (centred, quiet) = (poster.layout == "centred") to (poster.layout == "quiet")
    val ink = if (quiet) c.text else poster.ink
    val align = if (centred) TextAlign.Center else TextAlign.Start
    val black = Color.Black.copy(alpha = poster.shade)
    Box(
        Modifier.padding(start = space(4), end = space(4), bottom = space(4)).fillMaxWidth().heightIn(min = if (quiet) 0.dp else POSTER_HEIGHT).clip(RoundedCornerShape(Radius.lg))
            .then(if (quiet) Modifier.background(c.surface) else Modifier.posterArt(shell, poster))
            .then(if (centred && poster.words) Modifier.background(black) else Modifier).semantics(mergeDescendants = true) { heading() },
        contentAlignment = if (centred) Alignment.Center else Alignment.BottomStart,
    ) {
        if (poster.words || quiet) Column(
            // Full strength behind every word, and gone just above them.
            Modifier.fillMaxWidth().then(if (poster.shade > 0 && !centred) Modifier.drawBehind {
                val fade = 44.dp.toPx()
                val top = 8.dp.toPx() - fade
                drawRect(Brush.verticalGradient(listOf(Color.Transparent, black), top, top + fade), androidx.compose.ui.geometry.Offset(0f, top), androidx.compose.ui.geometry.Size(size.width, size.height - top))
            } else Modifier).padding(20.dp),
            horizontalAlignment = if (centred) Alignment.CenterHorizontally else Alignment.Start,
            verticalArrangement = Arrangement.spacedBy(space(2)),
        ) {
            if (quiet) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                ChannelGlyph(channel, 24.dp, poster.mark ?: c.accentText)
                Txt(channel.name, ink, 26.sp, weight = FontWeight.W800, letterSpacing = (-0.6).sp)
            } else {
                Txt(poster.label.uppercase(), ink, 12.sp, weight = FontWeight.W700, letterSpacing = 1.sp, align = align)
                Txt(channel.name, ink, 34.sp, weight = FontWeight.W800, letterSpacing = (-1).sp, lineHeight = 38.sp, align = align)
                if (centred) Box(Modifier.width(40.dp).height(3.dp).clip(CircleShape).background(ink.copy(alpha = 0.6f)))
            }
            channel.description?.trim()?.let { Txt(it, if (quiet) c.muted else ink, 15.sp, lineHeight = 21.sp, align = align) }
        }
    }
}

// The poster behind the header, with a plain plate under the name so it reads on any picture.
@Composable
fun Modifier.posterStrip(shell: Shell, poster: ChannelPoster?): Modifier =
    if (poster == null) this else clip(RoundedCornerShape(16.dp)).posterArt(shell, poster).padding(5.dp)

@Composable
fun Modifier.posterPlate(on: Boolean): Modifier =
    if (on) clip(RoundedCornerShape(11.dp)).background(colors.surfaceRaised.copy(alpha = 0.88f)).padding(horizontal = 8.dp, vertical = 3.dp) else this

@Composable
fun BotTag() {
    val c = colors
    val shape = RoundedCornerShape(4.dp)
    Txt("BOT", c.text, 9.5.sp, Modifier.background(c.text.copy(alpha = 0.16f), shape).border(1.dp, c.text.copy(alpha = 0.32f), shape).padding(horizontal = 4.dp, vertical = 1.5.dp), weight = FontWeight.W700)
}

// The cards a webhook or bot sends with its message.
@Composable
fun WebhookCards(shell: Shell, connection: ServerConnection, message: ChatMessage) = Column(Modifier.padding(top = space(1)).widthIn(max = 512.dp), verticalArrangement = Arrangement.spacedBy(space(2))) {
    for (card in message.cards) WebhookCardView(shell, connection, message, card)
}

@Composable
private fun WebhookCardView(shell: Shell, connection: ServerConnection, message: ChatMessage, card: WebhookCard) {
    val c = colors
    val uri = LocalUriHandler.current
    val shape = RoundedCornerShape(Radius.md)
    val small = RoundedCornerShape(6.dp)
    val open = { url: String -> runCatching { uri.openUri(url) }; Unit }
    val dot = @Composable { Box(Modifier.size(8.dp).clip(CircleShape).background(card.color?.let(::parseHex) ?: c.border)) }
    Column(
        Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape)
            .then(card.url?.let { Modifier.clickable(role = Role.Button, onClickLabel = "Open the link") { open(it) } } ?: Modifier).padding(space(3)),
        verticalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        if (card.author != null || card.title != null || card.thumbnail != null) Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3))) {
            card.thumbnail?.let { Picture(shell, it, Modifier.size(40.dp).clip(small)) }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                card.author?.let { name ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
                        dot()
                        Txt(linkText(name, card.authorUrl != null), c.muted, 12.sp, card.authorUrl?.let { Modifier.clickable { open(it) } } ?: Modifier, oneLine = true)
                    }
                }
                card.title?.let { title ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
                        if (card.author == null) dot()
                        Txt(linkText(title, card.url != null), if (card.url != null) c.accentText else c.text, 15.sp, weight = FontWeight.W600)
                    }
                }
            }
        }
        card.blocks?.let { MessageText(message.copy(text = "", sealedNote = null, blocks = it), 14.sp, 20.sp, links = shell.channelLinks(connection.server.host)) }
        for ((name, value) in card.fields) Row(Modifier.clip(small).background(c.surfaceRaised).padding(horizontal = 8.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Txt(name, c.muted, 12.5.sp)
            Txt(value, c.text, 12.5.sp, Modifier.weight(1f, fill = false))
        }
        card.image?.let { Picture(shell, it, Modifier.fillMaxWidth().aspectRatio(16f / 9).clip(small)) }
        listOfNotNull(card.footer, messageTime(card.timestamp)).joinToString(" · ").takeIf { it.isNotEmpty() }?.let { Txt(it, c.muted, 12.sp, oneLine = true) }
    }
}

private fun linkText(text: String, link: Boolean) = AnnotatedString(text, SpanStyle(textDecoration = if (link) TextDecoration.Underline else null))

@Composable
private fun Picture(shell: Shell, url: String, modifier: Modifier) = Box(modifier.background(colors.surfaceHover)) {
    shell.image(url)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
}
