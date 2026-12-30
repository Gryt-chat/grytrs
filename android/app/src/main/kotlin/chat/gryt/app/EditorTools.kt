package chat.gryt.app

import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.msg
import chat.gryt.core.tr
import org.json.JSONObject
import chat.gryt.core.GrytSession
import chat.gryt.core.trf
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

private val formats = listOf(
    msg("Bold") to "bold", msg("Italic") to "italic", msg("Strike") to "strike", msg("Code") to "code", msg("Link") to "link",
    "H1" to "h1", "H2" to "h2", "H3" to "h3", msg("List") to "list", msg("Numbered") to "olist", msg("Quote") to "quote",
)

private fun formatted(value: TextFieldValue, format: String): TextFieldValue {
    val made = GrytSession.ask(JSONObject(mapOf("type" to "editor_format", "text" to value.text, "start" to value.selection.min, "end" to value.selection.max, "format" to format)))
    return if (made?.optString("type") != "editor_format") value else TextFieldValue(made.getString("text"), TextRange(made.getInt("start"), made.getInt("end")))
}

// The words as they'll look when sent, with their marks faded.
@Composable
internal fun rememberLook(size: TextUnit): VisualTransformation {
    val c = colors
    return remember(c, size) {
        VisualTransformation { plain ->
            val runs = GrytSession.ask(JSONObject(mapOf("type" to "editor_look", "text" to plain.text)))?.optJSONArray("runs")?.objects().orEmpty()
            val drawn = if (runs.isEmpty()) plain else buildAnnotatedString {
                append(plain)
                runs.forEach { r ->
                    val style = SpanStyle(
                        color = if (r.getBoolean("mark")) c.text.copy(alpha = 0.4f) else if (r.getBoolean("link")) c.accentText else Color.Unspecified,
                        // Every size given is another span to lay out, on each key.
                        fontSize = r.getDouble("size").let { if (it == 1.0) TextUnit.Unspecified else size * it },
                        fontWeight = if (r.getBoolean("bold")) FontWeight.W700 else null,
                        fontStyle = if (r.getBoolean("italic")) FontStyle.Italic else null,
                        fontFamily = if (r.getBoolean("code")) FontFamily.Monospace else null,
                        textDecoration = if (r.getBoolean("strike")) TextDecoration.LineThrough else null,
                    )
                    addStyle(style, r.getInt("at"), r.getInt("at") + r.getInt("len"))
                }
            }
            TransformedText(drawn, OffsetMapping.Identity)
        }
    }
}

@Composable
internal fun EditorTools(field: Editor, connection: ServerConnection, channel: String?, mentions: Boolean) {
    val value = field.value
    if (value.composition != null) return
    if (!value.selection.collapsed) {
        Row(Modifier.horizontalScroll(rememberScrollState())) {
            for ((label, format) in formats) {
                Txt(tr(label), colors.accentText, 14.sp, Modifier.clickable(role = Role.Button) { field.change(formatted(value, format)) }.padding(12.dp))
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
        connection.emojiResults?.takeIf { it.first == query }?.second?.take(15)?.map { (if (it.e.startsWith(":")) it.n else "${it.e}  ${it.n}") to (it.e + " ") }.orEmpty()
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
            Txt(if (confirming == insert) trf("Tap again to mention {name}", "name" to name) else name, colors.accentText, 14.sp, Modifier.clickable(role = Role.Button) {
                if (insert in listOf("[@everyone](mention:everyone) ", "[@here](mention:here) ") && confirming != insert) {
                    confirming = insert
                } else {
                    field.change(TextFieldValue(value.text.replaceRange(start, end, insert), TextRange(start + insert.length)))
                }
            }.padding(12.dp))
        }
    }
}
