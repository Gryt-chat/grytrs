package chat.gryt.app

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import kotlinx.coroutines.delay

@Composable
fun Page(title: String, back: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val c = colors
    Column(Modifier.fillMaxSize().background(c.bg).clickable(remember { MutableInteractionSource() }, null) {}.padding(WindowInsets.systemBars.union(WindowInsets.ime).asPaddingValues())) {
        Box(Modifier.fillMaxWidth().padding(horizontal = space(4), vertical = space(1.5f)), contentAlignment = Alignment.Center) {
            Txt(title, c.text, 18.sp, Modifier.semantics { heading() }, weight = FontWeight.W700)
            Box(
                Modifier.align(Alignment.CenterStart).size(44.dp).clip(CircleShape).background(c.surface).border(1.dp, c.border, CircleShape).semantics { contentDescription = tr("Back") }.clickable(role = Role.Button, onClick = back),
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.CaretLeftBold, 20.dp, c.text) }
        }
        content()
    }
}

@Composable
fun PickMark(on: Boolean) {
    val c = colors
    Box(Modifier.size(26.dp).clip(CircleShape).then(if (on) Modifier.background(c.accent) else Modifier.border(2.dp, c.muted, CircleShape)), contentAlignment = Alignment.Center) {
        if (on) IconView(Icon.CheckBold, 14.dp, c.onAccent)
    }
}

@Composable
fun NewMessageScreen(shell: Shell) {
    var group by remember { mutableStateOf(false) }
    var settled by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        shell.askReachable()
        delay(3000)
        settled = true
    }
    val focus = LocalFocusManager.current
    Picking(shell, settled) { focus.clearFocus(); group = true }
    SlidePage(Unit.takeIf { group }, { it }, { group = false }, shell.bare) { NewGroupScreen(shell) { group = false } }
}

@Composable
private fun Picking(shell: Shell, settled: Boolean, group: () -> Unit) {
    val c = colors
    var query by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { delay(250); focus.requestFocus() }
    val answered = settled || shell.connections.values.filter { it.status == ConnectionStatus.Ready }.all { it.reachable != null }
    val needle = query.trim().lowercase()
    val all = if (answered) shell.people() else emptyList()
    val people = all.filter { needle.isEmpty() || it.name.lowercase().contains(needle) || shell.serverName(it.host).lowercase().contains(needle) }
    Page(tr("New message"), { shell.newMessageOpen = false }) {
        Row(Modifier.fillMaxWidth().height(52.dp).padding(horizontal = space(4)), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
            Txt(tr("To:"), c.muted, 17.sp)
            BasicTextField(
                query, { query = it }, Modifier.weight(1f).focusRequester(focus).semantics { contentDescription = tr("To") }, singleLine = true,
                textStyle = TextStyle(color = c.text, fontSize = 17.sp, fontFamily = Atkinson), cursorBrush = SolidColor(c.accent),
                decorationBox = { inner -> Box { if (query.isEmpty()) Txt(tr("Search"), c.muted, 17.sp); inner() } },
            )
        }
        LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(bottom = space(6))) {
            if (needle.isEmpty()) item {
                Row(
                    Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = group).padding(horizontal = space(4), vertical = 9.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    Box(Modifier.size(46.dp).background(c.text.copy(alpha = 0.07f), CircleShape), contentAlignment = Alignment.Center) { IconView(Icon.UsersThreeFill, 24.dp, c.text) }
                    Txt(tr("Group chat"), c.text, 16.sp, Modifier.weight(1f), weight = FontWeight.W600)
                    IconView(Icon.CaretRightBold, 16.dp, c.muted)
                }
            }
            if (needle.isEmpty() && people.isNotEmpty()) item { ListTitle(tr("Suggested")) }
            if (people.isEmpty()) item {
                val others = shell.connections.values.any { conn -> conn.members.any { it.id != conn.me } }
                val text = when {
                    !answered -> tr("Finding people…")
                    all.isNotEmpty() -> trf("Nobody matches “{query}”.", "query" to query)
                    others -> tr("Nobody on your servers takes messages from you yet. Add them as a friend first.")
                    else -> tr("There’s nobody else on your servers yet.")
                }
                Txt(text, c.muted, 14.sp, Modifier.padding(space(4)))
            }
            items(people, key = { it.key }) { p -> WithServerEmoji(shell, p.connection) { PersonRow(shell, p) { shell.newMessageOpen = false; p.connection.startDm(p.id) } } }
        }
    }
}

