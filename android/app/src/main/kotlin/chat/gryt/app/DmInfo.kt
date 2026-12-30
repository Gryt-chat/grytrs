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
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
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
import java.time.format.FormatStyle
import java.time.format.DateTimeFormatter
import java.time.ZoneId
import java.time.Instant

private val STATUS = mapOf("in_voice" to msg("In Voice"), "online" to msg("Online"), "afk" to msg("AFK"), "offline" to msg("Offline"))
private val LEVEL = mapOf("all" to msg("Everything"), "mentions" to msg("Only mentions"), "none" to msg("Muted"))

// Tapping a conversation's header: who it's with, what's pinned and the pictures shared in it.
@Composable
fun DmInfoSheet(shell: Shell, connection: ServerConnection, conversation: Conversation, onClose: () -> Unit, onPick: (String) -> Unit) {
    val c = colors
    val group = conversation.kind == "group"
    val editGroup = { onClose(); shell.groupSettings = DmTarget(connection.server.host, conversation.id) }
    LaunchedEffect(conversation.id) { if (!group) { connection.askDmPictures(conversation.id); conversation.other?.let { connection.askCodes(it.id) } } }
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
                if (!group) Row(
                    Modifier.fillMaxWidth().clickable(role = Role.Button) { shell.comparing = true }.padding(vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    IconView(Icon.ShieldCheckFill, 18.dp, c.muted)
                    Txt(tr("Compare codes"), c.text, 15.sp, Modifier.weight(1f))
                    if (connection.dmCodes[conversation.other?.id]?.comparedAt != null) Txt(tr("Compared"), c.muted, 14.sp)
                }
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

@Composable
fun CompareSheet(shell: Shell, connection: ServerConnection, conversation: Conversation, close: () -> Unit) {
    val c = colors
    val peer = conversation.other?.id ?: return
    val name = conversation.title
    val codes = connection.dmCodes[peer]
    var different by remember(codes?.code) { mutableStateOf(false) }
    val before = remember { codes?.comparedAt }
    LaunchedEffect(peer) { connection.askCodes(peer) }
    LaunchedEffect(codes?.comparedAt) { if (before == null && codes?.comparedAt != null) close() }
    FloatingSheet(close) {
        Column(Modifier.padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(space(3))) {
            Txt(trf("Compare codes with {name}", "name" to name), c.text, 20.sp, weight = FontWeight.W700, maxLines = 2)
            val code = codes?.code
            if (code == null) {
                Say(trf("There\u2019s no key from {name} on this device yet, so there\u2019s nothing to compare.", "name" to name))
                GrytButton(tr("Close"), Tone.Neutral, Modifier.fillMaxWidth(), onClick = close)
                return@Column
            }
            Say(trf("Read these numbers to each other on a call, show them with a screen share, or compare in person. If {name} sees the same ones, nobody is in between.", "name" to name))
            Column(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md)).background(c.surfaceRaised).padding(horizontal = 8.dp, vertical = 16.dp).semantics(mergeDescendants = true) {},
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                code.split(" ").chunked(4).forEach { row ->
                    Row { row.forEach { BasicText(it, Modifier.weight(1f), TextStyle(color = c.accentText, fontSize = 18.sp, fontFamily = FontFamily.Monospace, textAlign = TextAlign.Center), maxLines = 1) } }
                }
            }
            codes.note?.let { Say(it, c.dangerText) }
            if (different) Say(trf("Don\u2019t trust this key. Somebody may be between you and {name}. Check again on another app or in person.", "name" to name), c.dangerText)
            if (codes.comparedAt != null) {
                val date = DateTimeFormatter.ofLocalizedDate(FormatStyle.LONG).format(Instant.ofEpochMilli(codes.comparedAt).atZone(ZoneId.systemDefault()))
                if (!different) Say(trf("You compared codes on {date}.", "date" to date))
                GrytButton(tr("Close"), Tone.Neutral, Modifier.fillMaxWidth(), onClick = close)
            } else {
                GrytButton(tr("They match"), modifier = Modifier.fillMaxWidth()) { connection.askCodes(peer, name, code) }
                GrytButton(tr("Not the same"), Tone.Neutral, Modifier.fillMaxWidth()) { different = true }
            }
            if (shell.inCall == null && connection.calling == null) GrytButton(trf("Call {name}", "name" to name), Tone.Neutral, Modifier.fillMaxWidth()) {
                close()
                shell.dmInfoOpen = false
                shell.startCall(connection, conversation)
            }
        }
    }
}

@Composable
private fun Say(text: String, color: Color = colors.muted) = Txt(text, color, 15.sp, lineHeight = 21.sp)
