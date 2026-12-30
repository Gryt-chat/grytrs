package chat.gryt.app

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

val SETTINGS_ICONS = mapOf("profile" to Icon.PencilSimpleFill, "uploads" to Icon.UploadSimpleFill, "chat" to Icon.ChatTeardropTextFill, "joining" to Icon.DoorOpenFill, "reports" to Icon.ShieldWarningFill, "waiting" to Icon.UserPlusFill, "audit" to Icon.ListChecksFill, "bots" to Icon.RobotFill, "webhooks" to Icon.LinkFill, "folders" to Icon.ListChecksFill, "roles" to Icon.ShieldCheckFill, "emoji" to Icon.SmileyFill)

// Runs when a field that was being typed in is left.
fun Modifier.leaving(done: () -> Unit) = composed {
    val was = remember { booleanArrayOf(false) }
    onFocusChanged {
        if (was[0] && !it.isFocused) done()
        was[0] = it.isFocused
    }
}

// One page of settings, as the core describes it. Every change saves itself.
@Composable
fun SettingsFormScreen(shell: Shell, connection: ServerConnection, value: String, sheet: Boolean = false, back: () -> Unit) {
    val loads = connection.settingsForms.firstOrNull { it.getString("value") == value }
    val form = connection.settingsPages[value] ?: connection.overview?.pages?.firstOrNull { it.getString("value") == value }
    val loading = loads != null || ':' in value || value == "card" || value == "owl"
    val again = value.startsWith("channel:")
    var page by remember(value) { mutableStateOf<String?>(null) }
    var over by remember(value) { mutableStateOf<String?>(null) }
    var picking by remember(value) { mutableStateOf<String?>(null) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        val command = picking?.let(::JSONObject)
        if (uri != null && command != null) scope.launch {
            val file = withContext(Dispatchers.IO) { stage(context, uri, true) }
            if (file == null) shell.show(tr("Couldn’t read that picture.")) else connection.ask(file.json.also { j -> command.keys().forEach { j.put(it, command.get(it)) } })
        }
    }
    val hand = { uris: List<android.net.Uri>, photos: Boolean ->
        val command = picking?.let(::JSONObject)
        if (uris.isNotEmpty() && command != null) scope.launch {
            val files = withContext(Dispatchers.IO) { uris.mapNotNull { stage(context, it, photos)?.json } }
            connection.ask(command.put("files", org.json.JSONArray(files).toString()))
        }
    }
    val gallery = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(50)) { hand(it, true) }
    val browse = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { hand(it, false) }
    val run: (JSONObject) -> Unit = { command ->
        val type = command.optString("type")
        when {
            command.has("everywhere") -> shell.connections.values.forEach { it.ask(command) }
            command.has("paste") -> connection.ask(JSONObject(command.toString()).put("value", shell.pasted()))
            command.optString("pick") == "files" -> {
                picking = command.toString()
                shell.sheet = Sheet(tr("Add emoji"), tr("Files can be several pictures, or a zip of them."), listOf(
                    SheetOption(tr("Photos")) { gallery.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
                    SheetOption(tr("Files")) { browse.launch(arrayOf("image/*", "video/*", "application/zip", "application/x-zip-compressed")) },
                ))
            }
            command.has("pick") -> {
                picking = command.toString()
                photo.launch(PickVisualMediaRequest(if (command.getString("pick") == "media") ActivityResultContracts.PickVisualMedia.ImageAndVideo else ActivityResultContracts.PickVisualMedia.ImageOnly))
            }
            type == "copy" -> shell.copy(command.getString("text"), command.getString("toast"))
            type == "scope" -> connection.openScope(Channel(command.getString("id"), command.getString("label"), "folder"))
            type == "page" -> page = command.getString("value")
            type == "sheet" -> over = command.getString("value")
            else -> connection.ask(command)
        }
    }
    LaunchedEffect(value) { connection.settingsDone = null }
    LaunchedEffect(connection.settingsNext) {
        val next = connection.settingsNext
        if (!sheet && next != null && next.startsWith("$value:")) {
            connection.settingsNext = null
            over = next
        }
    }
    if (value == "server:invite") LaunchedEffect(connection.overview) { connection.ask(JSONObject(mapOf("type" to "settings_page", "value" to value))) }
    // Not kept: what was half typed isn't there the next time it opens.
    if (sheet || value.startsWith("look:")) DisposableEffect(value) { onDispose { connection.settingsPages.remove(value) } }
    LaunchedEffect(connection.settingsDone) { if (connection.settingsDone == value) back() }
    LaunchedEffect(value, connection.sidebar.takeIf { value == "folders" }, connection.refusals.takeIf { again }, connection.customEmojis.takeIf { value == "emoji" }) { if (loading) connection.ask(JSONObject(mapOf("type" to "settings_page", "value" to value))) }
    val tabs = form?.optJSONArray("tabs")?.objects().orEmpty()
    var tab by remember(value) { mutableStateOf("") }
    val open = tabs.firstOrNull { it.getString("value") == tab } ?: tabs.firstOrNull()
    val preview = open?.optJSONObject("preview") ?: form?.optJSONObject("preview")
    val sections = form?.getJSONArray("sections")?.objects().orEmpty().filter { s -> s.text("tab").let { it == null || it == open?.getString("value") } }
    val part = @Composable { p: JSONObject, title: String -> Part(shell, connection, p, title, run) }
    val buttons = @Composable { mod: Modifier -> form?.optJSONArray("foot")?.objects()?.forEach { a ->
        GrytButton(a.getString("label"), if (a.getBoolean("danger")) Tone.Danger else if (a.optBoolean("plain")) Tone.Neutral else Tone.Primary, mod) { act(shell, a, run) }
    } }
    if (sheet) BottomSheet(back) {
        Column(Modifier.padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(space(4))) {
            Txt(form?.getString("label").orEmpty(), colors.text, 21.sp, Modifier.semantics { heading() }, weight = FontWeight.W700)
            preview?.let { SettingsPreview(shell, connection, it) }
            sections.forEachIndexed { i, section -> key(i) { Section(section, part) } }
            Column(verticalArrangement = Arrangement.spacedBy(space(2))) { buttons(Modifier.fillMaxWidth()) }
        }
    } else Column(Modifier.fillMaxSize().background(colors.bg).clickable(remember { MutableInteractionSource() }, null) {}.imePadding()) {
        val top = form?.optJSONObject("top")
        val menu = form?.optJSONArray("menu")?.objects().orEmpty()
        YouHeader((form ?: loads)?.getString("label") ?: if (loading) "" else tr("Server settings"), {
            if (top != null) GrytButton(top.getString("label"), size = ButtonSize.Small) { act(shell, top, run) }
            if (menu.isNotEmpty()) Box(
                Modifier.size(40.dp).clip(CircleShape).semantics { contentDescription = tr("More") }
                    .clickable(role = Role.Button) { shell.sheet = Sheet(form?.getString("label").orEmpty(), null, menu.map { a -> SheetOption(a.getString("label")) { run(a.getJSONObject("command")) } }) },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.DotsThreeVerticalBold, 20.dp, colors.text) }
        }, back)
        if (preview != null || tabs.size > 1) Column(Modifier.padding(start = space(4), end = space(4), top = space(3)), verticalArrangement = Arrangement.spacedBy(space(3))) {
            preview?.let { SettingsPreview(shell, connection, it) }
            if (tabs.size > 1) SettingsSegment(tabs, open?.getString("value").orEmpty()) { tab = it }
        }
        // Every tab starts at its own top, however far down the last one was.
        val list = key(open?.optString("value")) { rememberLazyListState() }
        val foot = form?.optJSONArray("foot") != null
        // The pages under You have the tab bar over their bottom edge.
        val overBar = value == "card" || value == "owl"
        // Tiles are rows of their own, so only the ones on screen are drawn.
        val rows = sections.flatMapIndexed { i, s ->
            val parts = s.getJSONArray("parts").objects()
            if (!s.optBoolean("bare") || parts.none { it.getString("kind") == "tiles" }) listOf(SettingsRow(i, s))
            else listOfNotNull(SettingsRow(i, s, heading = true).takeIf { s.getString("title").isNotEmpty() }) + parts.flatMapIndexed { n, p ->
                if (p.getString("kind") == "tiles") tileRows(p).mapIndexed { r, tiles -> SettingsRow(i, s, p, tiles, "$n-$r") } else listOf(SettingsRow(i, s, p, at = "$n"))
            }
        }
        val jump = open?.optJSONArray("jump")?.let { a -> List(a.length()) { a.getString(it) } }.orEmpty()
        if (jump.isNotEmpty()) SettingsJump(jump) { title -> scope.launch { list.animateScrollToItem(rows.indexOfFirst { it.heading && it.section.getString("title") == title }.coerceAtLeast(0)) } }
        LazyColumn(Modifier.weight(1f), list, contentPadding = PaddingValues(start = space(4), end = space(4), top = space(4), bottom = if (overBar && !foot) Bar.space() else space(8))) {
            if (form == null) item { Txt(tr("Loading…"), colors.muted, 14.sp) }
            items(rows, { "${open?.optString("value")}-${it.index}-${it.heading}-${it.at}" }) { row ->
                Box(Modifier.padding(bottom = if (row.tiles != null) space(2) else if (row.heading) space(2) else space(5))) {
                    when {
                        row.heading -> SectionTitle(row.section)
                        row.tiles != null -> TileRow(shell, connection, row.part!!, row.tiles) { v -> run(JSONObject(row.part.getJSONObject("command").toString()).put("value", v)) }
                        row.part != null -> part(row.part, row.section.getString("title"))
                        else -> Section(row.section, part) { Card(shell, connection, it, run) }
                    }
                }
            }
        }
        if (foot) Column {
            Box(Modifier.fillMaxWidth().height(1.dp).background(colors.border))
            Row(Modifier.fillMaxWidth().background(colors.surface).padding(space(4)).padding(if (overBar) PaddingValues(bottom = Bar.space()) else WindowInsets.navigationBars.asPaddingValues()), horizontalArrangement = Arrangement.spacedBy(space(2))) { buttons(Modifier.weight(1f)) }
        }
    }
    SlidePage(page, { it }, { page = null }, shell.bare) { SettingsFormScreen(shell, connection, it) { page = null } }
    over?.let { SettingsFormScreen(shell, connection, it, sheet = true) { over = null } }
}

