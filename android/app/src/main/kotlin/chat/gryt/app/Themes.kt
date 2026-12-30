package chat.gryt.app

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.msg
import chat.gryt.core.tr
import chat.gryt.core.trf

@Composable
fun ThemeScreen(shell: Shell) {
    val c = colors
    val active = shell.themeId ?: "preset:gryt"
    var open by remember { mutableStateOf(emptySet<String>()) }
    // The chat themes with a picture. The ones that are only colours are in the lists below already.
    val painted = shell.dmThemes.filter { s -> s.themes.all { it.light.art } }
    LaunchedEffect(Unit) { shell.loadDmThemes() }
    LaunchedEffect(shell.themePresets, shell.dmThemes) {
        if (open.isEmpty()) (if (active.startsWith(ART)) painted.firstOrNull { s -> s.themes.any { ART + it.id == active } }?.title else if (shell.yourThemes.any { it.id == active }) YOURS else shell.themePresets.firstOrNull { g -> g.themes.any { it.id == active } }?.name)?.let { open = setOf(it) }
    }
    val context = LocalContext.current
    Column(Modifier.fillMaxSize().background(c.bg)) {
        YouHeader(tr("Theme")) { shell.youPage = null }
        val groups = shell.themePresets + listOfNotNull(shell.yourThemes.takeIf { it.isNotEmpty() }?.let { ThemeCollection(YOURS, tr("Imported from a link."), it) })
        val apart = Modifier.padding(top = space(4))
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(space(4))) {
            item { Txt(tr("Every palette Gryt ships, plus anything imported from a link. Pick one to use it right away."), c.muted, 15.sp, lineHeight = 21.sp) }
            painted.forEach { group ->
                val shown = group.title in open
                item { Box(apart) { CollectionLabel(group.title, group.note.orEmpty(), group.themes.map { it.look().tokens["accent"] }, shown) { open = if (shown) open - group.title else open + group.title } } }
                if (shown) items(group.themes.chunked(3)) { row ->
                    Box(Modifier.padding(top = space(1), bottom = space(3))) { TileRow {
                        row.forEach { Tile(shell, it.name, it.look(), ART + it.id == active, Modifier.weight(1f)) { shell.pickTheme(ART + it.id) } }
                        repeat(3 - row.size) { Spacer(Modifier.weight(1f)) }
                    } }
                }
            }
            groups.forEach { group ->
                val shown = group.name in open
                val yours = group.name == YOURS
                item { Box(apart) { CollectionLabel(if (yours) tr(YOURS) else group.name, group.note, group.themes.map { it.accent }, shown) { open = if (shown) open - group.name else open + group.name } } }
                if (shown) items(group.themes) { entry ->
                    Box(Modifier.padding(top = space(1))) {
                        ThemeRow(
                            entry, entry.id == active,
                            copy = entry.link?.takeIf { yours }?.let { link -> { shell.copyThemeLink(link) } },
                            delete = if (yours) { -> shell.sheet = Sheet(trf("Delete {name}?", "name" to entry.name), tr("It's only on this phone. Import it again from the link it came from, if you kept it."), listOf(SheetOption(tr("Delete"), destructive = true) { shell.deleteTheme(entry.id) })) } else null,
                        ) { shell.pickTheme(entry.id) }
                    }
                }
            }
            item { Row(apart, horizontalArrangement = Arrangement.spacedBy(space(3)), verticalAlignment = Alignment.CenterVertically) {
                GrytButton(tr("Import a theme"), size = ButtonSize.Small, icon = { IconView(Icon.UploadSimpleFill, 15.dp, c.onAccent) }) { shell.importingTheme = true }
                BasicText(
                    tr("Make one"),
                    Modifier.clickable(role = Role.Button) { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(GENERATOR))) },
                    style = TextStyle(color = c.accent, fontSize = 13.sp, fontWeight = FontWeight.W600, fontFamily = Atkinson, textDecoration = TextDecoration.Underline),
                )
            } }
            item { GrytButton(tr("Edit colours"), Tone.Neutral, apart, ButtonSize.Small, icon = { IconView(Icon.PaletteFill, 15.dp, c.text) }) { shell.youPage = YouPage.ThemeEditor } }
            item { Spacer(apart.height(Bar.space())) }
        }
    }
}

@Composable
private fun CollectionLabel(name: String, note: String, accents: List<Color?>, open: Boolean, onClick: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().semantics(mergeDescendants = true) { stateDescription = if (open) tr("Open") else tr("Closed") }
            .clickable(role = Role.Button, onClick = onClick).padding(vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(space(2)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
            Txt(name, c.text, 15.sp, weight = FontWeight.W600)
            Txt(note, c.muted, 12.sp, oneLine = !open)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(space(1))) {
            accents.take(4).forEach { Dot(it, 10) }
        }
        Txt("${accents.size}", c.muted, 12.sp)
        IconView(Icon.CaretDownBold, 12.dp, c.muted, Modifier.rotate(if (open) 180f else 0f))
    }
}

