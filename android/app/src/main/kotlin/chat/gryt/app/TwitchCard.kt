package chat.gryt.app

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import org.json.JSONObject

data class TwitchChannel(
    val state: String, val name: String, val tag: String?, val title: String?, val text: String?, val meta: String?, val metaPlaying: String?,
    val watching: String?, val avatar: String?, val banner: String?, val thumb: String?, val colour: String?,
)

fun twitchChannel(j: JSONObject?) = j?.let {
    TwitchChannel(
        it.getString("state"), it.getString("name"), it.text("tag"), it.text("title"), it.text("text"), it.text("meta"), it.text("meta_playing"),
        it.text("watching"), it.text("avatar"), it.text("banner"), it.text("thumb"), it.text("colour"),
    )
}

private val SHADE = Color(0xB8111318)
private val LIVE = Color(0xFFEB0400)

@Composable
fun TwitchCard(shell: Shell, url: String, channel: TwitchChannel, player: LinkPlayerPlace?) {
    val context = LocalContext.current
    val id = remember { Any() }
    DisposableEffect(id) { onDispose { if (shell.playingLink === id) shell.playingLink = null } }
    if (channel.state == "loading") return TwitchLoading()
    if (shell.playingLink === id && player != null) return Column(Modifier.cardFrame()) {
        Box(Modifier.fillMaxWidth().aspectRatio(16f / 9)) { SitePlayer(player.src, player.pageWidth) }
        Live(shell, channel, channel.metaPlaying)
    }
    val live = channel.state == "live"
    val said = listOfNotNull("Twitch", channel.name, channel.watching ?: channel.tag, channel.title ?: channel.text, channel.meta).joinToString(", ")
    Column(
        Modifier.cardFrame().clickable(role = Role.Button) {
            if (live && player != null) { shell.voicePlayer.stop(); shell.playingLink = id } else openLink(context, url)
        },
    ) {
        Column(Modifier.clearAndSetSemantics { contentDescription = said }) {
            when (channel.state) {
                "live" -> { Screen(shell, channel); Live(shell, channel, channel.meta) }
                "missing" -> Row(Modifier.padding(space(3)), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                    Avatar(40.dp, picture = shell.image(channel.avatar))
                    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Named(channel)
                        channel.text?.let { Txt(it, colors.muted, 12.sp) }
                    }
                }
                else -> Offline(shell, channel)
            }
        }
    }
}

@Composable
private fun Screen(shell: Shell, channel: TwitchChannel) = Box(Modifier.fillMaxWidth().aspectRatio(16f / 9).background(colors.surfaceHover)) {
    shell.image(channel.thumb)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
    Row(Modifier.padding(space(2)), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Pill("LIVE", LIVE)
        channel.watching?.let { Pill(it, SHADE) }
    }
    Box(Modifier.align(Alignment.Center).size(48.dp).background(SHADE, CircleShape), contentAlignment = Alignment.Center) { IconView(Icon.PlayFill, 22.dp, Color.White) }
}

@Composable
private fun Pill(text: String, fill: Color) = Txt(text, Color.White, 11.5.sp, Modifier.background(fill, RoundedCornerShape(4.dp)).padding(horizontal = 7.dp, vertical = 2.dp), weight = FontWeight.W600)

@Composable
private fun Live(shell: Shell, channel: TwitchChannel, meta: String?) = Row(
    Modifier.fillMaxWidth().padding(start = space(3), end = space(3), top = 10.dp, bottom = space(3)),
    horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically,
) {
    Avatar(40.dp, picture = shell.image(channel.avatar))
    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Name(channel)
        channel.title?.let { Txt(it, colors.text, 13.sp, oneLine = true) }
        meta?.let { Txt(it, colors.muted, 12.sp, oneLine = true) }
    }
}

@Composable
private fun Offline(shell: Shell, channel: TwitchChannel) {
    val c = colors
    val strip = channel.banner != null || channel.colour != null
    if (strip) Box(Modifier.fillMaxWidth().aspectRatio(5f / 2).background(channel.colour?.let(::parseHex) ?: c.surfaceHover)) {
        shell.image(channel.banner)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
    }
    Column(Modifier.fillMaxWidth().then(if (strip) Modifier.raised(22.dp) else Modifier.padding(top = space(3))).padding(start = space(3), end = space(3), bottom = space(3))) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.Bottom) {
            Box(Modifier.background(c.surface, CircleShape).padding(3.dp)) { Avatar(if (strip) 52.dp else 44.dp, picture = shell.image(channel.avatar)) }
            Box(Modifier.padding(bottom = 4.dp)) { Named(channel) }
        }
        channel.text?.let { Txt(it, c.text, 13.sp, Modifier.padding(top = 8.dp), lineHeight = 18.sp, maxLines = 2) }
        channel.meta?.let { Txt(it, c.muted, 12.sp, Modifier.padding(top = 6.dp), oneLine = true) }
    }
}

// Pulled up over what's above it, and the card is that much shorter.
fun Modifier.raised(by: Dp) = layout { measurable, limits ->
    val placed = measurable.measure(limits)
    val up = by.roundToPx()
    layout(placed.width, (placed.height - up).coerceAtLeast(0)) { placed.place(0, -up) }
}

@Composable
private fun Name(channel: TwitchChannel, modifier: Modifier = Modifier) = Txt(channel.name, colors.text, 14.sp, modifier, weight = FontWeight.W600, oneLine = true)

@Composable
private fun Named(channel: TwitchChannel) = Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
    Name(channel, Modifier.weight(1f, fill = false))
    channel.tag?.let { Txt(it, colors.text, 11.5.sp, Modifier.background(colors.surfaceHover, RoundedCornerShape(4.dp)).padding(horizontal = 7.dp, vertical = 1.dp)) }
}

@Composable
private fun TwitchLoading() {
    val c = colors
    val sweep by rememberInfiniteTransition(label = tr("twitch")).animateFloat(-1f, 1f, infiniteRepeatable(tween(1600, easing = LinearEasing)), label = tr("sweep"))
    val bar = @Composable { width: Float, height: Dp -> Box(Modifier.fillMaxWidth(width).height(height).background(c.surfaceHover, RoundedCornerShape(8.dp))) }
    Column(
        Modifier.cardFrame().drawWithContent {
            drawContent()
            val x = size.width * sweep
            drawRect(Brush.horizontalGradient(listOf(Color.Transparent, Color.White.copy(alpha = 0.12f), Color.Transparent), startX = x, endX = x + size.width))
        }.clearAndSetSemantics { contentDescription = tr("Loading preview for twitch.tv") },
    ) {
        Box(Modifier.fillMaxWidth().aspectRatio(5f / 2).background(c.surfaceHover))
        Column(Modifier.fillMaxWidth().raised(22.dp).padding(start = space(3), end = space(3), bottom = space(3)), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(Modifier.padding(bottom = 4.dp), horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.Bottom) {
                Box(Modifier.background(c.surface, CircleShape).padding(3.dp)) { Box(Modifier.size(52.dp).clip(CircleShape).background(c.surfaceHover)) }
                Box(Modifier.padding(bottom = 8.dp)) { bar(0.45f, 14.dp) }
            }
            bar(0.9f, 12.dp)
            bar(0.6f, 12.dp)
        }
    }
}
