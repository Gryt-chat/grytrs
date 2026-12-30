package chat.gryt.app

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import chat.gryt.core.trn
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

data class ReadmeBanner(val url: String, val video: Boolean)

data class ReadmeTurn(val id: String?, val title: String)

data class ReadmePart(val kind: String, val message: ChatMessage?, val rules: List<Pair<ChatMessage, ChatMessage?>>)

data class ReadmePage(
    val id: String, val title: String, val rules: Boolean, val loading: Boolean, val unpublished: Boolean, val about: String?, val must: Boolean,
    val banner: ReadmeBanner?, val by: String?, val parts: List<ReadmePart>, val before: ReadmeTurn?, val after: ReadmeTurn?, val last: Boolean, val settings: JSONObject?,
)

data class ReadmeView(val conversationId: String, val front: Boolean, val mayEdit: Boolean, val banner: ReadmeBanner?, val pages: List<ReadmePage>, val settings: JSONObject?)

// `came` is the title and text as they came from the server, and null until they have.
data class ReadmeEdit(val pageId: String?, val title: String = "", val text: String = "", val came: Pair<String, String>? = null, val others: List<String> = emptyList(), val saving: Boolean = false,
    val rules: Boolean = false, val mayChangeKind: Boolean = false, val uploading: Int = 0, val mark: String? = null)

private fun banner(j: JSONObject?) = j?.let { ReadmeBanner(it.getString("url"), it.optBoolean("video")) }

private fun turn(j: JSONObject?) = j?.let { ReadmeTurn(it.text("id"), it.getString("title")) }

fun readmeView(j: JSONObject) = ReadmeView(
    j.getString("conversation_id"), j.optBoolean("front"), j.optBoolean("may_edit"), banner(j.optJSONObject("banner")),
    j.getJSONArray("pages").objects().map { p ->
        val parts = p.getJSONArray("parts").objects().map { x ->
            ReadmePart(x.getString("kind"), x.optJSONObject("message")?.let(::chatMessage), x.optJSONArray("rules")?.objects()?.map { chatMessage(it.getJSONObject("title")) to it.optJSONObject("about")?.let(::chatMessage) }.orEmpty())
        }
        ReadmePage(
            p.getString("id"), p.getString("title"), p.optBoolean("rules"), p.optBoolean("loading"), p.optBoolean("unpublished"), p.text("about"), p.optBoolean("must"),
            banner(p.optJSONObject("banner")), p.text("by"), parts, turn(p.optJSONObject("before")), turn(p.optJSONObject("after")), p.optBoolean("last"), p.optJSONObject("settings"),
        )
    },
    j.optJSONObject("settings"),
)

private fun ServerConnection.readme(type: String, vararg fields: Pair<String, Any?>) = ask(JSONObject((mapOf("type" to type) + fields).filterValues { it != null }))

private fun ServerConnection.editPage(id: String?) {
    readmeEdit = ReadmeEdit(id)
    readme("readme_edit", "page_id" to id)
}

private fun ServerConnection.closeEditor() {
    readme("readme_cancel")
    readmeEdit = null
}

private fun names(j: JSONObject, key: String) = j.optJSONArray(key)?.let { a -> (0 until a.length()).map(a::getString) }.orEmpty()

fun ServerConnection.readmeNews(e: JSONObject) {
    e.text("message")?.let(onToast)
    val edit = readmeEdit
    val came = e.optString("title") to e.optString("text")
    when (e.getString("type")) {
        "readme_editor" -> readmeEdit = edit?.copy(title = came.first, text = came.second, came = came, others = names(e, "others"), rules = e.optBoolean("rules"), mayChangeKind = e.optBoolean("may_change_kind"))
        "readme_mark" -> readmeEdit = edit?.copy(uploading = edit.uploading - 1, mark = e.text("text"))
        "readme_others" -> readmeEdit = edit?.copy(others = names(e, "names"))
        "readme_refused" -> readmeEdit = edit?.takeIf { it.came != null }?.let { if (e.has("text")) it.copy(title = came.first, text = came.second, came = came, saving = false) else it.copy(saving = false) }
        "readme_saved" -> { readmeEdit = null; readmePage = e.text("page_id") }
        "readme_closed" -> readmeEdit = null
    }
}

