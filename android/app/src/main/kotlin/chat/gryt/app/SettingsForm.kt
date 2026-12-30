package chat.gryt.app

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject

val SETTINGS_ICONS = mapOf("profile" to Icon.PencilSimpleFill, "uploads" to Icon.UploadSimpleFill, "chat" to Icon.ChatTeardropTextFill, "joining" to Icon.DoorOpenFill)

// Runs when a field that was being typed in is left.
fun Modifier.leaving(done: () -> Unit) = composed {
    val was = remember { booleanArrayOf(false) }
    onFocusChanged {
        if (was[0] && !it.isFocused) done()
        was[0] = it.isFocused
    }
}

// One page of server settings, as the core describes it. Every change saves itself.
@Composable
fun SettingsFormScreen(shell: Shell, connection: ServerConnection, value: String) {
    val form = connection.overview?.pages?.firstOrNull { it.getString("value") == value }
    AdminPageFrame(form?.getString("label") ?: "Server settings", { shell.settingsForm = null }) {
        form?.getJSONArray("sections")?.objects()?.forEach { section ->
            key(section.getString("title")) {
                Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
                    section.getString("title").takeIf { it.isNotEmpty() }?.let { Txt(it, colors.text, 15.sp, Modifier.semantics { heading() }, weight = FontWeight.W600) }
                    AdminCard { section.getJSONArray("parts").objects().forEach { p -> key(p.optString("key"), p.optString("text")) { Part(shell, connection, p, section.getString("title")) } } }
                }
            }
        }
    }
}

@Composable
private fun Part(shell: Shell, connection: ServerConnection, p: JSONObject, title: String) {
    val label = p.optString("label")
    val save = { v: Any -> connection.ask(JSONObject(mapOf("type" to "server_setting", "key" to p.getString("key"), "value" to v))) }
    when (p.getString("kind")) {
        "switch" -> {
            var changed by remember(connection.overview, connection.refusals) { mutableStateOf<Boolean?>(null) }
            AdminToggle(label, changed ?: p.getBoolean("on")) { changed = it; save(it) }
        }
        "pick" -> Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val options = p.getJSONArray("options").objects()
            if (label != title) Txt(label, colors.text, 13.sp, weight = FontWeight.W600)
            GrytButton(options.firstOrNull { it.getString("value") == p.getString("value") }?.getString("label").orEmpty(), Tone.Neutral, size = ButtonSize.Medium) {
                shell.sheet = Sheet(label, null, options.map { o -> SheetOption(o.getString("label")) { save(o.getString("value")) } })
            }
        }
        "text", "lines", "number" -> {
            val before = p.getString("value")
            var text by remember(before) { mutableStateOf(before) }
            val done by rememberUpdatedState { if (text != before) save(text) }
            DisposableEffect(Unit) { onDispose { done() } }
            AdminField(label, text, p.optString("placeholder"), number = p.getString("kind") == "number", lines = p.getString("kind") == "lines", done = { done() }) { text = it }
        }
        else -> Txt(p.getString("text"), colors.muted, 12.sp, lineHeight = 17.sp)
    }
}
