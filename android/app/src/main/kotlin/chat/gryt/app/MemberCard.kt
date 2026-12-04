package chat.gryt.app

import android.graphics.BitmapFactory
import android.util.Base64
import android.content.Intent
import android.net.Uri
import android.media.AudioManager
import android.widget.VideoView
import androidx.activity.compose.BackHandler
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import kotlinx.coroutines.delay
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sin

private val STATUS = mapOf("in_voice" to "In Voice", "online" to "Online", "afk" to "AFK", "offline" to "Offline")

data class CardFill(val from: String, val to: String, val angle: Double)

data class MemberCardArt(
    val full: Boolean,
    val card: CardFill?,
    val text: String?,
    val muted: String?,
    val bannerFrom: String?,
    val fade: String,
    val accent: String?,
    val bannerHeight: Float,
    val banner: ImageBitmap?,
    val pattern: ImageBitmap?,
    val cardPattern: ImageBitmap?,
    val bio: String?,
    val pronouns: String?,
    val statusLine: String?,
    val band: String?,
    val bandInk: String?,
    val pip: String?,
    val buttonBg: String?,
    val buttonFg: String?,
    val game: CardGame?,
    val pictureLink: String? = null,
    val bannerLink: String? = null,
    val videoLink: String? = null,
)

data class CardGame(
    val heading: String,
    val name: String,
    val details: String?,
    val state: String?,
    val startedAt: Long?,
    val icon: String?,
    val partySize: Int,
    val partyMax: Int?,
    val partyText: String?,
    val links: List<Triple<String, String, String>>,
)

private fun cardGame(g: JSONObject?) = g?.let {
    val party = it.optJSONObject("party")
    CardGame(
        it.getString("heading"), it.getString("name"), it.text("details"), it.text("state"),
        if (it.isNull("started_at")) null else it.optLong("started_at"), it.text("icon"),
        party?.optInt("size") ?: 0, party?.takeUnless { p -> p.isNull("max") }?.optInt("max"), party?.text("text"),
        it.optJSONArray("links")?.objects()?.map { l -> Triple(l.getString("label"), l.getString("href"), l.getString("host")) }.orEmpty(),
    )
}

data class CardOpen(val host: String, val member: Member, val more: (() -> Unit)? = null)

private fun fill(o: JSONObject?) = o?.let { CardFill(it.getString("from"), it.getString("to"), it.optDouble("angle", 180.0)) }

private fun png(b64: String?) = b64?.let { Base64.decode(it, Base64.DEFAULT) }?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }

fun memberCardArt(e: JSONObject): MemberCardArt {
    val look = e.optJSONObject("look") ?: JSONObject()
    return MemberCardArt(
        look.optBoolean("full"), fill(look.optJSONObject("card")), look.text("text"), look.text("muted"),
        look.optJSONObject("banner")?.text("from"), look.optString("fade"), look.text("accent"),
        e.optDouble("banner_height", 96.0).toFloat(), png(e.text("banner_png")), png(e.text("pattern_png")), png(e.text("card_pattern_png")),
        e.text("bio"), e.text("pronouns"), e.text("status_line"),
        look.optJSONObject("band")?.text("colour"), look.optJSONObject("band")?.text("ink"), look.text("pip"),
        look.optJSONObject("button")?.text("bg"), look.optJSONObject("button")?.text("fg"), cardGame(e.optJSONObject("game")),
        e.text("picture"), e.text("banner"), e.text("banner_video"),
    )
}

// #rrggbb or #rrggbbaa, as core writes them; Android's parser reads the alpha first.
private fun cardColor(hex: String?): Color? {
    val h = hex?.removePrefix("#") ?: return null
    val v = h.toLongOrNull(16)?.takeIf { h.length == 6 || h.length == 8 } ?: return null
    return if (h.length == 6) Color(0xFF000000 or v) else Color(((v and 0xff) shl 24) or (v shr 8))
}

private fun hexOf(c: Color) = String.format("#%06x", c.toArgb() and 0xffffff)