// Pages to read instead of a timeline, as the desktop's readme.rs draws them.
@Composable
fun ReadmeScreen(shell: Shell, connection: ServerConnection, channel: Channel, beside: Boolean) {
    val c = colors
    var picked by remember(connection, channel.id) { mutableStateOf<String?>(null) }
    LaunchedEffect(connection.readmePage) {
        picked = connection.readmePage ?: return@LaunchedEffect
        connection.readmePage = null
    }
    DisposableEffect(connection, channel.id) { onDispose { if (connection.readmeEdit != null) connection.closeEditor() } }
    val book = connection.readme?.takeIf { it.conversationId == channel.id }
    val page = book?.pages?.firstOrNull { it.id == picked } ?: book?.pages?.firstOrNull()?.takeIf { !book.front }
    val over = page.takeIf { book?.front == true }
    val block = if (beside) Modifier else Modifier.clickable(remember { MutableInteractionSource() }, null) {}
    val tools = @Composable { shown: ReadmePage? -> if (book != null) ReadmeTools(shell, connection, book, shown) { picked = it } }
    Box(Modifier.fillMaxSize().clipToBounds()) {
        Column(Modifier.fillMaxSize().background(c.bg).then(block)) {
            val flat = page.takeIf { over == null }
            ChannelHeader(shell, connection, channel, beside, readme = { tools(flat) })
            when {
                book == null -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Spinner(c.muted) }
                flat != null -> key(flat.id) { Page(shell, connection, flat, beside) { picked = it } }
                book.pages.isEmpty() -> Column(Modifier.fillMaxWidth().padding(top = 96.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(space(4))) {
                    IconView(Icon.FileTextFill, 40.dp, c.muted)
                    Txt(tr("There are no pages here yet."), c.muted, 16.sp)
                    if (book.mayEdit) GrytButton(tr("Write the first page"), size = ButtonSize.Medium, icon = { IconView(Icon.PlusBold, 17.dp, c.onAccent) }) { connection.editPage(null) }
                }
                else -> Front(shell, book, channel, beside) { picked = it }
            }
        }
        SlidePage(over, { it.id }, { picked = null }, shell.bare) { p ->
            Column(Modifier.fillMaxSize().background(c.bg).then(block)) {
                book?.let { PageHeader(it, p, channel, { picked = null }) { tools(p) } }
                Page(shell, connection, p, beside) { picked = it }
            }
        }
        SlidePage(connection.readmeEdit, { it.pageId ?: "new" }, { leaveEditor(shell, connection) }, shell.bare) { ReadmeEditor(shell, connection, channel, it, beside) }
    }
}

private fun leaveEditor(shell: Shell, connection: ServerConnection) {
    val edit = connection.readmeEdit ?: return
    if (edit.came == null || edit.came == edit.title to edit.text) connection.closeEditor()
    else shell.sheet = Sheet(tr("Leave without saving?"), null, listOf(SheetOption(tr("Leave"), destructive = true) { connection.closeEditor() }))
}

@Composable
private fun RoundButton(icon: Icon, label: String, onClick: () -> Unit) {
    val c = colors
    Box(
        Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape).semantics { contentDescription = label }.clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { IconView(icon, 20.dp, c.text) }
}

@Composable
private fun PageHeader(book: ReadmeView, page: ReadmePage, channel: Channel, back: () -> Unit, tools: @Composable () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().underline(c).padding(WindowInsets.statusBars.asPaddingValues()).padding(top = space(1), bottom = space(2), start = space(2), end = space(4)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        RoundButton(Icon.CaretLeftBold, trf("Back to #{channel}", "channel" to channel.name), back)
        Row(Modifier.weight(1f).semantics(mergeDescendants = true) {}, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2.5f))) {
            Box(Modifier.size(32.dp).clip(RoundedCornerShape(10.dp)).background(c.surfaceRaised), contentAlignment = Alignment.Center) { IconView(glyph(page), 16.dp, c.muted) }
            Column(Modifier.weight(1f)) {
                Txt(page.title, c.text, 17.sp, weight = FontWeight.W700, oneLine = true)
                Txt(if (page.unpublished && book.mayEdit) tr("Unpublished changes") else "#${channel.name}", c.muted, 12.sp, oneLine = true)
            }
        }
        tools()
    }
}