private class SettingsRow(val index: Int, val section: JSONObject, val part: JSONObject? = null, val tiles: List<JSONObject>? = null, val at: String = "", val heading: Boolean = false)

@Composable
private fun SectionTitle(section: JSONObject) = section.getString("title").takeIf { it.isNotEmpty() }?.let { title ->
    if (section.optBoolean("rule")) Row(Modifier.padding(top = space(2)), horizontalArrangement = Arrangement.spacedBy(space(3)), verticalAlignment = Alignment.CenterVertically) {
        Txt(title, colors.muted, 14.sp, Modifier.semantics { heading() }, weight = FontWeight.W600)
        Box(Modifier.weight(1f).height(1.dp).background(colors.border))
    } else Txt(title, colors.text, 15.sp, Modifier.semantics { heading() }, weight = FontWeight.W600)
} ?: Unit

@Composable
private fun Section(section: JSONObject, part: @Composable (JSONObject, String) -> Unit, card: @Composable (JSONObject) -> Unit = {}) {
    val parts = section.getJSONArray("parts").objects()
    val draw = @Composable {
        parts.forEachIndexed { n, p ->
            if (n > 0 && p.getString("kind") in listOf("link", "group")) Box(Modifier.fillMaxWidth().height(1.dp).background(colors.border))
            key(p.optString("key"), p.optString("text").takeIf { p.getString("kind") == "note" }, p.optString("label")) { part(p, section.getString("title")) }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
        SectionTitle(section)
        if (section.optBoolean("bare")) Column(verticalArrangement = Arrangement.spacedBy(14.dp)) { draw() } else if (parts.isNotEmpty()) AdminCard { draw() }
        section.optJSONArray("cards")?.objects()?.forEach { key(it.getString("id")) { card(it) } }
    }
}

private fun act(shell: Shell, a: JSONObject, run: (JSONObject) -> Unit) {
    val send = { run(a.getJSONObject("command")) }
    val ask = a.optJSONObject("confirm") ?: return send()
    shell.sheet = Sheet(ask.getString("title"), ask.getString("text"), listOf(SheetOption(ask.getString("label"), destructive = true) { send() }))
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
private fun Card(shell: Shell, connection: ServerConnection, card: JSONObject, run: (JSONObject) -> Unit) {
    val c = colors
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
        card.optJSONArray("parts")?.objects()?.forEach { key(it.getString("key")) { Part(shell, connection, it, "", run) } }
        val files = card.optJSONArray("files")?.objects()?.map(::messageFile).orEmpty()
        if (files.isNotEmpty()) Attachments(shell, files)
        val actions = card.getJSONArray("actions").objects()
        if (actions.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(space(2))) {
            actions.forEach { a -> GrytButton(a.getString("label"), if (a.getBoolean("danger")) Tone.Ghost else Tone.Neutral, size = ButtonSize.Small) { act(shell, a, run) } }
        }
    }
}

@Composable
private fun Part(shell: Shell, connection: ServerConnection, p: JSONObject, title: String, run: (JSONObject) -> Unit) {
    val label = p.optString("label")
    val save = { v: Any ->
        run(p.optJSONObject("command")?.let { JSONObject(it.toString()).put(if (v is Boolean) "on" else "value", "$v") } ?: JSONObject(mapOf("type" to "server_setting", "key" to p.getString("key"), "value" to v)))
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
        "segment" -> Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
            if (label.isNotEmpty()) SettingsLabel(label)
            SettingsSegment(p.getJSONArray("options").objects(), p.getString("value")) { save(it) }
        }
        "chips" -> SettingsChips(p) { save(it) }
        "tiles" -> SettingsTiles(shell, connection, p) { save(it) }
        "colour" -> SettingsColours(p) { save(it) }
        "range" -> {
            val now = p.getString("value").toInt()
            var at by remember(now) { mutableStateOf(now) }
            Column {
                SettingsLabel(label, "$at${p.getString("unit")}")
                GrytSlider(at, p.getInt("min")..p.getInt("max"), p.getInt("step"), label, { if (at != now) save("$at") }) { at = it }
            }
        }
        "link" -> SettingsLink(shell, p) { run(p.getJSONObject("command")) }
        "button" -> GrytButton(label, if (p.optBoolean("danger")) Tone.Danger else Tone.Neutral, Modifier.fillMaxWidth(), ButtonSize.Medium) { run(p.getJSONObject("command")) }
        "group" -> SettingsGroup(p) { Part(shell, connection, it, "", run) }
        // Typed first, then sent with a button, for what can't be undone by typing again.
        "form" -> {
            var text by remember { mutableStateOf("") }
            AdminField(label, text, p.optString("placeholder")) { text = it }
            GrytButton(p.getString("text"), size = ButtonSize.Small) { save(text); text = "" }
        }
        "text", "lines", "number" -> {
            val live = p.optBoolean("live")
            // An echo of an earlier key would take back what was typed since.
            val before = if (live) remember { p.getString("value") } else p.getString("value")
            var text by remember(before) { mutableStateOf(before) }
            val done by rememberUpdatedState { if (!live && text != before) save(text) }
            DisposableEffect(Unit) { onDispose { done() } }
            // Closing the keyboard leaves the field focused, so that counts as done too.
            val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
            LaunchedEffect(typing) { if (!typing) done() }
            val limit = p.optInt("limit", Int.MAX_VALUE)
            val field = @Composable {
                AdminField(label, text, p.optString("placeholder"), number = p.getString("kind") == "number", lines = p.getString("kind") == "lines", count = if (p.getString("kind") == "lines" && p.has("limit")) trf("{number} of {total}", "number" to text.length, "total" to limit) else "", done = { done() }) {
                    text = it.take(limit)
                    if (live) save(text)
                }
            }
            val picture = p.text("picture")
            if (picture == null) field() else Row(horizontalArrangement = Arrangement.spacedBy(space(3))) {
                Box(Modifier.size(44.dp).clip(RoundedCornerShape(10.dp)).background(colors.surfaceRaised)) { shell.image(picture)?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) } }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    field()
                    p.text("problem")?.let { Txt(it, colors.dangerText, 12.sp) }
                }
                p.optJSONObject("drop")?.let { drop ->
                    Box(Modifier.size(40.dp, 44.dp).semantics { contentDescription = tr("Leave this one out") }.clickable(role = Role.Button) { run(drop) }, contentAlignment = Alignment.Center) { IconView(Icon.XBold, 16.dp, colors.muted) }
                }
            }
        }
        else -> Txt(p.getString("text"), colors.muted, 12.sp, lineHeight = 17.sp)
    }
}