// Linear sRGB mix, as core's blend does: under at 1 - t, top at t.
private fun blend(under: Color, top: Color, t: Float): Color {
    val lin = { v: Float -> if (v <= 0.04045f) v / 12.92f else ((v + 0.055f) / 1.055f).pow(2.4f) }
    val gam = { v: Float -> if (v <= 0.0031308f) v * 12.92f else 1.055f * v.pow(1 / 2.4f) - 0.055f }
    val mix = { x: Float, y: Float -> gam(lin(x) * (1 - t) + lin(y) * t).coerceIn(0f, 1f) }
    return Color(mix(under.red, top.red), mix(under.green, top.green), mix(under.blue, top.blue))
}

private fun Modifier.gradient(f: CardFill) = drawBehind {
    val rad = Math.toRadians(f.angle)
    val (dx, dy) = sin(rad).toFloat() to -cos(rad).toFloat()
    val half = (abs(size.width * dx) + abs(size.height * dy)) / 2
    val mid = Offset(size.width / 2, size.height / 2)
    drawRect(Brush.linearGradient(listOf(cardColor(f.from) ?: Color.Transparent, cardColor(f.to) ?: Color.Transparent), mid - Offset(dx, dy) * half, mid + Offset(dx, dy) * half))
}

// Somebody's member card, drawn from the look Rust core works out. Port of mobile src/card/MemberCard.tsx.
@Composable
fun MemberCard(shell: Shell, member: Member, connection: ServerConnection, width: Dp, buttons: List<Pair<String, () -> Unit>> = emptyList()) {
    val c = colors
    val density = LocalDensity.current
    val dark = c.bg.luminance() < 0.5f
    var cardHeight by remember { mutableFloatStateOf(0f) }
    val art = connection.cards[member.id]
    val full = art?.full == true
    val text = cardColor(art?.text) ?: c.text
    val muted = cardColor(art?.muted) ?: c.muted
    val ring = when (member.presence) { "in_voice" -> c.accent; "online" -> c.success; "afk" -> c.warning8; else -> Color.Transparent }
    val statusInk = if (full) text else if (member.presence == "offline") muted else ring
    val heading = art?.accent?.let { cardColor(it) }?.let { blend(text, it, 0.75f) } ?: text
    val bannerHeight = (art?.bannerHeight ?: 96f).dp
    val banner = shell.image(art?.bannerLink ?: member.banner)
    val surface = c.surface
    val game = art?.game?.takeIf { member.presence != "offline" }
    val under = game?.let { cardColor(art.band) } ?: c.surface
    val overInk = game?.let { cardColor(art.bandInk) }
    LaunchedEffect(member.id, dark, width, cardHeight) {
        connection.ask(JSONObject(buildMap {
            put("type", "member_card"); put("member_id", member.id); put("width", width.value.toDouble()); put("scale", density.density.toDouble())
            put("light", !dark); put("surface", hexOf(surface))
            if (cardHeight > 0) put("card_height", cardHeight.toDouble())
        }))
    }
    val shape = RoundedCornerShape(Radius.xl)
    Column(
        Modifier.width(width).clip(shape)
            .then(art?.card?.let { Modifier.gradient(it) } ?: Modifier.background(c.surface))
            .drawBehind { art?.cardPattern?.let { drawImage(it, dstSize = IntSize(size.width.toInt(), size.height.toInt())) } }
            .then(if (full) Modifier else Modifier.border(1.dp, c.border, shape))
            .onSizeChanged { cardHeight = (it.height / density.density).roundToInt().toFloat() },
    ) {
        Box(Modifier.fillMaxWidth().height(bannerHeight), contentAlignment = Alignment.BottomStart) {
            val drawn = art?.banner
            if (drawn != null) Image(drawn, null, Modifier.matchParentSize(), contentScale = ContentScale.FillBounds)
            else if (art == null) Box(Modifier.matchParentSize().background(c.surfaceRaised))
            banner?.let { Image(it, null, Modifier.matchParentSize(), contentScale = ContentScale.Crop) }
            member.bannerVideo?.let { (art?.videoLink ?: it).let { url -> key(url) { BannerVideo(url, Modifier.matchParentSize()) } } }
            val card = art?.card
            if (member.banner != null && full && card != null && art.fade != "none") {
                val under = blend(cardColor(card.from) ?: c.surface, cardColor(card.to) ?: c.surface, if (cardHeight > 0) (bannerHeight.value / cardHeight).coerceAtMost(1f) else 0.4f)
                Box(Modifier.matchParentSize().background(Brush.verticalGradient(if (art.fade == "full") 0f to under.copy(alpha = 0f) else 0.45f to under.copy(alpha = 0f), 1f to under)))
            }
            art?.pattern?.let { Image(it, null, Modifier.matchParentSize(), contentScale = ContentScale.FillBounds) }
            if (!full) Box(Modifier.fillMaxWidth().height(112.dp).background(Brush.verticalGradient(0f to under.copy(alpha = 0f), 0.55f to under.copy(alpha = 0.82f), 1f to under)))
            Row(Modifier.padding(start = 14.dp, end = 14.dp, bottom = 12.dp), verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Box(Modifier.clip(CircleShape).background(ring).padding(3.dp)) {
                    Avatar(54.dp, Modifier.border(2.dp, c.surface, CircleShape), picture = shell.image(art?.pictureLink ?: member.picture))
                }
                Column {
                    Txt(
                        buildAnnotatedString {
                            append(member.name)
                            member.tag?.let { withStyle(SpanStyle(color = muted, fontSize = 13.sp, fontWeight = FontWeight.W600)) { append(" $it") } }
                        },
                        overInk ?: text, 21.sp, weight = FontWeight.W800, maxLines = 2,
                    )
                    Txt(
                        buildAnnotatedString {
                            append(STATUS[member.presence] ?: "Online")
                            member.voiceChannel?.takeIf { member.presence == "in_voice" }?.let { withStyle(SpanStyle(color = muted)) { append(" · $it") } }
                        },
                        overInk ?: statusInk, 12.5.sp,
                    )
                }
            }
        }
        if (game != null) {
            val line = if (!full && art.band != null) cardColor(art.accent)?.let { blend(c.border, it, 0.32f) } else null
            GameBand(shell, game, cardColor(art.pip) ?: text, cardColor(art.buttonBg) ?: c.surfaceRaised, cardColor(art.buttonFg) ?: c.text, heading, text, muted, line)
        } else art?.statusLine?.let {
            Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Txt("Status", heading, 12.sp, weight = FontWeight.W700)
                Txt(it, text, 17.sp, weight = FontWeight.W700)
            }
        }
        Column(Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            art?.pronouns?.let { Txt(it, muted, 13.sp) }
            art?.bio?.let { Txt(it, text, 13.5.sp) }
            if (buttons.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                buttons.forEachIndexed { i, (label, action) ->
                    val b = RoundedCornerShape(Radius.md)
                    Box(
                        Modifier.then(if (i == 0) Modifier.weight(1f) else Modifier).heightIn(min = 40.dp).clip(b)
                            .background(if (full) text.copy(alpha = 0.12f) else c.surfaceRaised)
                            .border(1.dp, if (full) text.copy(alpha = 0.24f) else c.border, b)
                            .clickable(role = Role.Button, onClick = action).padding(horizontal = 16.dp),
                        contentAlignment = Alignment.Center,
                    ) { Txt(label, text, 14.sp, weight = FontWeight.W700) }
                }
            }
        }
    }
}

