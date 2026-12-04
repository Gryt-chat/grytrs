package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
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
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.launch

data class EmojiItem(val e: String, val n: String, val u: String? = null)
data class EmojiPick(val custom: List<EmojiItem>, val recent: List<EmojiItem>, val groups: List<Pair<String, List<EmojiItem>>>)

private const val COLS = 8
private val TAB_ICONS = mapOf(
    "This server" to Icon.SparkleBold, "Recently used" to Icon.ClockBold, "Smileys" to Icon.SmileyWinkBold, "People" to Icon.HandWavingBold, "Animals & Nature" to Icon.PawPrintBold,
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
fun EmojiPicker(shell: Shell, connection: ServerConnection, message: ChatMessage) {
    val c = colors
    val close = { connection.picking = null }
    var search by remember { mutableStateOf("") }
    val query = search.trim()
    LaunchedEffect(query) { if (query.isNotEmpty()) connection.emojiSearch(query) }
    val results = connection.emojiResults?.takeIf { it.first == query }
    val sections = when {
        query.isNotEmpty() -> results?.second?.takeIf { it.isNotEmpty() }?.let { listOf("Results for “$query”" to it) }.orEmpty()
        else -> connection.emojiPick?.let { listOf("This server" to it.custom, "Recently used" to it.recent) + it.groups }.orEmpty().filter { it.second.isNotEmpty() }
    }
    val rows = remember(sections) { sections.flatMap { (label, items) -> listOf(PickRow.Header(label)) + items.chunked(COLS).map { PickRow.Cells(label, it) } } }
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val current by remember(rows) { derivedStateOf { rows.getOrNull(list.firstVisibleItemIndex)?.section } }
    val choose = { e: String -> close(); connection.react(message, e, record = true) }
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Box(Modifier.fillMaxSize().background(Color(5, 6, 10, 158)).clickable(remember { MutableInteractionSource() }, null, onClick = close), contentAlignment = Alignment.BottomCenter) {
            val shape = RoundedCornerShape(topStart = 18.dp, topEnd = 18.dp)
            val ime = WindowInsets.ime.asPaddingValues().calculateBottomPadding()
            val nav = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
            BoxWithConstraints(
                Modifier.fillMaxWidth().fillMaxHeight(0.72f).padding(bottom = maxOf(ime, 0.dp)).clip(shape).background(c.surface)
                    .clickable(remember { MutableInteractionSource() }, null) {}.semantics { contentDescription = "React with" },
            ) {
                val cell = (maxWidth - 32.dp) / COLS
                Column(Modifier.fillMaxSize().padding(bottom = if (ime > 0.dp) 0.dp else nav)) {
                    Txt("React with", c.text, 20.sp, Modifier.padding(start = 16.dp, end = 16.dp, top = space(4), bottom = space(3)), weight = FontWeight.W700)
                    val fieldShape = RoundedCornerShape(Radius.md)
                    Row(
                        Modifier.padding(horizontal = 16.dp).padding(bottom = 10.dp).fillMaxWidth().height(42.dp).clip(fieldShape).background(c.bg)
                            .border(1.dp, if (search.isEmpty()) c.border else c.accent, fieldShape).padding(horizontal = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        IconView(Icon.MagnifyingGlassBold, 16.dp, c.muted)
                        BasicTextField(
                            search, { search = it }, Modifier.weight(1f).semantics { contentDescription = "Search emoji" },
                            textStyle = TextStyle(color = c.text, fontSize = 16.sp, fontFamily = Atkinson),
                            singleLine = true,
                            cursorBrush = SolidColor(c.accent),
                            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, imeAction = ImeAction.Search),
                            keyboardActions = KeyboardActions(onSearch = { sections.firstOrNull()?.second?.firstOrNull()?.let { choose(it.e) } }),
                            decorationBox = { inner -> Box { if (search.isEmpty()) Txt("Search emoji", c.muted, 16.sp, oneLine = true); inner() } },
                        )
                        if (search.isNotEmpty()) Box(Modifier.size(30.dp).clickable(role = Role.Button, onClickLabel = "Clear search") { search = "" }.semantics { contentDescription = "Clear search" }, contentAlignment = Alignment.Center) {
                            IconView(Icon.XBold, 14.dp, c.muted)
                        }
                    }
                    LazyColumn(Modifier.weight(1f).fillMaxWidth(), list, contentPadding = androidx.compose.foundation.layout.PaddingValues(start = 16.dp, end = 16.dp, bottom = space(3))) {
                        items(rows.size) { i ->
                            when (val row = rows[i]) {
                                is PickRow.Header -> Txt(row.section.uppercase(), c.muted, 12.sp, Modifier.height(32.dp).padding(top = 10.dp), weight = FontWeight.W700, letterSpacing = 0.6.sp)
                                is PickRow.Cells -> Row {
                                    row.items.forEach { e ->
                                        Box(
                                            Modifier.size(cell).clip(RoundedCornerShape(10.dp)).semantics { contentDescription = "React with :${e.n}:" }.clickable(role = Role.Button) { choose(e.e) },
                                            contentAlignment = Alignment.Center,
                                        ) { EmojiGlyph(e.e, 28, shell.image(e.u)) }
                                    }
                                }
                            }
                        }
                        if (query.isNotEmpty() && results != null && sections.isEmpty()) item {
                            Txt("No emoji called that.", c.muted, 15.sp, Modifier.fillMaxWidth().padding(top = space(6)), align = TextAlign.Center)
                        }
                    }
                    if (query.isEmpty() && sections.isNotEmpty()) Row(
                        Modifier.fillMaxWidth().background(c.border).padding(top = 1.dp).background(c.surface).padding(start = 10.dp, end = 10.dp, top = 6.dp, bottom = space(2)),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        sections.forEach { (label, _) ->
                            val on = label == (current ?: sections.first().first)
                            Box(
                                Modifier.size(32.dp).clip(RoundedCornerShape(10.dp)).background(if (on) c.surfaceHover else Color.Transparent)
                                    .semantics { contentDescription = label; selected = on }
                                    .clickable(role = Role.Tab) { scope.launch { list.animateScrollToItem(rows.indexOfFirst { it is PickRow.Header && it.section == label }.coerceAtLeast(0)) } },
                                contentAlignment = Alignment.Center,
                            ) { IconView(TAB_ICONS[label] ?: Icon.SmileyWinkBold, 20.dp, if (on) c.accent else c.muted) }
                        }
                    }
                }
            }
        }
    }
}
