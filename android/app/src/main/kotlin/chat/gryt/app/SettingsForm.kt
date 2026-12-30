package chat.gryt.app

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

val SETTINGS_ICONS = mapOf("profile" to Icon.PencilSimpleFill, "uploads" to Icon.UploadSimpleFill, "chat" to Icon.ChatTeardropTextFill, "joining" to Icon.DoorOpenFill, "reports" to Icon.ShieldWarningFill, "waiting" to Icon.UserPlusFill, "audit" to Icon.ListChecksFill, "bots" to Icon.RobotFill, "webhooks" to Icon.LinkFill, "folders" to Icon.ListChecksFill)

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
fun SettingsFormScreen(shell: Shell, connection: ServerConnection, value: String, back: () -> Unit) {
    val channel = value.startsWith("channel:")
    val loads = connection.settingsForms.firstOrNull { it.getString("value") == value }
    val form = connection.settingsPages[value] ?: connection.overview?.pages?.firstOrNull { it.getString("value") == value }
    LaunchedEffect(value, connection.sidebar.takeIf { value == "folders" }, connection.refusals.takeIf { channel }) { if (loads != null || channel) connection.ask(JSONObject(mapOf("type" to "settings_page", "value" to value))) }
    AdminPageFrame((form ?: loads)?.getString("label") ?: if (channel) "" else "Server settings", back) {
        if (form == null) Txt("Loading…", colors.muted, 14.sp)
        form?.getJSONArray("sections")?.objects()?.forEachIndexed { i, section ->
            key(i) {
                Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
                    section.getString("title").takeIf { it.isNotEmpty() }?.let { Txt(it, colors.text, 15.sp, Modifier.semantics { heading() }, weight = FontWeight.W600) }
                    if (section.getJSONArray("parts").length() > 0) AdminCard { section.getJSONArray("parts").objects().forEach { p -> key(p.optString("key"), p.optString("text")) { Part(shell, connection, p, section.getString("title")) } } }
                    section.optJSONArray("cards")?.objects()?.forEach { key(it.getString("id")) { Card(shell, connection, it) } }
                }
            }
        }
    }
}

// Moves at once, and falls back to what the server says when it answers or refuses.
@Composable
private fun SettingsSwitch(connection: ServerConnection, p: JSONObject, set: (Boolean) -> Unit) {
    var changed by remember(p.getBoolean("on"), connection.refusals) { mutableStateOf<Boolean?>(null) }
    AdminToggle(p.getString("label"), changed ?: p.getBoolean("on"), p.text("text")) { changed = it; set(it) }
}

@Composable
fun SettingsSwitches(connection: ServerConnection, section: JSONObject, set: (String, Boolean) -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
    Txt(section.getString("title"), colors.text, 15.sp, weight = FontWeight.W600)
    AdminCard {
        section.getJSONArray("parts").objects().forEach { p ->
            val name = p.text("key")
            if (name == null) Txt(p.getString("text"), colors.muted, 12.sp, lineHeight = 17.sp)
            else key(name) { SettingsSwitch(connection, p) { set(name, it) } }
        }
    }
}

// Something that waits for an answer, or happened.
@Composable
private fun Card(shell: Shell, connection: ServerConnection, card: JSONObject) {
    val c = colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) scope.launch {
            val file = withContext(Dispatchers.IO) { stage(context, uri, true) }
            if (file == null) shell.show("Couldn’t read that picture.") else connection.ask(file.json.put("type", "webhook_picture").put("id", card.getString("id")))
        }
    }
    AdminCard {
        Row(horizontalArrangement = Arrangement.spacedBy(space(3)), verticalAlignment = Alignment.CenterVertically) {
            card.optJSONObject("face")?.let { Avatar(40.dp, picture = shell.image(it.text("url"), FACE), initial = it.getString("letter")) }
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Txt(card.getString("title"), c.text, 15.sp, weight = FontWeight.W700)
                val under = (listOf(shortAgo(card.text("at")), card.text("by").orEmpty()) + card.strings("chips")).filter { it.isNotEmpty() }
                if (under.isNotEmpty()) Txt(under.joinToString(" · "), c.muted, 12.sp)
            }
        }
        card.getJSONArray("lines").objects().forEach { line ->
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                line.text("text")?.let { Txt(it, c.text, 14.sp, lineHeight = 20.sp) }
                line.text("note")?.let { Txt(it, c.muted, 12.sp, lineHeight = 17.sp) }
            }
        }
        card.optJSONArray("parts")?.objects()?.forEach { key(it.getString("key")) { Part(shell, connection, it, "") } }
        val files = card.optJSONArray("files")?.objects()?.map(::messageFile).orEmpty()
        if (files.isNotEmpty()) Attachments(shell, files)
        val actions = card.getJSONArray("actions").objects()
        if (actions.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(space(2))) {
            actions.forEach { a ->
                val command = a.getJSONObject("command")
                val send = {
                    when (command.optString("type")) {
                        "copy" -> shell.copy(command.getString("text"), command.getString("toast"))
                        "webhook_picture" -> photo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                        "scope" -> connection.openScope(Channel(command.getString("id"), command.getString("label"), "folder"))
                        else -> connection.ask(command)
                    }
                }
                GrytButton(a.getString("label"), if (a.getBoolean("danger")) Tone.Ghost else Tone.Neutral, size = ButtonSize.Small) {
                    val ask = a.optJSONObject("confirm") ?: return@GrytButton send()
                    shell.sheet = Sheet(ask.getString("title"), ask.getString("text"), listOf(SheetOption(ask.getString("label"), destructive = true) { send() }))
                }
            }
        }
    }
}

@Composable
private fun Part(shell: Shell, connection: ServerConnection, p: JSONObject, title: String) {
    val label = p.optString("label")
    val save = { v: Any ->
        connection.ask(p.optJSONObject("command")?.let { JSONObject(it.toString()).put(if (v is Boolean) "on" else "value", "$v") } ?: JSONObject(mapOf("type" to "server_setting", "key" to p.getString("key"), "value" to v)))
    }
    when (p.getString("kind")) {
        "switch" -> SettingsSwitch(connection, p) { save(it) }
        "pick" -> Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            val options = p.getJSONArray("options").objects()
            if (label != title) Txt(label, colors.text, 13.sp, weight = FontWeight.W600)
            GrytButton(options.firstOrNull { it.getString("value") == p.getString("value") }?.getString("label").orEmpty(), Tone.Neutral, size = ButtonSize.Medium) {
                shell.sheet = Sheet(label, null, options.map { o -> SheetOption(o.getString("label")) { save(o.getString("value")) } })
            }
        }
        // Typed first, then sent with a button, for what can't be undone by typing again.
        "form" -> {
            var text by remember { mutableStateOf("") }
            AdminField(label, text, p.optString("placeholder")) { text = it }
            GrytButton(p.getString("text"), size = ButtonSize.Small) { save(text); text = "" }
        }
        "text", "lines", "number" -> {
            val before = p.getString("value")
            var text by remember(before) { mutableStateOf(before) }
            val done by rememberUpdatedState { if (text != before) save(text) }
            DisposableEffect(Unit) { onDispose { done() } }
            // Closing the keyboard leaves the field focused, so that counts as done too.
            val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
            LaunchedEffect(typing) { if (!typing) done() }
            AdminField(label, text, p.optString("placeholder"), number = p.getString("kind") == "number", lines = p.getString("kind") == "lines", done = { done() }) { text = it }
        }
        else -> Txt(p.getString("text"), colors.muted, 12.sp, lineHeight = 17.sp)
    }
}
