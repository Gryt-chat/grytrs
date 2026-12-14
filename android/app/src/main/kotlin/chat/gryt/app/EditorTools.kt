package chat.gryt.app

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject
import java.util.UUID

internal class Editor(val value: TextFieldValue, val change: (TextFieldValue) -> Unit)

@Composable
internal fun rememberEditor(connection: ServerConnection, key: String, edit: String?, text: String, change: (String) -> Unit): Editor {
    var current by remember(connection, connection.me, key, edit) { mutableStateOf(TextFieldValue(text, TextRange(text.length))) }
    val value = if (current.text == text) current else TextFieldValue(text, TextRange(text.length))
    SideEffect { if (current.text != text) current = value }
    return Editor(value) {
        current = it
        if (it.text != text) change(it.text)
    }
}

private val inline = mapOf("Bold" to "**", "Italic" to "*", "Strike" to "~~", "Code" to "`")
private val lines = mapOf("H1" to "# ", "H2" to "## ", "H3" to "### ", "List" to "- ", "Numbered" to "1. ", "Quote" to "> ")

internal fun formatted(value: TextFieldValue, format: String): TextFieldValue {
    if (value.composition != null) return value
    val text = value.text
    val start = value.selection.min
    val end = value.selection.max
    val breaks = java.text.BreakIterator.getCharacterInstance().apply { setText(text) }
    if (!breaks.isBoundary(start) || !breaks.isBoundary(end)) return value
    val left = text.take(start)
    val right = text.drop(end)
    val selected = text.substring(start, end)
    inline[format]?.let { mark ->
        val run = minOf(left.takeLastWhile { it == '*' }.length, right.takeWhile { it == '*' }.length)
        val remove = if (mark == "*") run % 2 == 1 else left.endsWith(mark) && right.startsWith(mark)
        val at = if (remove) start - mark.length else start + mark.length
        val result = if (remove) left.dropLast(mark.length) + selected + right.drop(mark.length) else left + mark + selected + mark + right
        return TextFieldValue(result, TextRange(at, at + selected.length))
    }
    if (format == "Link") {
        val close = right.indexOf(')')
        if (left.endsWith('[') && right.startsWith("](") && close >= 2) {
            return TextFieldValue(left.dropLast(1) + selected + right.drop(close + 1), TextRange(start - 1, end - 1))
        }
        return TextFieldValue("$left[$selected]()$right", TextRange(end + 3))
    }
    val prefix = lines[format] ?: return value
    val from = left.lastIndexOf('\n') + 1
    val to = text.indexOf('\n', end).takeIf { it >= 0 } ?: text.length
    val block = text.substring(from, to).split('\n')
    val remove = block.filter { it.isNotBlank() }.all { it.startsWith(prefix) }
    val replacement = block.joinToString("\n") {
        when {
            it.isBlank() -> it
            remove -> it.drop(prefix.length)
            prefix.startsWith('#') -> prefix + it.replaceFirst(Regex("^#{1,3} "), "")
            else -> prefix + it
        }
    }
    return TextFieldValue(text.replaceRange(from, to, replacement), TextRange(from, from + replacement.length))
}

@Composable
internal fun EditorTools(field: Editor, connection: ServerConnection, channel: String?, mentions: Boolean) {
    val value = field.value
    if (value.composition != null) return
    if (!value.selection.collapsed) {
        Row(Modifier.horizontalScroll(rememberScrollState())) {
            for (label in inline.keys + "Link" + lines.keys) {
                Txt(label, colors.accent, 14.sp, Modifier.clickable(role = Role.Button) { field.change(formatted(value, label)) }.padding(12.dp))
            }
        }
        return
    }
    val end = value.selection.start
    val before = value.text.take(end)
    val start = before.indexOfLast { it.isWhitespace() } + 1
    val token = before.drop(start)
    val sigil = token.firstOrNull() ?: return
    val query = token.drop(1)
    if (sigil == ':') {
        if (query.length < 2 || ':' in query) return
    } else if (!mentions || channel == null || sigil !in "@#") return
    val id = remember(connection, channel, token, start) { UUID.randomUUID().toString() }
    DisposableEffect(connection, id) {
        connection.wantedSuggestions.add(id)
        onDispose {
            connection.wantedSuggestions.remove(id)
            connection.suggestions.remove(id)
        }
    }
    LaunchedEffect(id) {
        kotlinx.coroutines.delay(100)
        if (sigil == ':') connection.emojiSearch(query)
        else connection.ask(JSONObject(mapOf("type" to "mention_candidates", "request_id" to id, "conversation_id" to channel, "query" to query, "sigil" to sigil.toString())))
    }
    var confirming by remember(id) { mutableStateOf<String?>(null) }
    val picks = if (sigil == ':') {
        connection.emojiResults?.takeIf { it.first == query }?.second?.take(15)?.map { it.n to (it.e + " ") }.orEmpty()
    } else {
        connection.suggestions[id]?.optJSONArray("items")?.objects()?.map {
            val label = it.getString("name")
            val detail = it.text("tag") ?: it.text("hint") ?: it.getString("id")
            "$sigil$label · $detail" to it.getString("insert")
        }.orEmpty()
    }
    if (picks.isEmpty()) return
    Row(Modifier.horizontalScroll(rememberScrollState())) {
        for ((name, insert) in picks) {
            Txt(if (confirming == insert) "Tap again to mention $name" else name, colors.accent, 14.sp, Modifier.clickable(role = Role.Button) {
                if (insert in listOf("[@everyone](mention:everyone) ", "[@here](mention:here) ") && confirming != insert) {
                    confirming = insert
                } else {
                    field.change(TextFieldValue(value.text.replaceRange(start, end, insert), TextRange(start + insert.length)))
                }
            }.padding(12.dp))
        }
    }
}
