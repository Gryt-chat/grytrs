package chat.gryt.app

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import org.json.JSONArray
import org.json.JSONObject

data class LinkCard(
    val site: String, val title: String?, val subtitle: String?, val description: String?, val failure: String?,
    val image: String?, val imageAlt: String?, val ratio: Float, val blur: String?, val thumbnail: Boolean, val favicon: String?, val logo: JSONArray?,
    val accent: String?, val accentLight: String?, val host: String, val ownImage: Boolean = false, val player: LinkPlayerPlace? = null,
    val ask: LinkAsk? = null, val twitch: TwitchChannel? = null, val invite: InviteLink? = null, val theme: ThemeLink? = null,
)

data class LinkPlayerPlace(val src: String, val width: Int, val height: Int, val srcLight: String? = null, val pageWidth: Int? = null)

data class LinkAsk(val name: String, val host: String, val line: String, val load: String, val always: String)

fun linkCard(j: JSONObject?) = j?.let {
    LinkCard(
        it.optString("site"), it.text("title"), it.text("subtitle"), it.text("description"), it.text("failure"),
        it.text("image"), it.text("image_alt"), it.optDouble("ratio", 16.0 / 9).toFloat(), it.text("blur"), it.optBoolean("thumbnail"), it.text("favicon"), it.optJSONArray("logo"),
        it.text("accent"), it.text("accent_light"), it.optString("host"), it.optBoolean("own_image"),
        it.optJSONObject("player")?.let { p -> LinkPlayerPlace(p.getString("src"), p.optInt("width"), p.optInt("height"), p.text("src_light"), p.optInt("page_width").takeIf { w -> w > 0 }) },
        it.optJSONObject("ask")?.let { a -> LinkAsk(a.getString("name"), a.getString("host"), a.getString("line"), a.getString("load"), a.getString("always")) },
        twitchChannel(it.optJSONObject("twitch")), inviteLink(it.optJSONObject("invite")), themeLink(it.optJSONObject("theme")),
    )
}

private fun hostname(url: String) = Uri.parse(url).host ?: url

// Asked for with their messages, so a card has its size before anybody scrolls to it.
fun Shell.fetchCards(connection: ServerConnection, list: List<ChatMessage>) {
    for (m in list) for (url in m.links) if (!connection.linkCards.containsKey(url) && connection.cardsAsked.add(url)) connection.preview(url, m.conversation, servers.map { it.host }, themeId, false)
}

@Composable
fun LinkCards(shell: Shell, connection: ServerConnection, message: ChatMessage, mine: Boolean) {
    val ask = { url: String, open: Boolean -> connection.preview(url, message.conversation, shell.servers.map { it.host }, shell.themeId, open) }
    Column(Modifier.widthIn(max = 400.dp).padding(top = 4.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for (url in message.links) {
            if (!connection.linkCards.containsKey(url)) {
                LaunchedEffect(url) { ask(url, false) }
                LinkPending(url)
                continue
            }
            val card = connection.linkCards[url] ?: continue
            // Who's live, who's in and which theme is on can change while the card stands here.
            if (card.twitch != null || card.invite != null || card.theme != null) LaunchedEffect(url, shell.servers.size, shell.themeId, shell.yourThemes.size) { ask(url, false) }
            val who = message.name.ifEmpty { connection.member(message.sender)?.name.orEmpty() }
            when {
                card.invite != null -> InviteCard(shell, url, card.invite, mine) { ask(url, true) }
                card.theme != null -> ThemeCard(shell, url, card.theme, mine, who)
                card.ask != null && !mine && url !in shell.loadedLinks && card.ask.host !in shell.trustedPictureHosts -> LinkConsent(shell, url, card, card.ask)
                card.twitch != null -> TwitchCard(shell, url, card.twitch, card.player)
                else -> LinkCardView(shell, url, card)
            }
        }
    }
}

fun openLink(context: Context, url: String) {
    try { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } catch (_: ActivityNotFoundException) {}
}

@Composable
fun LinkCard.colour() = (if (colors.bg.luminance() < 0.5f) accent else accentLight)?.let(::parseHex) ?: colors.accent

@Composable
fun SiteLogo(logo: JSONArray, size: Dp, color: Color) {
    val path = remember(logo) { pathOf(logo) }
    Canvas(Modifier.size(size)) { scale(this.size.width / 24, Offset.Zero) { drawPath(path, color) } }
}

@Composable
fun Modifier.cardFrame(): Modifier {
    val shape = RoundedCornerShape(Radius.md)
    return fillMaxWidth().clip(shape).background(colors.surface).border(1.dp, colors.border, shape)
}

@Composable
fun CardButton(label: String, modifier: Modifier = Modifier, tone: Tone = Tone.Primary, icon: Icon? = null, onClick: () -> Unit) {
    val c = colors
    val ink = when (tone) { Tone.Primary -> c.onAccent; Tone.Neutral -> c.text; Tone.Ghost -> c.muted; Tone.Danger -> c.dangerText }
    val fill = when (tone) { Tone.Primary -> c.accent; Tone.Neutral -> c.surfaceHover; Tone.Ghost, Tone.Danger -> Color.Transparent }
    Row(
        modifier.heightIn(min = 40.dp).clip(RoundedCornerShape(Radius.full)).background(fill).clickable(role = Role.Button, onClick = onClick).padding(horizontal = if (tone == Tone.Ghost) 8.dp else 16.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically,
    ) {
        icon?.let { IconView(it, 16.dp, ink) }
        Txt(label, ink, 14.sp, weight = FontWeight.W600, oneLine = true)
    }
}

// Nothing has loaded from the site yet, and nothing does until one of these is tapped.
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun LinkConsent(shell: Shell, url: String, card: LinkCard, ask: LinkAsk) {
    val c = colors
    Column(Modifier.cardFrame().padding(space(3)), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            if (card.logo != null) SiteLogo(card.logo, 20.dp, card.colour()) else IconView(Icon.PlayFill, 20.dp, c.muted)
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Txt(ask.name, c.text, 14.sp, weight = FontWeight.W600)
                Txt(ask.line, c.muted, 12.5.sp, lineHeight = 17.sp)
            }
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(space(2)), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            CardButton(ask.load, tone = Tone.Neutral) { shell.openedLink = url; shell.loadedLinks[url] = true }
            CardButton(ask.always, tone = Tone.Ghost) { shell.openedLink = url; shell.trustPictureHost(ask.host) }
        }
    }
}