private fun glyph(page: ReadmePage) = if (page.rules) Icon.ListChecksFill else Icon.FileTextFill

// Edit, and what the desktop has in its page settings and its list of pages.
@Composable
private fun ReadmeTools(shell: Shell, connection: ServerConnection, book: ReadmeView, page: ReadmePage?, go: (String?) -> Unit) {
    val c = colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) scope.launch {
            val file = withContext(Dispatchers.IO) { stage(context, uri, photo = true) } ?: return@launch shell.show(tr("Couldn’t read that picture"))
            file.json.put("type", "readme_banner").also { if (page != null) it.put("page_id", page.id) }.let(connection::ask)
        }
    }
    var settings by remember { mutableStateOf(false) }
    if (settings) ReadmeSettings(shell, connection, book, page) { settings = false }
    if (book.mayEdit && page != null) GrytButton(tr("Edit"), Tone.Neutral, size = ButtonSize.Small, icon = { IconView(Icon.PencilSimpleFill, 15.dp, c.text) }) { connection.editPage(page.id) }
    val list = if (book.pages.size > 1 && !book.front) book.pages.filter { it.id != page?.id }.map { SheetOption(it.title) { go(it.id) } } else emptyList()
    val change = if (!book.mayEdit || book.pages.isEmpty()) emptyList() else listOfNotNull(
        SheetOption(tr("New page")) { connection.editPage(null) },
        SheetOption(tr("Page settings")) { settings = true },
        SheetOption(tr("Move up")) { connection.readme("readme_move", "page_id" to page?.id, "up" to true) }.takeIf { page != null && book.pages.first().id != page.id },
        SheetOption(tr("Move down")) { connection.readme("readme_move", "page_id" to page?.id, "up" to false) }.takeIf { page != null && book.pages.last().id != page.id },
        SheetOption(tr("Change the banner")) { photo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
        SheetOption(tr("Remove the banner"), destructive = true) { connection.readme("readme_banner", "page_id" to page?.id) }.takeIf { (if (page == null) book.banner else page.banner) != null },
        SheetOption(tr("Delete the page"), destructive = true) {
            shell.sheet = Sheet(trf("Delete “{page}”?", "page" to page?.title.orEmpty()), tr("What it says goes with it. This can’t be undone."), listOf(SheetOption(tr("Delete the page"), destructive = true) { connection.readme("readme_delete", "page_id" to page?.id); go(null) }))
        }.takeIf { page != null },
    )
    if (list.isNotEmpty() || change.isNotEmpty()) RoundButton(Icon.DotsThreeVerticalBold, tr("Pages and banner")) { shell.sheet = Sheet(page?.title ?: tr("Pages"), null, list + change) }
}

@Composable
private fun ReadmeSettings(shell: Shell, connection: ServerConnection, book: ReadmeView, page: ReadmePage?, close: () -> Unit) {
    FloatingSheet(close) {
        Column(Modifier.padding(horizontal = space(4)).padding(bottom = space(4)), verticalArrangement = Arrangement.spacedBy(space(4))) {
            Txt(tr("Page settings"), colors.text, 18.sp, weight = FontWeight.W700)
            page?.settings?.let {
                SettingsSwitches(connection, it) { key, on -> connection.readme("readme_switch", "page_id" to page.id, "key" to key, "on" to on) }
                if (book.pages.size > 1) GrytButton(tr("Apply to all pages"), Tone.Neutral, Modifier.fillMaxWidth()) {
                    close()
                    shell.sheet = Sheet(tr("Give every page these settings?"), tr("Pages with their own choice lose it."), listOf(SheetOption(tr("Apply to all pages")) { connection.readme("readme_apply_all", "page_id" to page.id) }))
                }
            }
            book.settings?.let { SettingsSwitches(connection, it) { key, on -> connection.readme("readme_switch", "key" to key, "on" to on) } }
        }
    }
}

