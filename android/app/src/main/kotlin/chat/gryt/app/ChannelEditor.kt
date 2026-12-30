package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import org.json.JSONObject

class ChannelEditing(val channel: Channel? = null, val folder: String? = null)

val ServerConnection.managesChannels get() = may("", "manage_channels")

fun deleteChannel(connection: ServerConnection, channel: Channel, done: () -> Unit = {}) = Sheet(
    tr("Delete channel?"), trf("This will permanently delete the channel \"{name}\" and all associated data. This action cannot be undone.", "name" to channel.name),
    listOf(SheetOption(tr("Delete"), destructive = true) {
        connection.ask(JSONObject().put("type", "channel_delete").put("channel_id", channel.id))
        done()
    }),
)

@Composable
fun ChannelEditor(shell: Shell, connection: ServerConnection, editing: ChannelEditing) {
    val c = colors
    val channel = editing.channel
    var name by remember(editing) { mutableStateOf(channel?.name.orEmpty()) }
    var about by remember(editing) { mutableStateOf(channel?.description.orEmpty()) }
    var kind by remember(editing) { mutableStateOf(channel?.look?.type ?: "chat") }
    val close = { shell.channelEditing = null }
    val list = RoundedCornerShape(Radius.lg)
    BottomSheet(close) {
        Column(Modifier.padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(space(3))) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Txt(if (channel == null) tr("New channel") else tr("Edit channel"), c.text, 21.sp, Modifier.weight(1f), weight = FontWeight.W700)
                Box(Modifier.size(34.dp).semantics { contentDescription = tr("Close") }.clickable(role = Role.Button, onClick = close), contentAlignment = Alignment.Center) {
                    IconView(Icon.XBold, 18.dp, c.muted)
                }
            }
            Label(tr("Name"))
            TopicField(name, tr("Name"), single = true) { name = it }
            Label(tr("Kind"))
            Column(Modifier.fillMaxWidth().clip(list).background(c.surfaceRaised).border(1.dp, c.border, list)) {
                connection.kinds.forEachIndexed { i, k ->
                    val on = kind == k.id
                    Row(
                        Modifier.fillMaxWidth().heightIn(min = 48.dp).drawBehind { if (i > 0) drawLine(c.border, Offset.Zero, Offset(size.width, 0f), 1.dp.toPx()) }
                            .selectable(on, role = Role.RadioButton) { kind = k.id }.padding(horizontal = 14.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3)),
                    ) {
                        IconView(k.glyph, 20.dp, if (on) c.accentText else c.muted)
                        Txt(k.label, c.text, 16.sp, Modifier.weight(1f), weight = if (on) FontWeight.W600 else FontWeight.W400)
                        if (on) IconView(Icon.CheckBold, 16.dp, c.accentText)
                    }
                }
            }
            connection.kinds.firstOrNull { it.id == kind }?.let { Txt(it.hint, c.muted, 13.sp) }
            Label(tr("Description"))
            TopicField(about, tr("Description"), single = true) { about = it }
            if (channel != null) {
                val voice = channel.look.type == "voice"
                val plain = channel.look.type == "forum" || channel.look.type == "readme"
                AdminRow(Icon.PaletteFill, if (plain) tr("Icon and colour") else tr("Icon, colour and poster"), tr("How it looks to everyone")) { shell.channelSettings = "look:${channel.id}" }
                if (channel.look.type == "forum") AdminRow(Icon.TagFill, tr("Tags"), tr("What people pick from when they post")) { shell.channelSettings = "tags:${channel.id}" }
                AdminRow(if (voice) Icon.SpeakerHighFill else Icon.BellFill, if (voice) tr("Voice and notifications") else tr("Notifications"), tr("Saved as you change them")) { shell.channelSettings = "channel:${channel.id}" }
            }
            GrytButton(if (channel == null) tr("Create channel") else tr("Save"), modifier = Modifier.fillMaxWidth()) {
                if (name.isBlank()) return@GrytButton shell.show(tr("Give the channel a name."))
                connection.ask(JSONObject().put("type", "channel_save").put("channel_id", channel?.id).put("name", name.trim()).put("kind", kind).put("description", about).put("folder", editing.folder))
                close()
            }
            if (channel != null) Txt(
                tr("Delete channel"), c.dangerText, 16.sp,
                Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md)).clickable(role = Role.Button) { shell.sheet = deleteChannel(connection, channel, close) }.padding(vertical = space(3)),
                weight = FontWeight.W600, align = TextAlign.Center,
            )
        }
    }
}

@Composable
private fun Label(text: String) = Txt(text, colors.muted, 13.sp, weight = FontWeight.W700)
