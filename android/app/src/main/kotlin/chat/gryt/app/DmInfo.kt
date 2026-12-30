package chat.gryt.app

import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.msg
import chat.gryt.core.tr
import chat.gryt.core.trf
import chat.gryt.core.trn

private val STATUS = mapOf("in_voice" to msg("In Voice"), "online" to msg("Online"), "afk" to msg("AFK"), "offline" to msg("Offline"))
private val LEVEL = mapOf("all" to msg("Everything"), "mentions" to msg("Only mentions"), "none" to msg("Muted"))

// Tapping a conversation's header: who it's with, what's pinned and the pictures shared in it.
@Composable
fun DmInfoSheet(shell: Shell, connection: ServerConnection, conversation: Conversation, onClose: () -> Unit, onPick: (String) -> Unit) {
    val c = colors
    val group = conversation.kind == "group"
    val editGroup = { onClose(); shell.groupSettings = DmTarget(connection.server.host, conversation.id) }
    LaunchedEffect(conversation.id) { if (!group) connection.askDmPictures(conversation.id) }
    BottomSheet(onClose, 0.82f) {
        BoxWithConstraints(Modifier.weight(1f)) {
            val side = (maxWidth - 32.dp - 12.dp) / 3
            val cardWidth = maxWidth - 32.dp
            Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 40.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
                val member = connection.member(conversation.other?.id).takeIf { !group }
                if (member != null) Box(Modifier.clickable(remember { MutableInteractionSource() }, null, onClickLabel = tr("Actions"), role = Role.Button) { shell.openMember(member, connection) }) { MemberCard(shell, member, connection, cardWidth) }
                else Column(Modifier.fillMaxWidth().padding(top = 8.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Avatar(72.dp, picture = if (group) null else shell.picture(connection, conversation.other?.id))
                    Txt(conversation.title, c.text, 20.sp, weight = FontWeight.W700, align = TextAlign.Center)
                    if (group) {
                        Txt(tr("Anybody here can rename it or add people."), c.muted, 13.sp)
                        GrytButton(tr("Edit group"), Tone.Neutral, size = ButtonSize.Small, onClick = editGroup)
                    }
                }
                member?.let { connection.friendSteps(it.id) }?.forEach { step -> Option(step.icon, step.label, step.run) }
                if (!group) Option(Icon.ArchiveFill, tr("Import from Discord")) { onClose(); shell.discordOpen = true }
                Notifications(shell, connection.server.host, conversation.id, group)
                if (conversation.themes) DmThemeRow(conversation.theme) {
                    onClose()
                    shell.openDmThemes(DmTarget(connection.server.host, conversation.id), conversation.theme)
                }
                val importers = connection.dmImporters[conversation.id].orEmpty()
                if (!group && connection.me !in importers && importers.isNotEmpty()) {
                    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md)).background(c.surfaceRaised).padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Txt(conversation.other?.nickname?.let { trf("{name} is bringing your Discord chat over", "name" to it) } ?: tr("They are bringing your Discord chat over"), c.text, 15.5.sp, weight = FontWeight.W700)
                        Txt(tr("Your half is in your own Discord data. Add your messages from here. Your files need the desktop app."), c.muted, 14.sp, lineHeight = 20.sp)
                        GrytButton(tr("Add my side"), size = ButtonSize.Small) { onClose(); shell.discordOpen = true }
                    }
                }
                if (group) {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Section(tr("Members"), trn(conversation.members.size + 1, "{count} with you", "{count} with you"))
                        conversation.members.forEach { person ->
                            val presence = connection.member(person.id)?.presence
                            Row(Modifier.padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                Avatar(32.dp, picture = shell.picture(connection, person.id))
                                Txt(person.nickname ?: tr("Someone"), c.text, 15.sp, Modifier.weight(1f), weight = FontWeight.W600, oneLine = true)
                                presence?.let { p -> STATUS[p]?.let { Txt(tr(it), presenceColor(p), 13.sp) } }
                            }
                        }
                        Row(
                            Modifier.clickable(role = Role.Button, onClick = editGroup).padding(vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            IconView(Icon.PlusBold, 16.dp, c.accent)
                            Txt(tr("Add someone"), c.accentText, 15.sp, weight = FontWeight.W600)
                        }
                    }
                }
                connection.pins[conversation.id]?.takeIf { it.isNotEmpty() }?.let { pins ->
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Section(tr("Pinned"), "${pins.size}")
                        pins.take(3).forEach { m ->
                            Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md)).background(c.surfaceRaised).clickable(role = Role.Button) { onClose(); onPick(m.id) }.padding(12.dp)) {
                                Txt(m.text.ifEmpty { if (m.sealed) tr("Encrypted message") else if (m.files.isNotEmpty()) tr("Attachment") else "" }, c.text, 14.sp, maxLines = 2)
                            }
                        }
                    }
                }
                val shared = (if (group) connection.messages[conversation.id].orEmpty().flatMap { it.files } else connection.dmPictures[conversation.id].orEmpty()).asReversed()
                    .let { connection.opened(it, shell.sealedDir) }.filter { it.state == "image" }
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Section(tr("Shared files"), shared.size.takeIf { it > 0 }?.toString())
                    if (shared.isEmpty()) Txt(tr("Nothing shared yet."), c.muted, 13.sp)
                    else shared.take(9).chunked(3).forEach { row ->
                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) { row.forEach { Picture(shell, it, side to side) {} } }
                    }
                }
                if (group) {
                    Row(
                        Modifier.clickable(role = Role.Button) {
                            shell.sheet = Sheet(trf("Leave {title}?", "title" to conversation.title), null, listOf(SheetOption(tr("Leave group"), destructive = true) {
                                connection.leaveGroup(conversation.id)
                                onClose()
                                shell.openDm = null
                            }))
                        }.padding(vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        IconView(Icon.DoorOpenFill, 16.dp, c.dangerText)
                        Txt(tr("Leave group"), c.dangerText, 15.sp, weight = FontWeight.W600)
                    }
                }
            }
        }
    }
}

