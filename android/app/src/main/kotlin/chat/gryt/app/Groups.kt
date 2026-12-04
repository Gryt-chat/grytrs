package chat.gryt.app

import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

@Composable
fun NewGroupForm(shell: Shell, back: () -> Unit) {
    val conn = shell.connection ?: return
    val picked = remember { mutableStateListOf<String>() }
    var query by remember { mutableStateOf("") }
    var before by remember { mutableStateOf<Set<String>?>(null) }
    var made by remember { mutableStateOf<String?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    val group = made?.let { id -> conn.conversations.firstOrNull { it.id == id } }
    if (group != null) return NameStep(shell, conn, group)
    val c = colors
    LaunchedEffect(conn.conversations, before) {
        val was = before ?: return@LaunchedEffect
        conn.conversations.firstOrNull { it.kind == "group" && it.id !in was && it.members.map { m -> m.id }.toSet() == picked.toSet() }?.let {
            before = null
            made = it.id
        }
    }
    LaunchedEffect(before) {
        if (before == null) return@LaunchedEffect
        delay(10_000)
        before = null
        problem = "The server didn’t answer. Try again in a moment."
    }
    val needle = query.trim().lowercase()
    val people = conn.members.filter { conn.me != null && it.id != conn.me && conn.reachable?.contains(it.id) != false }
        .sortedBy { it.name.lowercase() }.filter { needle.isEmpty() || it.name.lowercase().contains(needle) }
    SheetTitle(shell, "New group")
    Txt("Pick two or more people.", c.muted, 14.sp)
    SearchField(query, "Search people") { query = it }
    LazyColumn(Modifier.fillMaxWidth().heightIn(max = 300.dp)) {
        if (people.isEmpty()) item { Txt("There’s nobody else on this server yet.", c.muted, 13.sp, Modifier.padding(vertical = space(2))) }
        items(people, key = { it.id }) { member ->
            val on = member.id in picked
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md)).semantics(mergeDescendants = true) { contentDescription = member.name; selected = on }
                    .clickable(role = Role.Checkbox) { if (on) picked.remove(member.id) else picked.add(member.id) }.padding(space(2)),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(space(3)),
            ) {
                Avatar(24.dp, picture = shell.image(member.picture))
                Txt(member.name, c.text, 15.sp, Modifier.weight(1f), oneLine = true)
                Box(Modifier.size(20.dp).clip(CircleShape).border(2.dp, if (on) c.accent else c.border, CircleShape).padding(5.dp).clip(CircleShape).background(if (on) c.accent else Color.Transparent))
            }
        }
    }
    if (picked.size == 1) Txt("Pick one more. With only two of you, it’s a direct message.", c.muted, 12.sp)
    problem?.let { Txt(it, c.danger, 13.sp) }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(space(2), Alignment.End)) {
        GrytButton("Back", Tone.Ghost, size = ButtonSize.Medium) { back() }
        GrytButton(if (before == null) "Create group" else "Creating…", size = ButtonSize.Medium) {
            when {
                before != null -> {}
                picked.size < 2 -> shell.show("Pick two or more people.")
                else -> {
                    problem = null
                    before = conn.conversations.map { it.id }.toSet()
                    conn.createGroup(picked.toList())
                }
            }
        }
    }
}

@Composable
private fun NameStep(shell: Shell, conn: ServerConnection, group: Conversation) {
    var name by remember { mutableStateOf("") }
    SheetTitle(shell, "Name it")
    Txt("Optional, and you can change it later in Group settings.", colors.muted, 14.sp)
    NameField(name, group.title) { name = it }
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
        GrytButton("Done", size = ButtonSize.Medium) {
            name.trim().takeIf { it.isNotEmpty() }?.let { conn.renameGroup(group.id, it) }
            shell.newMessageOpen = false
            shell.openDm = DmTarget(conn.server.host, group.id)
        }
    }
}