@Composable
private fun Banner(shell: Shell, banner: ReadmeBanner, height: Dp) {
    Box(Modifier.fillMaxWidth().height(height).clip(RoundedCornerShape(Radius.lg)).background(colors.surfaceRaised)) {
        if (banner.video) key(banner.url.substringBefore('?')) { BannerVideo(banner.url, Modifier.matchParentSize()) }
        else shell.movingImage(banner.url)?.let { Image(it, null, Modifier.matchParentSize(), contentScale = ContentScale.Crop) }
    }
}

@Composable
private fun Scroller(beside: Boolean, side: Dp, width: Dp, content: @Composable () -> Unit) {
    Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), contentAlignment = Alignment.TopCenter) {
        Column(
            Modifier.widthIn(max = width).fillMaxWidth().padding(horizontal = side).padding(top = space(5), bottom = space(10))
                .padding(WindowInsets.navigationBars.asPaddingValues()).padding(bottom = if (beside) Bar.space() else 0.dp),
        ) { content() }
    }
}

@Composable
private fun Front(shell: Shell, book: ReadmeView, channel: Channel, beside: Boolean, open: (String) -> Unit) {
    val c = colors
    val card = RoundedCornerShape(16.dp)
    Scroller(beside, space(4), 744.dp) {
        book.banner?.let { Banner(shell, it, 170.dp); Spacer(Modifier.height(space(6))) }
        Txt(channel.name, c.text, 34.sp, weight = FontWeight.W800, lineHeight = 40.sp)
        channel.description?.let { Txt(it.trim(), c.muted, 17.sp, Modifier.padding(top = space(2)), lineHeight = 25.sp) }
        Column(Modifier.padding(top = space(6)), verticalArrangement = Arrangement.spacedBy(space(3))) {
            for (page in book.pages) Row(
                Modifier.fillMaxWidth().clip(card).background(c.surface).border(1.dp, c.border, card).semantics(mergeDescendants = true) {}.clickable(role = Role.Button) { open(page.id) }.padding(space(4)),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Box(Modifier.size(32.dp, 22.dp), contentAlignment = Alignment.Center) { IconView(glyph(page), 22.dp, c.accentText) }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Txt(page.title, c.text, 17.sp, weight = FontWeight.W600, oneLine = true)
                    page.about?.let { Txt(it, c.muted, 14.sp, oneLine = true) }
                }
                if (page.must) UnreadPill(1)
                IconView(Icon.CaretRightBold, 16.dp, c.muted)
            }
        }
    }
}

@Composable
private fun Page(shell: Shell, connection: ServerConnection, page: ReadmePage, beside: Boolean, go: (String?) -> Unit) {
    val c = colors
    val links = shell.channelLinks(connection.server.host)
    val text = @Composable { m: ChatMessage, size: TextUnit -> MessageText(m, size, size * 1.45f, links = links, headings = 1.2f) }
    Scroller(beside, space(5), 720.dp) {
        page.banner?.let { Banner(shell, it, 140.dp); Spacer(Modifier.height(space(6))) }
        Txt(page.title, c.text, 30.sp, weight = FontWeight.W800, lineHeight = 36.sp)
        page.by?.let { Txt(it, c.muted, 14.sp, Modifier.padding(top = space(2))) }
        if (page.loading) Box(Modifier.fillMaxWidth().padding(space(10)), contentAlignment = Alignment.Center) { Spinner(c.muted) }
        Spacer(Modifier.height(space(5)))
        for (part in page.parts) {
            val m = part.message
            when {
                m == null -> Rules(part.rules, text)
                part.kind == "files" -> Box(Modifier.padding(bottom = space(2))) { Attachments(shell, m.files) }
                part.kind == "poll" -> m.poll?.let { p -> Box(Modifier.padding(vertical = space(2))) { PollCard(p) { connection.vote(m, it) } } }
                // A link with no card is written out.
                part.kind == "link" && m.links.isNotEmpty() && !(connection.linkCards.containsKey(m.links[0]) && connection.linkCards[m.links[0]] == null) ->
                    Box(Modifier.padding(vertical = space(2))) { LinkCards(shell, connection, m, false) }
                else -> text(m, 16.sp)
            }
        }
        if (page.must) Column(
            Modifier.padding(top = space(6)).fillMaxWidth().clip(RoundedCornerShape(Radius.lg)).background(c.accent.copy(alpha = 0.16f)).padding(space(4)),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Txt(tr("To use this server, you must agree to the rules."), c.text, 15.sp, lineHeight = 21.sp)
            GrytButton(tr("I agree"), modifier = Modifier.fillMaxWidth(), size = ButtonSize.Medium) { connection.readme("readme_agree", "page_id" to page.id) }
        }
        page.after?.let { Turn(page, it, go) }
    }
}

