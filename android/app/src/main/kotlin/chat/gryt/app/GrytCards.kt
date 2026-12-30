package chat.gryt.app

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import kotlinx.coroutines.delay
import org.json.JSONObject

data class InviteView(val line: String, val main: String?, val open: Boolean)

data class InviteLink(
    val host: String, val code: String, val name: String, val secure: Boolean?, val loading: Boolean, val gone: String?, val description: String?,
    val members: String?, val expires: String?, val icon: String?, val banner: String?, val colour: String?, val mine: InviteView, val theirs: InviteView,
)

private fun inviteView(j: JSONObject) = InviteView(j.getString("line"), j.text("main"), j.optBoolean("open"))

fun inviteLink(j: JSONObject?) = j?.let {
    InviteLink(
        it.getString("host"), it.optString("code"), it.getString("name"), if (it.isNull("secure")) null else it.optBoolean("secure"), it.optBoolean("loading"), it.text("gone"), it.text("description"),
        it.text("members"), it.text("expires"), it.text("icon"), it.text("banner"), it.text("colour"), inviteView(it.getJSONObject("mine")), inviteView(it.getJSONObject("theirs")),
    )
}

class ThemeShape(val x: Float, val y: Float, val w: Float, val h: Float, val radius: Float, val color: Color)

class ThemeDrawing(val bg: Color, val shapes: List<ThemeShape>)

data class ThemeLink(val name: String, val mine: String, val theirs: String, val anyone: String, val main: String?, val using: Boolean, val saved: String?, val dark: ThemeDrawing?, val light: ThemeDrawing?)

private fun drawing(j: JSONObject?) = j?.let {
    val shapes = it.getJSONArray("shapes")
    ThemeDrawing(parseHex(it.getString("bg")) ?: Color.Black, (0 until shapes.length()).map(shapes::getJSONArray).map { s ->
        val n = { i: Int -> s.getDouble(i).toFloat() }
        ThemeShape(n(0), n(1), n(2), n(3), n(4), (parseHex(s.getString(5)) ?: Color.Gray).copy(alpha = n(6)))
    })
}

fun themeLink(j: JSONObject?) = j?.let {
    ThemeLink(it.getString("name"), it.getString("mine"), it.getString("theirs"), it.getString("anyone"), it.text("main"), it.optBoolean("using"), it.text("saved"), drawing(it.optJSONObject("dark")), drawing(it.optJSONObject("light")))
}

@Composable
fun InviteCard(shell: Shell, url: String, invite: InviteLink, mine: Boolean, open: () -> Unit) {
    val c = colors
    val view = if (mine) invite.mine else invite.theirs
    val faded = invite.gone != null
    Column(Modifier.cardFrame()) {
        Box(Modifier.fillMaxWidth().height(if (invite.banner == null) 64.dp else 120.dp).alpha(if (faded) 0.35f else 1f).background(invite.colour?.let(::parseHex) ?: c.surfaceHover)) {
            shell.image(invite.banner)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
        }
        Column(Modifier.fillMaxWidth().raised(28.dp).padding(start = space(4), end = space(4), bottom = space(4)), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(Modifier.offset(x = (-4).dp).background(c.surface, CircleShape).padding(4.dp)) {
                Box(Modifier.size(64.dp).alpha(if (faded) 0.5f else 1f).clip(CircleShape).background(c.surfaceHover), contentAlignment = Alignment.Center) {
                    val icon = shell.image(invite.icon)
                    if (icon == null) IconView(Icon.PlanetFill, 32.dp, c.muted) else Image(icon, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                }
            }
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Txt(invite.name, c.text, 18.sp, weight = FontWeight.W700, oneLine = true)
                if (invite.gone != null) Txt(invite.gone, c.dangerText, 14.sp) else if (invite.loading) Spinner(c.muted, 16.dp) else Txt(view.line, c.muted, 14.sp)
            }
            invite.description?.let { Txt(it, c.text, 14.sp, lineHeight = 19.sp) }
            if (invite.members != null || invite.expires != null) Row(horizontalArrangement = Arrangement.spacedBy(space(4))) {
                invite.members?.let { Fact(Icon.UsersThreeFill, it) }
                invite.expires?.let { Fact(Icon.ClockFill, it) }
            }
            if (!faded) Row(Modifier.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(space(2))) {
                view.main?.let { CardButton(it, Modifier.weight(1f)) { if (view.open) open() else shell.accept(invite) } }
                CopyLink(url, if (view.main == null) Modifier.weight(1f) else Modifier)
            }
        }
    }
}

@Composable
private fun Fact(icon: Icon, text: String) = Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
    IconView(icon, 14.dp, colors.muted)
    Txt(text, colors.muted, 12.5.sp, oneLine = true)
}

@Composable
fun ThemeCard(shell: Shell, url: String, theme: ThemeLink, mine: Boolean, who: String) {
    val c = colors
    Column(Modifier.cardFrame()) {
        val drawing = if (c.bg.luminance() < 0.5f) theme.dark else theme.light
        if (drawing != null) Canvas(Modifier.fillMaxWidth().aspectRatio(1040f / 620).background(drawing.bg)) {
            scale(size.width / 1040, Offset.Zero) { for (s in drawing.shapes) drawRoundRect(s.color, Offset(s.x, s.y), Size(s.w, s.h), CornerRadius(s.radius)) }
        } else Box(Modifier.fillMaxWidth().height(64.dp).alpha(0.5f).background(c.surfaceHover))
        Column(Modifier.fillMaxWidth().padding(start = space(4), end = space(4), top = 14.dp, bottom = space(4)), verticalArrangement = Arrangement.spacedBy(space(3))) {
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Txt(theme.name, c.text, 18.sp, weight = FontWeight.W700, oneLine = true)
                Txt(if (mine) theme.mine else if (who.isEmpty()) theme.anyone else theme.theirs.replace("{who}", who), c.muted, 14.sp)
            }
            theme.main?.let { main ->
                Row(horizontalArrangement = Arrangement.spacedBy(space(2))) {
                    CardButton(main, Modifier.weight(1f)) {
                        if (theme.using) shell.show(tr("You’re using this theme")) else if (theme.saved != null) shell.pickTheme(theme.saved) else shell.saveTheme(url, theme.name)
                    }
                    CopyLink(url)
                }
            }
        }
    }
}

@Composable
private fun CopyLink(url: String, modifier: Modifier = Modifier) {
    val context = LocalContext.current
    var copied by remember { mutableStateOf(false) }
    if (copied) LaunchedEffect(Unit) {
        delay(1500)
        copied = false
    }
    CardButton(if (copied) tr("Copied") else tr("Copy link"), modifier, Tone.Neutral, Icon.CopyFill) {
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(tr("Link"), url))
        copied = true
    }
}
