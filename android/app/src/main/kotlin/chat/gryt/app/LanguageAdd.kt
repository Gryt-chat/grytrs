package chat.gryt.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.Lang
import chat.gryt.core.LanguageOffer
import chat.gryt.core.tr
import chat.gryt.core.trf

private const val GUIDE = "https://github.com/Gryt-chat/languages"

@Composable
fun LanguageAddSheet(shell: Shell) {
    var query by remember { mutableStateOf("") }
    val list = rememberLazyListState()
    LaunchedEffect(Unit) { shell.speak() }
    // A new search starts at the top of its list.
    LaunchedEffect(query) { list.scrollToItem(0) }
    BottomSheet({ shell.addingLanguage = false }, 0.94f) {
        key(shell.languageCame) {
            val c = colors
            val typed = query.trim()
            // The phone's own language first, then by name.
            val found = shell.languageOffers.filter { o -> listOf(o.name, o.english, o.code).any { it.contains(typed, ignoreCase = true) } }
                .sortedWith(compareBy({ it.code != Lang.spoken }, { it.english.lowercase() }))
            Column(Modifier.weight(1f)) {
                Txt(tr("Add a language"), c.text, 21.sp, Modifier.padding(horizontal = 20.dp), weight = FontWeight.W700)
                SearchPill(query, tr("Search languages"), Modifier.padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 12.dp)) { query = it }
                if (found.isEmpty()) Nothing(Modifier.weight(1f)) else {
                    LazyColumn(Modifier.weight(1f).fillMaxWidth(), list, contentPadding = PaddingValues(horizontal = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        val (wanted, ready) = found.partition { it.state == "wanted" }
                        items(ready, { it.code }) { LanguageRow(shell, it) }
                        if (wanted.isNotEmpty()) item {
                            Txt(tr("Needs translators"), c.muted, 13.sp, Modifier.padding(start = 12.dp, end = 12.dp, top = if (ready.isEmpty()) 4.dp else 16.dp, bottom = 4.dp).semantics { heading() }, weight = FontWeight.W600)
                        }
                        items(wanted, { it.code }) { LanguageRow(shell, it) }
                    }
                    Box(Modifier.padding(horizontal = 20.dp).fillMaxWidth().height(1.dp).background(c.border))
                    Row(Modifier.padding(horizontal = 20.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Txt(tr("Yours isn't here?"), c.muted, 14.sp)
                        Help(tr("Help translate Gryt"))
                    }
                }
            }
        }
    }
}

@Composable
private fun Nothing(modifier: Modifier) = Column(modifier.fillMaxWidth(), Arrangement.spacedBy(space(4), Alignment.CenterVertically), Alignment.CenterHorizontally) {
    Image(painterResource(R.drawable.logo), null, Modifier.size(72.dp).clip(CircleShape))
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Txt(tr("Not translated yet"), colors.text, 16.sp, weight = FontWeight.W600)
        Help(tr("Be the one who translates it"))
    }
}

private fun openGuide(context: Context) = context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(GUIDE)))

@Composable
private fun Help(label: String) {
    val context = LocalContext.current
    Box(Modifier.heightIn(min = 48.dp).clickable(role = Role.Button) { openGuide(context) }, contentAlignment = Alignment.Center) {
        BasicText(label, style = TextStyle(color = colors.accentText, fontSize = 14.sp, fontFamily = Atkinson, textDecoration = TextDecoration.Underline))
    }
}

@Composable
private fun LanguageRow(shell: Shell, offer: LanguageOffer) {
    val c = colors
    val used = Lang.code == offer.code
    val getting = offer.state == "getting"
    val here = offer.state == "here"
    val wanted = offer.state == "wanted"
    val context = LocalContext.current
    val percent = trf("{percent}%", "percent" to offer.percent)
    val says = if (here) trf("Use {language}", "language" to offer.name) else if (wanted) trf("Help translate Gryt into {language}", "language" to offer.english) else trf("Download {language}, {size}", "language" to offer.name, "size" to offer.size)
    Row(
        Modifier.fillMaxWidth().heightIn(min = 64.dp).clip(RoundedCornerShape(Radius.md))
            .semantics { contentDescription = says; selected = used; if (getting) stateDescription = percent }
            .clickable(role = Role.Button) { if (wanted) openGuide(context) else shell.pickLanguage(offer.code) }.padding(horizontal = space(3), vertical = space(2)),
        horizontalArrangement = Arrangement.spacedBy(space(3)), verticalAlignment = Alignment.CenterVertically,
    ) {
        Hello(offer.hello.ifEmpty { offer.code }, used || (shell.language == offer.code && getting), wanted)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(offer.name, c.text, 16.sp, weight = FontWeight.W600, oneLine = true)
            when {
                getting -> Box(Modifier.padding(vertical = 6.dp).fillMaxWidth().height(6.dp).clip(CircleShape).background(c.surfaceHover)) {
                    Box(Modifier.fillMaxWidth(maxOf(offer.percent, 3) / 100f).fillMaxHeight().clip(CircleShape).background(c.accent))
                }
                offer.state == "failed" -> Txt(tr("Couldn't download it. Try again."), c.dangerText, 13.sp, maxLines = 2)
                used -> Txt(trf("{language} · In use", "language" to offer.english), c.accentText, 13.sp, maxLines = 2)
                offer.done < 100 -> Txt(trf("{language} · {percent}% translated", "language" to offer.english, "percent" to offer.done), c.muted, 13.sp, maxLines = 2)
                else -> Txt(offer.english, c.muted, 13.sp, maxLines = 2)
            }
        }
        if (here) Box(
            Modifier.size(48.dp).clip(CircleShape).semantics { contentDescription = trf("Delete {language}", "language" to offer.name) }.clickable(role = Role.Button) { shell.removeLanguage(offer.code) },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.TrashFill, 20.dp, c.muted) } else if (!wanted) Txt(if (getting) percent else offer.size, c.muted, 13.sp, oneLine = true)
        when (offer.state) {
            "here" -> IconView(Icon.CheckCircleFill, 24.dp, c.success)
            "getting" -> IconView(Icon.ArrowCircleDownFill, 24.dp, c.accentText)
            "wanted" -> IconView(Icon.ArrowCircleUpRightFill, 24.dp, c.muted)
            "failed" -> IconView(Icon.WarningCircleFill, 24.dp, c.dangerText)
            else -> IconView(Icon.ArrowCircleDownFill, 24.dp, c.muted)
        }
    }
}

// A chat bubble from the language itself. It's yours, and coloured like yours, once you use it.
@Composable
private fun Hello(text: String, mine: Boolean, quiet: Boolean) {
    val c = colors
    val shape = RoundedCornerShape(16.dp, 16.dp, if (mine) 4.dp else 16.dp, if (mine) 16.dp else 4.dp)
    Box(Modifier.width(72.dp).height(36.dp).clip(shape).background(if (mine) c.accent else if (quiet) c.surfaceHover.copy(alpha = 0.5f) else c.surfaceHover).padding(horizontal = 6.dp), contentAlignment = Alignment.Center) {
        Txt(text, if (mine) c.onAccent else if (quiet) c.muted else c.text, 14.sp, weight = FontWeight.W600, oneLine = true)
    }
}
