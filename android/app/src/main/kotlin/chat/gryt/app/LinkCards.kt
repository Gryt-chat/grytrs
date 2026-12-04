package chat.gryt.app

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.remember
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONArray
import org.json.JSONObject

data class LinkCard(
    val site: String, val title: String?, val subtitle: String?, val description: String?, val failure: String?,
    val image: String?, val imageAlt: String?, val ratio: Float, val thumbnail: Boolean, val favicon: String?, val logo: JSONArray?,
    val accent: String?, val accentLight: String?, val host: String,
)

fun linkCard(j: JSONObject?) = j?.let {
    LinkCard(
        it.optString("site"), it.text("title"), it.text("subtitle"), it.text("description"), it.text("failure"),
        it.text("image"), it.text("image_alt"), it.optDouble("ratio", 16.0 / 9).toFloat(), it.optBoolean("thumbnail"), it.text("favicon"), it.optJSONArray("logo"),
        it.text("accent"), it.text("accent_light"), it.optString("host"),
    )
}

private fun hostname(url: String) = Uri.parse(url).host ?: url

@Composable
fun LinkCards(shell: Shell, connection: ServerConnection, urls: List<String>, conversation: String) {
    Column(Modifier.widthIn(max = 400.dp).padding(top = 4.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for (url in urls) {
            if (!connection.linkCards.containsKey(url)) {
                LaunchedEffect(url) { connection.preview(url, conversation) }
                LinkPending(url)
            } else {
                connection.linkCards[url]?.let { LinkCardView(shell, url, it) }
            }
        }
    }
}

@Composable
private fun LinkCardView(shell: Shell, url: String, card: LinkCard) {
    val c = colors
    val context = LocalContext.current
    val shape = RoundedCornerShape(Radius.md)
    var shown by remember(url) { mutableStateOf(false) }
    // The picture and favicon load from the site itself, which sees who looked.
    val picturesOk = shown || card.host in shell.trustedPictureHosts
    val accent = (if (c.bg.luminance() < 0.5f) card.accent else card.accentLight)?.let(::parseHex) ?: c.accent
    val picture = if (picturesOk) shell.image(card.image) else null
    val favicon = if (picturesOk) shell.image(card.favicon) else null
    Row(
        Modifier.fillMaxWidth().height(IntrinsicSize.Min).clip(shape).background(c.surface).border(1.dp, c.border, shape)
            .clickable(role = Role.Button) { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
            .semantics { contentDescription = card.title?.let { "${card.site}: $it" } ?: url },
    ) {
        Spacer(Modifier.width(4.dp).fillMaxHeight().background(accent))
        Column(Modifier.weight(1f)) {
            Row {
                Column(Modifier.weight(1f).padding(space(3)), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
                        val logo = remember(card.logo) { card.logo?.let(::pathOf) }
                        if (logo != null) Canvas(Modifier.size(14.dp)) { scale(size.width / 24, Offset.Zero) { drawPath(logo, accent) } }
                        else if (favicon != null) Image(favicon, null, Modifier.size(14.dp).clip(RoundedCornerShape(2.dp)))
                        else IconView(Icon.GlobeFill, 14.dp, accent)
                        Txt(card.site, c.muted, 12.sp, oneLine = true)
                    }
                    card.title?.let { Txt(it, c.text, 14.5.sp, weight = FontWeight.W600, lineHeight = 19.sp, maxLines = 2) }
                    card.subtitle?.let { Txt(it, c.muted, 12.5.sp, oneLine = true) }
                    card.description?.let { Txt(it, c.muted, 13.sp, lineHeight = 18.sp, maxLines = 3) }
                    card.failure?.let { Txt(it, c.muted, 12.5.sp) }
                    if (card.image != null && !picturesOk) {
                        Row(Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(space(3))) {
                            Txt("Show picture", c.accent, 12.5.sp, Modifier.clickable(role = Role.Button) { shown = true }, weight = FontWeight.W600)
                            Txt("Always for ${card.host}", c.muted, 12.5.sp, Modifier.clickable(role = Role.Button) { shell.trustPictureHost(card.host) })
                        }
                    }
                    if (card.title == null && card.description == null && card.failure == null) Txt(hostname(url), c.muted, 12.5.sp, oneLine = true)
                }
                if (card.thumbnail && picture != null) {
                    Image(picture, card.imageAlt ?: card.title, Modifier.padding(top = space(3), end = space(3), bottom = space(3)).size(72.dp).clip(RoundedCornerShape(8.dp)), contentScale = ContentScale.Crop)
                }
            }
            if (!card.thumbnail && picture != null) {
                Image(picture, card.imageAlt ?: card.title, Modifier.fillMaxWidth().aspectRatio(card.ratio).heightIn(max = 200.dp), contentScale = ContentScale.Crop)
            }
        }
    }
}

@Composable
private fun LinkPending(url: String) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Row(
        Modifier.fillMaxWidth().height(IntrinsicSize.Min).clip(shape).background(c.surface).border(1.dp, c.border, shape)
            .semantics { contentDescription = "Loading preview for ${hostname(url)}" },
    ) {
        Spacer(Modifier.width(4.dp).fillMaxHeight().background(c.accent))
        Column(Modifier.weight(1f).padding(space(3)), verticalArrangement = Arrangement.spacedBy(space(2))) {
            Txt(hostname(url), c.muted, 12.sp, oneLine = true)
            Box(Modifier.fillMaxWidth(0.7f).height(12.dp).clip(RoundedCornerShape(4.dp)).background(c.surfaceHover))
            Box(Modifier.fillMaxWidth(0.45f).height(10.dp).clip(RoundedCornerShape(4.dp)).background(c.surfaceHover))
        }
    }
}

@Composable
fun LinkPicturesRow(shell: Shell) {
    val c = colors
    Column(Modifier.fillMaxWidth().padding(horizontal = space(4), vertical = 14.dp), verticalArrangement = Arrangement.spacedBy(space(2))) {
        Txt("Link pictures", c.text, 16.sp, weight = FontWeight.W500)
        Txt(
            if (shell.trustedPictureHosts.isEmpty()) "A link's picture loads from its site, which sees who looked, so it waits until you tap Show picture."
            else "These load straight away. The rest wait until you tap Show picture.",
            c.muted, 13.sp, lineHeight = 18.sp,
        )
        for (host in shell.trustedPictureHosts) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
                Txt(host, c.text, 14.sp, Modifier.weight(1f), oneLine = true)
                Txt("Forget", c.accent, 14.sp, Modifier.clickable(role = Role.Button) { shell.forgetPictureHost(host) }, weight = FontWeight.W600)
            }
        }
    }
}