@Composable
private fun Option(icon: Icon, label: String, run: () -> Unit) = Row(
    Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = run).padding(vertical = 8.dp),
    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
) {
    IconView(icon, 18.dp, colors.muted)
    Txt(label, colors.text, 15.sp)
}

@Composable
private fun Notifications(shell: Shell, host: String, id: String, group: Boolean) {
    val c = colors
    val level = shell.notify?.level(host, id) ?: "all"
    val choices = if (group) listOf("all", "mentions", "none") else listOf("all", "none")
    Row(
        Modifier.fillMaxWidth().semantics { contentDescription = trf("Notifications, {level}", "level" to tr(LEVEL[level] ?: "Everything")) }.clickable(role = Role.Button) {
            shell.sheet = Sheet(tr("Notifications"), null, choices.map { value ->
                val label = if (value == "none") tr("Nothing") else tr(LEVEL.getValue(value))
                SheetOption(if (value == level) "$label ✓" else label) { shell.setNotify(mapOf("host" to host, "conversation_id" to id) + if (value == "all") emptyMap() else mapOf("level" to value)) }
            })
        }.padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        IconView(if (level == "none") Icon.BellSlashFill else Icon.BellFill, 18.dp, c.muted)
        Txt(tr("Notifications"), c.text, 15.sp, Modifier.weight(1f))
        Txt(tr(LEVEL[level] ?: "Everything"), c.muted, 14.sp)
    }
}

@Composable
private fun Section(title: String, count: String?) {
    val c = colors
    Row(Modifier.fillMaxWidth().padding(horizontal = 2.dp), verticalAlignment = Alignment.Bottom) {
        Txt(title, c.muted, 13.sp, weight = FontWeight.W700)
        Spacer(Modifier.weight(1f))
        count?.let { Txt(it, c.muted, 12.sp) }
    }
}