@Composable
private fun LinkCardView(shell: Shell, url: String, card: LinkCard) {
    if (card.player != null) return LinkPlayer(shell, url, card, card.player)
    val c = colors
    val context = LocalContext.current
    val shape = RoundedCornerShape(Radius.md)
    var shown by remember(url) { mutableStateOf(false) }
    // The picture and favicon load from the site itself, which sees who looked.
    val picturesOk = card.ownImage || shown || card.host in shell.trustedPictureHosts
    val accent = card.colour()
    val picture = if (picturesOk) shell.image(card.image, PICTURE) else null
    val favicon = if (picturesOk) shell.image(card.favicon) else null
    Row(
        Modifier.fillMaxWidth().height(IntrinsicSize.Min).clip(shape).background(c.surface).border(1.dp, c.border, shape)
            .clickable(role = Role.Button) { openLink(context, url) }
            .semantics { contentDescription = card.title?.let { "${card.site}: $it" } ?: url },
    ) {
        Column(Modifier.weight(1f)) {
            Row {
                Column(Modifier.weight(1f).padding(space(3)), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
                        if (card.logo != null) SiteLogo(card.logo, 14.dp, accent)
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
                            Txt(tr("Show picture"), c.accentText, 12.5.sp, Modifier.clickable(role = Role.Button) { shown = true }, weight = FontWeight.W600)
                            Txt(trf("Always for {host}", "host" to card.host), c.muted, 12.5.sp, Modifier.clickable(role = Role.Button) { shell.trustPictureHost(card.host) })
                        }
                    }
                    if (card.title == null && card.description == null && card.failure == null) Txt(hostname(url), c.muted, 12.5.sp, oneLine = true)
                }
                if (card.thumbnail && picturesOk && card.image != null) {
                    Revealing(picture, card.blur, card.imageAlt ?: card.title, Modifier.padding(top = space(3), end = space(3), bottom = space(3)).size(72.dp).clip(RoundedCornerShape(8.dp)))
                }
            }
            if (!card.thumbnail && picturesOk && card.image != null) {
                Revealing(picture, card.blur, card.imageAlt ?: card.title, Modifier.fillMaxWidth().aspectRatio(card.ratio).heightIn(max = 200.dp))
            }
        }
    }
}

@Composable
private fun LinkPending(url: String) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Row(
        // As tall as a card with a small picture, which most turn into.
        Modifier.fillMaxWidth().heightIn(min = 96.dp).clip(shape).background(c.surface).border(1.dp, c.border, shape)
            .semantics { contentDescription = trf("Loading preview for {site}", "site" to hostname(url)) },
    ) {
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
        Txt(tr("Link pictures"), c.text, 16.sp, weight = FontWeight.W500)
        Txt(
            if (shell.trustedPictureHosts.isEmpty()) tr("A link's picture loads from its site, which sees who looked, so it waits until you tap Show picture.")
            else tr("These load straight away. The rest wait until you tap Show picture."),
            c.muted, 13.sp, lineHeight = 18.sp,
        )
        for (host in shell.trustedPictureHosts) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
                Txt(host, c.text, 14.sp, Modifier.weight(1f), oneLine = true)
                Txt(tr("Forget"), c.accentText, 14.sp, Modifier.clickable(role = Role.Button) { shell.forgetPictureHost(host) }, weight = FontWeight.W600)
            }
        }
    }
}