// A group lives on one server, so the first pick leaves only the people on that one.
@Composable
private fun NewGroupScreen(shell: Shell, back: () -> Unit) {
    val c = colors
    var name by remember { mutableStateOf("") }
    var query by remember { mutableStateOf("") }
    val picked = remember { mutableStateListOf<PersonPick>() }
    var before by remember { mutableStateOf<Set<String>?>(null) }
    val conn = picked.firstOrNull()?.connection
    val drop = { p: PersonPick -> if (before == null) picked.removeAll { it.key == p.key } }
    LaunchedEffect(conn?.conversations, before) {
        val was = before ?: return@LaunchedEffect
        val made = conn?.conversations?.firstOrNull { it.kind == "group" && it.id !in was && it.members.map { m -> m.id }.toSet() == picked.map { p -> p.id }.toSet() } ?: return@LaunchedEffect
        before = null
        name.trim().takeIf { it.isNotEmpty() }?.let { conn.renameGroup(made.id, it) }
        shell.newMessageOpen = false
        shell.openDm = DmTarget(conn.server.host, made.id)
    }
    LaunchedEffect(before) {
        if (before == null) return@LaunchedEffect
        delay(10_000)
        before = null
        shell.show(tr("The server didn’t answer"), tr("Try again in a moment."))
    }
    val needle = query.trim().lowercase()
    val people = shell.people().filter { (picked.isEmpty() || it.host == picked[0].host) && (needle.isEmpty() || it.name.lowercase().contains(needle)) }
    Page(tr("New group chat"), back) {
        val shape = RoundedCornerShape(16.dp)
        BasicTextField(
            name, { name = it }, Modifier.fillMaxWidth().padding(horizontal = space(4), vertical = space(3)).semantics { contentDescription = tr("Group name") }, singleLine = true,
            textStyle = TextStyle(color = c.text, fontSize = 17.sp, fontFamily = Atkinson), cursorBrush = SolidColor(c.accent),
            decorationBox = { inner -> Box(Modifier.fillMaxWidth().height(56.dp).border(1.dp, c.border, shape).padding(horizontal = 18.dp), contentAlignment = Alignment.CenterStart) { if (name.isEmpty()) Txt(tr("Group name (optional)"), c.muted, 17.sp); inner() } },
        )
        SearchPill(query, tr("Search"), Modifier.padding(horizontal = space(4)).padding(bottom = space(2))) { query = it }
        AnimatedVisibility(picked.isNotEmpty()) {
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = space(4), vertical = space(2)), horizontalArrangement = Arrangement.spacedBy(18.dp)) { picked.forEach { p -> Chosen(shell, p) { drop(p) } } }
        }
        LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(bottom = space(6))) {
            if (people.isEmpty()) item { Txt(if (needle.isEmpty()) tr("There’s nobody to add yet.") else trf("Nobody matches “{query}”.", "query" to query), c.muted, 14.sp, Modifier.padding(space(4))) }
            else if (needle.isEmpty()) item { ListTitle(tr("Suggested")) }
            items(people, key = { it.key }) { p ->
                val on = picked.any { it.key == p.key }
                WithServerEmoji(shell, p.connection) { PersonRow(shell, p, on) { if (on) drop(p) else picked.add(p) } }
            }
        }
        if (picked.isNotEmpty()) GrytButton(if (before == null) tr("Create chat") else tr("Creating…"), modifier = Modifier.fillMaxWidth().padding(horizontal = space(4), vertical = 10.dp)) {
            when {
                before != null || conn == null -> {}
                picked.size < 2 -> shell.show(tr("Pick one more"), tr("With only two of you, it’s a direct message."))
                else -> {
                    before = conn.conversations.map { it.id }.toSet()
                    conn.createGroup(picked.map { it.id })
                }
            }
        }
    }
}

@Composable
private fun Chosen(shell: Shell, p: PersonPick, drop: () -> Unit) {
    val c = colors
    Column(
        Modifier.clickable(remember { MutableInteractionSource() }, null, role = Role.Button, onClick = drop).semantics(mergeDescendants = true) { contentDescription = trf("Remove {name}", "name" to p.name) },
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Box {
            Avatar(68.dp, picture = shell.picture(p.connection, p.id))
            Box(Modifier.align(Alignment.TopEnd).offset(x = 4.dp, y = (-4).dp).background(c.bg, CircleShape).padding(2.dp).size(22.dp).background(c.text, CircleShape), contentAlignment = Alignment.Center) { IconView(Icon.XBold, 12.dp, c.bg) }
        }
        Txt(p.name, c.text, 13.sp, Modifier.widthIn(max = 76.dp), oneLine = true)
    }
}