// A member's card over whatever opened it; a tap outside closes it.
@Composable
fun MemberCardSheet(shell: Shell, open: CardOpen, connection: ServerConnection) {
    val close = { shell.card = null }
    BackHandler(onBack = close)
    val member = connection.members.firstOrNull { it.id == open.member.id } ?: open.member
    val more = open.more?.let { m -> "More" to { close(); m() } }
    val withThem = shell.openDm?.let { t -> connection.conversations.firstOrNull { it.id == t.id && it.kind != "group" } }?.other?.id == member.id
    val buttons = when {
        member.id == connection.me -> emptyList()
        withThem -> listOfNotNull(more)
        else -> listOfNotNull("Message" to { close(); shell.membersOpen = false; connection.startDm(member.id) }, more)
    }
    BoxWithConstraints(Modifier.fillMaxSize().background(Scrim).clickable(remember { MutableInteractionSource() }, null, onClick = close)) {
        val cardWidth = min(maxWidth - 32.dp, 380.dp)
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(vertical = 48.dp).heightIn(min = maxHeight - 96.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
        ) {
            Box(Modifier.clickable(remember { MutableInteractionSource() }, null) {}) {
                MemberCard(shell, member, connection, cardWidth, buttons)
            }
        }
    }
}

private fun elapsed(startedAt: Long?, now: Long): String? {
    val total = (now - (startedAt ?: return null)) / 1000
    if (total < 0) return null
    val (h, m, s) = Triple(total / 3600, total % 3600 / 60, total % 60)
    return if (h > 0) "%d:%02d:%02d".format(h, m, s) else "%d:%02d".format(m, s)
}