@Composable
private fun Rules(rules: List<Pair<ChatMessage, ChatMessage?>>, text: @Composable (ChatMessage, TextUnit) -> Unit) {
    val c = colors
    val card = RoundedCornerShape(16.dp)
    Column(Modifier.padding(vertical = space(2)), verticalArrangement = Arrangement.spacedBy(space(3))) {
        rules.forEachIndexed { n, (title, about) ->
            Row(Modifier.fillMaxWidth().clip(card).background(c.surface).border(1.dp, c.border, card).padding(space(4)), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Box(Modifier.size(40.dp).clip(CircleShape).background(c.accent.copy(alpha = 0.28f)), contentAlignment = Alignment.Center) { Txt("${n + 1}", c.text, 16.5.sp, weight = FontWeight.W800) }
                Column(Modifier.weight(1f).heightIn(min = 40.dp), verticalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterVertically)) {
                    text(title, 17.sp)
                    about?.let { text(it, 15.sp) }
                }
            }
        }
    }
}

@Composable
private fun Turn(page: ReadmePage, after: ReadmeTurn, go: (String?) -> Unit) {
    val c = colors
    Box(Modifier.padding(top = space(10)).fillMaxWidth().height(1.dp).background(c.border))
    Row(Modifier.fillMaxWidth().padding(top = space(5)), verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(space(4))) {
        val before = page.before
        if (before == null) Spacer(Modifier.weight(1f)) else Row(
            Modifier.weight(1f).heightIn(min = 44.dp).clickable(role = Role.Button) { go(before.id) }, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2)),
        ) {
            IconView(Icon.CaretLeftBold, 13.dp, c.muted)
            Txt(before.title, c.muted, 16.sp, oneLine = true)
        }
        Column(Modifier.weight(1.4f).clickable(role = Role.Button) { go(after.id) }, horizontalAlignment = Alignment.End) {
            Txt(if (page.last) tr("Back to") else tr("Next"), c.muted, 12.sp)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
                Txt(after.title, c.text, 20.sp, Modifier.weight(1f, fill = false), weight = FontWeight.W700, oneLine = true)
                IconView(Icon.CaretRightBold, 16.dp, c.accentText)
            }
        }
    }
}

// Puts a picture or a file in the page, where the caret is.
@Composable
private fun PageFiles(shell: Shell, connection: ServerConnection, busy: Boolean) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val take = { uris: List<android.net.Uri>, photo: Boolean ->
        scope.launch {
            for (uri in uris) {
                val file = withContext(Dispatchers.IO) { stage(context, uri, photo) }
                if (file == null) { shell.show(tr("Couldn’t read that file.")); continue }
                connection.readmeEdit = connection.readmeEdit?.let { it.copy(uploading = it.uploading + 1) }
                connection.ask(file.json.put("type", "readme_file"))
            }
        }
        Unit
    }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(10)) { take(it, true) }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { take(it, false) }
    Box(Modifier.size(48.dp).semantics { contentDescription = tr("Add a picture or a file") }.clickable(role = Role.Button) {
        shell.sheet = Sheet(tr("Add a picture or a file"), null, listOf(
            SheetOption(tr("Photos")) { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
            SheetOption(tr("Files")) { files.launch(arrayOf("*/*")) },
        ))
    }, contentAlignment = Alignment.Center) { if (busy) Spinner(colors.muted) else IconView(Icon.ImageFill, 22.dp, colors.muted) }
}

