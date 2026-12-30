package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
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
import chat.gryt.core.tr
import chat.gryt.core.trf
import kotlinx.coroutines.delay

@Composable
private fun SheetTitle(shell: Shell, title: String, close: () -> Unit = { shell.newMessageOpen = false }) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Txt(title, colors.text, 21.sp, Modifier.weight(1f), weight = FontWeight.W700)
        Box(Modifier.size(34.dp).semantics { contentDescription = tr("Close") }.clickable(role = Role.Button, onClick = close), contentAlignment = Alignment.Center) {
            IconView(Icon.XBold, 18.dp, colors.muted)
        }
    }
}

@Composable
private fun NameField(value: String, placeholder: String, onChange: (String) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Txt(tr("Name"), c.text, 14.sp, weight = FontWeight.W700)
        BasicTextField(
            value,
            onChange,
            Modifier.fillMaxWidth().heightIn(min = 40.dp).clip(shape).background(c.surface).border(1.dp, c.border, shape).semantics { contentDescription = tr("Name") },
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
    BottomSheet(done, 0.72f) {
        Column(Modifier.padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(space(3))) {
            SheetTitle(shell, tr("Group settings")) { done() }
            Txt(tr("Anybody here can rename it or add people. Nobody can remove anybody else."), c.muted, 14.sp)
            NameField(name, group.title) { name = it }
            Txt(tr("Add people"), c.text, 14.sp, weight = FontWeight.W700)
            LazyColumn(Modifier.fillMaxWidth().weight(1f)) {
                items(conn.members.filter { it.id != conn.me }.sortedBy { it.name.lowercase() }, key = { it.id }) { member ->
                    val inside = group.members.any { it.id == member.id }
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md))
                            .semantics(mergeDescendants = true) { contentDescription = if (inside) trf("{name}, already in", "name" to member.name) else trf("Add {name}", "name" to member.name) }
                            .clickable(role = Role.Button) { if (!inside) conn.addToGroup(group.id, member.id) }.padding(space(2)),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(space(3)),
                    ) {
                        Avatar(24.dp, picture = shell.image(member.picture, FACE))
                        Txt(member.name, c.text, 15.sp, Modifier.weight(1f), oneLine = true)
                        if (inside) Txt(tr("Already in"), c.muted, 12.sp)
                    }
                }
            }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                GrytButton(tr("Leave group"), Tone.Ghost, size = ButtonSize.Medium) {
                    shell.sheet = Sheet(trf("Leave {title}?", "title" to group.title), null, listOf(SheetOption(tr("Leave group"), destructive = true) {
                        conn.leaveGroup(group.id)
                        shell.groupSettings = null
                        shell.openDm = null
                    }))
                }
                Spacer(Modifier.weight(1f))
                GrytButton(tr("Done"), size = ButtonSize.Medium) { done() }
            }
        }
    }
}