@Composable
private fun ThemeRow(entry: ThemeEntry, active: Boolean, copy: (() -> Unit)? = null, delete: (() -> Unit)? = null, onClick: () -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Row(
        Modifier.fillMaxWidth().clip(shape).background(if (active) c.surfaceRaised else Color.Transparent).border(1.dp, if (active) c.accent else c.border, shape)
            .padding(end = if (copy == null && delete == null) 0.dp else space(2)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        PickRow(entry, active, Modifier.weight(1f), onClick)
        copy?.let { RowAction(Icon.LinkFill, trf("Copy a link to {name}", "name" to entry.name), it) }
        delete?.let { RowAction(Icon.TrashSimpleFill, trf("Delete {name}", "name" to entry.name), it) }
    }
}

@Composable
private fun RowAction(icon: Icon, label: String, onClick: () -> Unit) {
    Box(Modifier.size(36.dp).clip(CircleShape).semantics { contentDescription = label }.clickable(role = Role.Button, onClick = onClick), contentAlignment = Alignment.Center) {
        IconView(icon, 18.dp, colors.muted)
    }
}

@Composable
private fun PickRow(entry: ThemeEntry, active: Boolean, modifier: Modifier, onClick: () -> Unit) {
    val c = colors
    Row(
        modifier.semantics(mergeDescendants = true) { selected = active; contentDescription = "${entry.name}. ${entry.note}" }
            .clickable(role = Role.Button, onClick = onClick).padding(horizontal = space(3), vertical = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(space(3)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Dot(entry.accent, 28)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(1.dp)) {
            Txt(entry.name, c.text, 15.sp, weight = if (active) FontWeight.W600 else FontWeight.W500)
            Txt(entry.source?.let { "${entry.note} · $it" } ?: entry.note, c.muted, 12.sp, oneLine = true)
        }
        if (active) IconView(Icon.CheckCircleFill, 20.dp, c.accent) else Spacer(Modifier.size(20.dp))
    }
}

@Composable
private fun Dot(color: Color?, size: Int) {
    Box(Modifier.size(size.dp).clip(CircleShape).background(color ?: Color.Gray).border(1.dp, colors.border, CircleShape))
}

private val YOURS = msg("Yours")
private const val ART = "art:"
private const val GENERATOR = "https://ui.gryt.chat/theme/generator"

@Composable
fun ThemeImportSheet(shell: Shell) {
    val c = colors
    var input by remember { mutableStateOf("") }
    var name by remember { mutableStateOf("") }
    val reading = shell.themeReading
    LaunchedEffect(reading) { reading?.name?.let { name = it } }
    DisposableEffect(Unit) { onDispose { shell.themeReading = null } }
    BottomSheet({ shell.importingTheme = false }) {
        Column(Modifier.padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(space(3.5f))) {
            Txt(tr("Import a theme"), c.text, 21.sp, weight = FontWeight.W700)
            Txt(tr("Paste a link from the theme generator, or the JSON it exports."), c.muted, 14.sp)
            ImportField(input, "https://ui.gryt.chat/theme/generator?accent=…", tr("Theme link or JSON"), multiline = true) {
                input = it
                shell.themeReading = null
            }
            GrytButton(tr("Read it"), Tone.Neutral, size = ButtonSize.Small) { shell.readTheme(input) }
            reading?.error?.let { Txt(it, c.dangerText, 13.sp) }
            if (reading != null && reading.error == null) {
                Row(Modifier.fillMaxWidth().height(28.dp).clip(RoundedCornerShape(Radius.md)), horizontalArrangement = Arrangement.spacedBy(space(1))) {
                    reading.swatches.forEach { Box(Modifier.weight(1f).fillMaxHeight().background(it ?: Color.Gray)) }
                }
                Txt(tr("Name"), c.muted, 13.sp, weight = FontWeight.W600)
                ImportField(name, tr("Imported theme"), tr("Name")) { name = it }
                GrytButton(tr("Save and use it"), modifier = Modifier.fillMaxWidth()) { shell.saveTheme(input, name) }
            }
            GrytButton(tr("Cancel"), Tone.Ghost, size = ButtonSize.Small) { shell.importingTheme = false }
        }
    }
}

@Composable
fun ImportField(value: String, placeholder: String, label: String, multiline: Boolean = false, onChange: (String) -> Unit) {
    val c = colors
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(Radius.md)
    BasicTextField(
        value,
        onChange,
        Modifier.fillMaxWidth().heightIn(min = if (multiline) 84.dp else 40.dp).onFocusChanged { focused = it.isFocused }
            .clip(shape).background(c.surface).border(1.dp, if (focused) c.accent else c.border, shape).semantics { contentDescription = label },
        textStyle = TextStyle(color = c.text, fontSize = 14.sp, fontFamily = Atkinson),
        singleLine = !multiline,
        cursorBrush = SolidColor(c.accent),
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = if (multiline) KeyboardType.Uri else KeyboardType.Text),
        decorationBox = { inner ->
            Box(Modifier.padding(horizontal = 12.dp, vertical = 10.dp)) {
                if (value.isEmpty()) Txt(placeholder, c.muted, 14.sp)
                inner()
            }
        },
    )
}