@Composable
private fun ReadmeEditor(shell: Shell, connection: ServerConnection, channel: Channel, edit: ReadmeEdit, beside: Boolean) {
    val c = colors
    Column(
        Modifier.fillMaxSize().background(c.bg).clickable(remember { MutableInteractionSource() }, null) {}
            .padding(WindowInsets.navigationBars.union(WindowInsets.ime).asPaddingValues()).padding(bottom = if (beside) Bar.space() else 0.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().underline(c).padding(WindowInsets.statusBars.asPaddingValues()).padding(horizontal = space(4), vertical = space(2)),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2)),
        ) {
            GrytButton(tr("Cancel"), Tone.Neutral, size = ButtonSize.Small) { leaveEditor(shell, connection) }
            Txt(if (edit.pageId == null) tr("New page") else tr("Edit page"), c.text, 17.sp, Modifier.weight(1f), weight = FontWeight.W700, align = TextAlign.Center, oneLine = true)
            GrytButton(if (edit.saving) tr("Saving…") else tr("Save"), size = ButtonSize.Small) {
                if (edit.came != null && !edit.saving) {
                    connection.readmeEdit = edit.copy(saving = true)
                    connection.readme("readme_save", "title" to edit.title, "text" to edit.text, "rules" to edit.rules)
                }
            }
        }
        if (edit.came == null) return@Column Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { Spinner(c.muted) }
        if (edit.others.isNotEmpty()) {
            val who = android.icu.text.ListFormatter.getInstance(java.util.Locale.getDefault()).format(edit.others)
            Txt(trn(edit.others.size, "{names} is editing too", "{names} are editing too", "names" to who), c.muted, 13.sp, Modifier.fillMaxWidth().padding(top = 10.dp), align = TextAlign.Center)
        }
        BasicTextField(
            edit.title, { t -> connection.readmeEdit = connection.readmeEdit?.copy(title = t) },
            Modifier.fillMaxWidth().keepsDrags().padding(horizontal = space(5), vertical = 14.dp).semantics { contentDescription = tr("Title") },
            textStyle = TextStyle(color = c.text, fontSize = 24.sp, fontFamily = Atkinson, fontWeight = FontWeight.W800), singleLine = true, cursorBrush = SolidColor(c.accent),
            decorationBox = { inner -> Box { if (edit.title.isEmpty()) Txt(tr("Title"), c.muted, 24.sp, weight = FontWeight.W800); inner() } },
        )
        if (edit.mayChangeKind) Row(Modifier.padding(horizontal = space(5)).padding(bottom = space(3)), horizontalArrangement = Arrangement.spacedBy(space(2))) {
            for ((rules, label) in listOf(false to tr("Page"), true to tr("Rules"))) GrytButton(label, if (edit.rules == rules) Tone.Primary else Tone.Neutral, size = ButtonSize.Small) {
                // Each numbered line of a rules page is one rule.
                connection.readmeEdit = edit.copy(rules = rules, text = if (rules && edit.text.isEmpty()) "1. " else edit.text)
            }
        }
        val field = rememberEditor(connection, channel.id, "readme ${edit.pageId}", edit.text) { t -> connection.readmeEdit = connection.readmeEdit?.copy(text = t) }
        BasicTextField(
            field.value, field.change, Modifier.weight(1f).fillMaxWidth().keepsDrags().padding(horizontal = space(5)).semantics { contentDescription = tr("Page text") },
            textStyle = TextStyle(color = c.text, fontSize = 16.sp, lineHeight = 23.sp, fontFamily = Atkinson), cursorBrush = SolidColor(c.accent),
        )
        LaunchedEffect(edit.mark) {
            val mark = edit.mark ?: return@LaunchedEffect
            connection.readmeEdit = connection.readmeEdit?.copy(mark = null)
            val (text, at) = field.value.text to field.value.selection.end
            val put = (if (at == 0 || text[at - 1] == '\n') "" else "\n") + mark + "\n"
            field.change(TextFieldValue(text.take(at) + put + text.drop(at), TextRange(at + put.length)))
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.border))
        Row(verticalAlignment = Alignment.CenterVertically) {
            PageFiles(shell, connection, edit.uploading > 0)
            EditorTools(field, connection, channel.id, true)
        }
    }
}