// A game's Rich Presence, between the banner and the rest of the card, on the card's own colour.
@Composable
private fun GameBand(shell: Shell, game: CardGame, pip: Color, buttonBg: Color, buttonFg: Color, heading: Color, text: Color, muted: Color, line: Color?) {
    val c = colors
    val context = LocalContext.current
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(game.startedAt) {
        while (game.startedAt != null) { delay(1000); now = System.currentTimeMillis() }
    }
    Column(
        Modifier.fillMaxWidth().drawBehind { line?.let { drawRect(it, Offset(0f, size.height - density), androidx.compose.ui.geometry.Size(size.width, density)) } }
            .padding(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Row(verticalAlignment = Alignment.Bottom) {
            Txt(game.heading, heading, 12.sp, Modifier.weight(1f), weight = FontWeight.W700)
            elapsed(game.startedAt, now)?.let { BasicText(it, style = TextStyle(color = text, fontSize = 22.sp, fontWeight = FontWeight.W600, fontFamily = FontFamily.Monospace)) }
        }
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Txt(game.name, text, 20.sp, weight = FontWeight.W800)
                game.details?.let { Txt(it, text, 12.5.sp) }
                game.state?.let { Txt(it, muted, 12.5.sp) }
            }
            shell.image(game.icon)?.let { Image(it, null, Modifier.size(56.dp).clip(RoundedCornerShape(Radius.md)), contentScale = ContentScale.Crop) }
        }
        game.partyText?.let { words ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                game.partyMax?.takeIf { it <= 16 }?.let { max ->
                    Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                        repeat(max) { i -> Box(Modifier.size(14.dp, 6.dp).clip(RoundedCornerShape(3.dp)).background(if (i < game.partySize) pip else c.border)) }
                    }
                }
                Txt(words, muted, 12.sp)
            }
        }
        game.links.forEach { (label, href, host) ->
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp)).background(buttonBg)
                    .clickable(role = Role.Button) { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(href))) }
                    .padding(horizontal = 10.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically,
            ) {
                Txt(label, buttonFg, 13.sp, Modifier.weight(1f), weight = FontWeight.W700)
                Txt(host, buttonFg.copy(alpha = 0.8f), 13.sp, oneLine = true)
            }
        }
    }
}

// A video banner, muted and looping over the still, as desktop's is. Scaled up so it covers the banner.
@Composable
private fun BannerVideo(url: String, modifier: Modifier) {
    var cover by remember(url) { mutableFloatStateOf(1f) }
    Box(modifier.clipToBounds(), contentAlignment = Alignment.Center) {
        AndroidView(
            { context ->
                VideoView(context).apply {
                    setAudioFocusRequest(AudioManager.AUDIOFOCUS_NONE)
                    setOnErrorListener { _, _, _ -> true }
                    setOnPreparedListener { mp ->
                        mp.isLooping = true
                        mp.setVolume(0f, 0f)
                        if (mp.videoWidth > 0 && mp.videoHeight > 0 && width > 0 && height > 0) {
                            val (sx, sy) = width / mp.videoWidth.toFloat() to height / mp.videoHeight.toFloat()
                            cover = maxOf(sx, sy) / minOf(sx, sy)
                        }
                        start()
                    }
                    setVideoURI(Uri.parse(url))
                }
            },
            Modifier.fillMaxSize().graphicsLayer { scaleX = cover; scaleY = cover },
            onRelease = { it.stopPlayback() },
        )
    }
}
