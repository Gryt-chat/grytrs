package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import org.json.JSONObject

// TS ChannelScopeScreen: Everyone, a template or Custom, and Custom's rules one role at a time.
@Composable
fun ChannelPermissionsScreen(connection: ServerConnection, channel: Channel) {
    val c = colors
    val close = { connection.scopeChannel = null }
    val target = if (channel.kind == "folder") "folder_id" else "channel_id"
    val view = connection.scopeView?.takeIf { it.text(target) == channel.id }
    Column(Modifier.fillMaxSize().background(c.bg).clickable(remember { MutableInteractionSource() }, null) {}.padding(WindowInsets.systemBars.asPaddingValues())) {
        Row(Modifier.fillMaxWidth().background(c.surface).padding(horizontal = space(4), vertical = space(2.5f)), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3))) {
            Box(Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).semantics { contentDescription = tr("Back") }.clickable(role = Role.Button, onClick = close), contentAlignment = Alignment.Center) {
                IconView(Icon.CaretLeftBold, 20.dp, c.text)
            }
            Column {
                Txt(tr("Permissions"), c.text, 18.sp, weight = FontWeight.W700)
                Txt(channel.name, c.muted, 12.sp, oneLine = true)
            }
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.border))
        if (view == null || view.optBoolean("loading")) {
            Box(Modifier.fillMaxWidth().padding(vertical = space(16)), contentAlignment = Alignment.Center) { Spinner(c.muted) }
        } else {
            Column(Modifier.verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(4))) {
                ScopeContent(connection, view, close)
            }
        }
    }
}

@Composable
private fun ScopeContent(connection: ServerConnection, view: JSONObject, close: () -> Unit) {
    val c = colors
    val card = RoundedCornerShape(Radius.lg)
    fun ask(type: String, vararg pairs: Pair<String, String>) = connection.ask(JSONObject(mapOf("type" to type, *pairs)))
    view.text("folder_note")?.let { note ->
        Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
            Txt(note, c.muted, 12.sp, lineHeight = 18.sp)
            if (view.optBoolean("can_follow")) GrytButton(tr("Follow folder"), Tone.Neutral, size = ButtonSize.Small) { ask("scope_follow") }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
        view.getJSONArray("options").objects().forEach { o ->
            val selected = o.optBoolean("selected")
            Row(
                Modifier.fillMaxWidth().clip(card).background(c.surface).border(1.dp, c.border, card)
                    .semantics { this.selected = selected }.clickable(role = Role.RadioButton) { ask("scope_choose", "value" to o.getString("value")) }.padding(space(3)),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3)),
            ) {
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Txt(o.getString("label"), c.text, 15.sp, weight = FontWeight.W600)
                    Txt(o.getString("hint"), c.muted, 12.sp)
                }
                if (selected) IconView(Icon.CheckBold, 18.dp, c.accent)
            }
        }
    }
    Txt(view.getString("line"), c.muted, 12.sp, lineHeight = 18.sp)
    if (view.optBoolean("custom")) {
        val roles = view.getJSONArray("roles").objects()
        val rows = view.getJSONArray("rows").objects()
        if (roles.isEmpty() || rows.isEmpty()) Txt(tr("This server has no roles to set permissions for yet."), c.muted, 14.sp)
        else {
            val role = roles.firstOrNull { it.optBoolean("selected") } ?: roles[0]
            Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
                Txt(tr("Role"), c.text, 14.sp, weight = FontWeight.W600)
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(space(2))) {
                    roles.forEach { r -> GrytButton(r.getString("name"), if (r.optBoolean("selected")) Tone.Primary else Tone.Neutral, size = ButtonSize.Small) { ask("scope_role", "role_id" to r.getString("id")) } }
                }
            }
            Column(Modifier.fillMaxWidth().clip(card).background(c.surface).border(1.dp, c.border, card)) {
                rows.forEachIndexed { i, row ->
                    val state = row.getString("state")
                    val word = when (state) { "allow" -> tr("Allowed"); "deny" -> tr("Denied"); else -> tr("Inherits") }
                    val tint = when (state) { "allow" -> c.success; "deny" -> c.dangerText; else -> c.muted }
                    val label = row.getString("label")
                    if (i > 0) Box(Modifier.fillMaxWidth().height(1.dp).background(c.border))
                    Row(
                        Modifier.fillMaxWidth().semantics { contentDescription = trf("{permission} for {role}: {state}", "permission" to label, "role" to role.getString("name"), "state" to word) }
                            .clickable(role = Role.Button) { ask("scope_cell", "role_id" to role.getString("id"), "permission" to row.getString("permission")) }.padding(space(3)),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2)),
                    ) {
                        Txt(label, c.text, 14.sp, Modifier.weight(1f))
                        Txt(word, tint, 12.sp)
                        IconView(if (state == "deny") Icon.ProhibitBold else if (state == "allow" || row.optBoolean("inherited")) Icon.CheckBold else Icon.MinusBold, 16.dp, tint)
                    }
                }
            }
        }
    }
    val saving = view.optBoolean("saving")
    GrytButton(if (saving) tr("Saving…") else tr("Save"), modifier = Modifier.fillMaxWidth()) {
        if (!saving && !view.optBoolean("unchanged")) ask("scope_save")
        close()
    }
}