@Composable
private fun SheetTitle(shell: Shell, title: String, close: () -> Unit = { shell.newMessageOpen = false }) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Txt(title, colors.text, 21.sp, Modifier.weight(1f), weight = FontWeight.W700)
        Box(Modifier.size(34.dp).semantics { contentDescription = "Close" }.clickable(role = Role.Button, onClick = close), contentAlignment = Alignment.Center) {
            IconView(Icon.XBold, 18.dp, colors.muted)
        }
    }
}

@Composable
private fun NameField(value: String, placeholder: String, onChange: (String) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Txt("Name", c.text, 14.sp, weight = FontWeight.W700)
        BasicTextField(
            value,
            onChange,
            Modifier.fillMaxWidth().heightIn(min = 40.dp).clip(shape).background(c.surface).border(1.dp, c.border, shape).semantics { contentDescription = "Name" },
            textStyle = TextStyle(color = c.text, fontSize = 15.sp, fontFamily = Atkinson),
            singleLine = true,
            cursorBrush = SolidColor(c.accent),
            decorationBox = { inner ->
                Box(Modifier.padding(horizontal = space(3), vertical = 10.dp)) {
                    if (value.isEmpty()) Txt(placeholder, c.muted, 15.sp, oneLine = true)
                    inner()
                }
            },
        )
    }
}

@Composable
fun GroupSettingsSheet(shell: Shell, conn: ServerConnection, group: Conversation) {
    val c = colors
    var name by remember(group.id) { mutableStateOf(group.name.orEmpty()) }
    val done = {
        val trimmed = name.trim()
        if (trimmed != group.name.orEmpty()) conn.renameGroup(group.id, trimmed.ifEmpty { null })
        shell.groupSettings = null
    }
    BackHandler { done() }
    val card = RoundedCornerShape(26.dp)
    Column(
        Modifier.fillMaxSize().background(Scrim).clickable(remember { MutableInteractionSource() }, null) { done() }
            .padding(WindowInsets.systemBars.union(WindowInsets.ime).asPaddingValues()).padding(space(3.5f)),
        verticalArrangement = Arrangement.Bottom,
    ) {
        Column(
            Modifier.fillMaxWidth().clip(card).background(c.surface).border(1.dp, c.border, card)
                .clickable(remember { MutableInteractionSource() }, null) {}.padding(space(5)),
            verticalArrangement = Arrangement.spacedBy(space(3)),
        ) {
            SheetTitle(shell, "Group settings") { done() }
            Txt("Anybody here can rename it or add people. Nobody can remove anybody else.", c.muted, 14.sp)
            NameField(name, group.title) { name = it }
            Txt("Add people", c.text, 14.sp, weight = FontWeight.W700)
            LazyColumn(Modifier.fillMaxWidth().heightIn(max = 240.dp)) {
                items(conn.members.filter { it.id != conn.me }.sortedBy { it.name.lowercase() }, key = { it.id }) { member ->
                    val inside = group.members.any { it.id == member.id }
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md))
                            .semantics(mergeDescendants = true) { contentDescription = if (inside) "${member.name}, already in" else "Add ${member.name}" }
                            .clickable(role = Role.Button) { if (!inside) conn.addToGroup(group.id, member.id) }.padding(space(2)),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(space(3)),
                    ) {
                        Avatar(24.dp, picture = shell.image(member.picture))
                        Txt(member.name, c.text, 15.sp, Modifier.weight(1f), oneLine = true)
                        if (inside) Txt("Already in", c.muted, 12.sp)
                    }
                }
            }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                GrytButton("Leave group", Tone.Ghost, size = ButtonSize.Medium) {
                    shell.sheet = Sheet("Leave ${group.title}?", null, listOf(SheetOption("Leave group", destructive = true) {
                        conn.leaveGroup(group.id)
                        shell.groupSettings = null
                        shell.openDm = null
                    }))
                }
                Spacer(Modifier.weight(1f))
                GrytButton("Done", size = ButtonSize.Medium) { done() }
            }
        }
    }
}
