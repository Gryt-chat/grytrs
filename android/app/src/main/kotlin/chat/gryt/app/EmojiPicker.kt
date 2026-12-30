package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.msg
import chat.gryt.core.tr
import chat.gryt.core.trf
import kotlinx.coroutines.launch

data class EmojiItem(val e: String, val n: String, val u: String? = null)
data class EmojiPick(val custom: List<EmojiItem>, val recent: List<EmojiItem>, val groups: List<Pair<String, List<EmojiItem>>>)

private const val COLS = 6
private val YOURS = msg("Your reactions")
private val TAB_ICONS = mapOf(
    msg("This server") to Icon.SparkleBold, msg("Recently used") to Icon.ClockBold, "Smileys" to Icon.SmileyWinkBold, "People" to Icon.HandWavingBold, "Animals & Nature" to Icon.PawPrintBold,
    "Food & Drink" to Icon.ForkKnifeBold, "Activities" to Icon.SoccerBallBold, "Travel & Places" to Icon.AirplaneTiltBold, "Objects" to Icon.LightbulbBold,
    "Symbols" to Icon.HeartBold, "Flags" to Icon.FlagBold,
)

private sealed interface PickRow {
    val section: String
    data class Header(override val section: String) : PickRow
    data class Cells(override val section: String, val items: List<EmojiItem>) : PickRow
}

// TS EmojiPicker: recent and every group in one list, with a tab row that jumps between them.
@Composable
fun EmojiPicker(shell: Shell, connection: ServerConnection, message: ChatMessage) = EmojiPicker(shell, connection, msg("React with"), { connection.picking = null }, connection.quickReactions) { connection.react(message, it, record = true) }

@Composable
fun EmojiPicker(shell: Shell, connection: ServerConnection, title: String, close: () -> Unit, quick: List<String> = emptyList(), pick: (String) -> Unit) {
    val c = colors
    var search by remember { mutableStateOf("") }
    val query = search.trim()
    LaunchedEffect(query) { if (query.isNotEmpty()) connection.emojiSearch(query) }
    val results = connection.emojiResults?.takeIf { it.first == query }
    val sections = when {
        query.isNotEmpty() -> results?.second?.takeIf { it.isNotEmpty() }?.let { listOf(trf("Results for “{query}”", "query" to query) to it) }.orEmpty()
        else -> connection.emojiPick?.let { listOf(YOURS to quick.map { e -> EmojiItem(e, e, connection.emojiPicture(e)) }, msg("This server") to it.custom, msg("Recently used") to it.recent.filter { r -> r.e !in quick }) + it.groups }.orEmpty().filter { it.second.isNotEmpty() }
    }
    val rows = remember(sections) { sections.flatMap { (label, items) -> listOf(PickRow.Header(label)) + items.chunked(COLS).map { PickRow.Cells(label, it) } } }
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val current by remember(rows) { derivedStateOf { rows.getOrNull(list.firstVisibleItemIndex)?.section } }
    val choose = { e: String -> close(); pick(e) }
    FloatingSheet(close, 0.72f) {
        BoxWithConstraints(Modifier.weight(1f).semantics { contentDescription = tr(title) }) {
            val cell = (maxWidth - 32.dp) / COLS
            Column(Modifier.fillMaxSize()) {
                Row(
                    Modifier.padding(horizontal = 10.dp).padding(bottom = 8.dp).fillMaxWidth().height(44.dp).clip(RoundedCornerShape(Radius.full)).background(c.bg).padding(horizontal = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    IconView(Icon.MagnifyingGlassBold, 16.dp, c.muted)
                    BasicTextField(
                        search, { search = it }, Modifier.weight(1f).semantics { contentDescription = tr("Search emoji") },
                        textStyle = TextStyle(color = c.text, fontSize = 16.sp, fontFamily = Atkinson),
                        singleLine = true,
                        cursorBrush = SolidColor(c.accent),
                        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = ImeAction.Search),
                        keyboardActions = KeyboardActions(onSearch = { sections.firstOrNull()?.second?.firstOrNull()?.let { choose(it.e) } }),
                        decorationBox = { inner -> Box { if (search.isEmpty()) Txt(tr("Search"), c.muted, 16.sp, oneLine = true); inner() } },
                    )
                    if (search.isNotEmpty()) Box(Modifier.size(30.dp).clickable(role = Role.Button, onClickLabel = tr("Clear search")) { search = "" }.semantics { contentDescription = tr("Clear search") }, contentAlignment = Alignment.Center) {
                        IconView(Icon.XBold, 14.dp, c.muted)
                    }
                }
                LazyColumn(Modifier.weight(1f).fillMaxWidth(), list, contentPadding = androidx.compose.foundation.layout.PaddingValues(start = 16.dp, end = 16.dp, bottom = space(3))) {
                    items(rows.size) { i ->
                        when (val row = rows[i]) {
                            is PickRow.Header -> Txt(tr(row.section), c.text, 16.sp, Modifier.padding(start = 4.dp, top = 20.dp, bottom = 4.dp).semantics { heading() }, weight = FontWeight.W700)
                            is PickRow.Cells -> Row {
                                row.items.forEach { e ->
                                    Box(
                                        Modifier.size(cell).clip(RoundedCornerShape(10.dp)).semantics { contentDescription = if (title == msg("Emoji")) trf("Emoji {emoji}", "emoji" to ":${e.n}:") else trf("React with {emoji}", "emoji" to ":${e.n}:") }.clickable(role = Role.Button) { choose(e.e) },
                                        contentAlignment = Alignment.Center,
                                    ) { EmojiGlyph(e.e, 36, shell.image(e.u)) }
                                }
                            }
                        }
                    }
                    if (query.isNotEmpty() && results != null && sections.isEmpty()) item {
                        Txt(tr("No emoji called that."), c.muted, 15.sp, Modifier.fillMaxWidth().padding(top = space(6)), align = TextAlign.Center)
                    }
                }
                if (query.isEmpty() && sections.isNotEmpty()) Row(
                    Modifier.fillMaxWidth().background(c.border).padding(top = 1.dp).background(c.surface).padding(start = 10.dp, end = 10.dp, top = 6.dp, bottom = space(2)),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    val groups = sections.filter { it.first != YOURS }
                    groups.forEach { (label, _) ->
                        val on = label == (current?.takeIf { it != YOURS } ?: groups.first().first)
                        Box(
                            Modifier.size(32.dp).clip(RoundedCornerShape(10.dp)).background(if (on) c.surfaceHover else Color.Transparent)
                                .semantics { contentDescription = tr(label); selected = on }
                                .clickable(role = Role.Tab) { scope.launch { list.animateScrollToItem(rows.indexOfFirst { it is PickRow.Header && it.section == label }.coerceAtLeast(0)) } },
                            contentAlignment = Alignment.Center,
                        ) { IconView(TAB_ICONS[label] ?: Icon.SmileyWinkBold, 20.dp, if (on) c.accent else c.muted) }
                    }
                }
            }
        }
    }
}
