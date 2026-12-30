package chat.gryt.app

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.LanguageOffer
import chat.gryt.core.tr
import chat.gryt.core.trf

@Composable
fun LanguageAddSheet(shell: Shell) {
    var query by remember { mutableStateOf("") }
    val list = rememberLazyListState()
    LaunchedEffect(Unit) { shell.speak() }
    BottomSheet({ shell.addingLanguage = false }, 0.94f) {
        key(shell.languageCame) {
            val c = colors
            val context = LocalContext.current
            val typed = query.trim()
            val found = shell.languageOffers.filter { o -> listOf(o.name, o.english, o.code).any { it.contains(typed, ignoreCase = true) } }
            Column(Modifier.weight(1f).padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                Txt(tr("Add a language"), c.text, 21.sp, weight = FontWeight.W700)
                SearchPill(query, tr("Search languages")) { query = it }
                LazyColumn(Modifier.weight(1f).fillMaxWidth(), list) {
                    items(found, { it.code }) { OfferRow(shell, it) }
                    if (found.isEmpty()) item { Txt(tr("Nobody has translated Gryt into that language yet."), c.muted, 15.sp, Modifier.padding(vertical = space(4))) }
                }
                BasicText(
                    tr("Help translate Gryt"),
                    Modifier.clickable(role = Role.Button) { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://github.com/Gryt-chat/languages"))) },
                    style = TextStyle(color = c.accentText, fontSize = 13.sp, fontWeight = FontWeight.W600, fontFamily = Atkinson, textDecoration = TextDecoration.Underline),
                )
            }
        }
    }
}

@Composable
private fun OfferRow(shell: Shell, offer: LanguageOffer) {
    val c = colors
    val get = @Composable { label: String ->
        GrytButton(label, modifier = Modifier.semantics { contentDescription = trf("Download {language}", "language" to offer.name) }, size = ButtonSize.Small) { shell.pickLanguage(offer.code) }
    }
    Row(Modifier.fillMaxWidth().heightIn(min = 60.dp), horizontalArrangement = Arrangement.spacedBy(space(3)), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}, verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(offer.name, c.text, 16.sp, weight = FontWeight.W500)
            val under = if (offer.state == "failed") tr("Couldn't download it. Check your connection and try again.")
            else if (offer.english.isEmpty() || offer.english == offer.name) offer.size
            else "${offer.english} · ${offer.size}"
            Txt(under, c.muted, 13.sp, lineHeight = 18.sp)
        }
        when (offer.state) {
            "getting" -> Box(Modifier.size(96.dp, 6.dp).clip(CircleShape).background(c.surfaceRaised).semantics { contentDescription = tr("Downloading…") }) {
                Box(Modifier.fillMaxWidth(maxOf(offer.percent, 4) / 100f).fillMaxHeight().clip(CircleShape).background(c.accent))
            }
            "here" -> {
                IconView(Icon.CheckCircleFill, 22.dp, c.success)
                Box(
                    Modifier.size(48.dp).clip(CircleShape).semantics { contentDescription = trf("Delete {language}", "language" to offer.name) }.clickable(role = Role.Button) { shell.removeLanguage(offer.code) },
                    contentAlignment = Alignment.Center,
                ) { IconView(Icon.TrashSimpleFill, 20.dp, c.muted) }
            }
            "failed" -> get(tr("Try again"))
            else -> get(tr("Download"))
        }
    }
}
