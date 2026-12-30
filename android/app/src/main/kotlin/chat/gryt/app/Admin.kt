package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import chat.gryt.core.msg
import chat.gryt.core.trn
import kotlinx.coroutines.launch
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import org.json.JSONObject

data class SettingsTab(val value: String, val label: String, val pages: List<String>)

class ServerOverview(val messageCount: Long?, val join: String, val link: String, val pages: List<JSONObject>)

data class Invite(val code: String, val line: String, val note: String?, val revoked: Boolean, val link: String)

data class RoleName(val id: String, val name: String)

data class InviteList(val intro: String, val invites: List<Invite>, val roles: List<RoleName>)

data class InviteDraft(
    val infinite: Boolean = false,
    val maxUses: String = "1",
    val expiresInHours: String = "",
    val customCode: String = "",
    val note: String = "",
    val grantsRole: String = "",
) {
    fun command() = JSONObject(
        mapOf(
            "type" to "invite_create", "infinite" to infinite, "max_uses" to maxUses, "expires_in_hours" to expiresInHours,
            "custom_code" to customCode, "note" to note, "grants_role" to grantsRole,
        ),
    )
}

enum class AdminPage(val tab: String, val icon: Icon, val hint: String) {
    Templates("roles", Icon.FileTextFill, msg("Sets of permissions that channels share")),
    Storage("hosting", Icon.FileFill, msg("Server storage usage by category and channel")),
    Invites("invites", Icon.LinkFill, msg("Codes that let people in")),
    Bans("moderation", Icon.FlagFill, msg("Who is banned, and unbanning")),
}

fun rightsTabs(e: JSONObject) = e.getJSONArray("tabs").objects().map { SettingsTab(it.getString("value"), it.getString("label"), it.getJSONArray("pages").objects().map { p -> p.getString("value") }) }

fun serverOverview(e: JSONObject) = ServerOverview(if (e.isNull("message_count")) null else e.getLong("message_count"), e.optString("join"), e.optString("link"), e.optJSONArray("pages")?.objects().orEmpty())

fun inviteListOf(e: JSONObject) = InviteList(
    e.optString("intro"),
    e.getJSONArray("invites").objects().map { Invite(it.getString("code"), it.optString("line"), it.text("note"), it.optBoolean("revoked"), it.optString("link")) },
    e.getJSONArray("roles").objects().map { RoleName(it.getString("id"), it.getString("name")) },
)

fun pagesFor(tabs: List<SettingsTab>) = tabs.filter { it.value != "moderation" || "bans" in it.pages }.mapNotNull { tab -> AdminPage.entries.firstOrNull { it.tab == tab.value }?.let { (if (it == AdminPage.Bans) tr("Bans") else if (it == AdminPage.Templates) tr("Permission templates") else tab.label) to it } }

@Composable
fun ServerSettingsScreen(shell: Shell, server: JoinedServer, connection: ServerConnection) {
    AdminPageFrame(tr("Server settings"), { shell.settingsOpen = false }) {
        LaunchedEffect(Unit) { connection.ask(JSONObject(mapOf("type" to "server_settings"))) }
        Overview(shell, server, connection)
    }
    SlidePage(shell.settingsForm, { it }, { shell.settingsForm = null }, shell.bare) { SettingsFormScreen(shell, connection, it) { shell.settingsForm = null } }
    SlidePage(shell.settingsPage, { it }, { shell.settingsPage = null }, shell.bare) { AdminPageScreen(shell, connection, it) }
}

@Composable
private fun AdminPageScreen(shell: Shell, connection: ServerConnection, page: AdminPage) {
    when (page) {
        AdminPage.Templates -> TemplatesScreen(shell, connection)
        AdminPage.Storage -> StorageScreen(shell, connection)
        AdminPage.Invites -> InvitesScreen(shell, connection)
        AdminPage.Bans -> BansScreen(shell, connection)
    }
}

@Composable
fun AdminPageFrame(title: String, back: () -> Unit, trailing: (@Composable () -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxSize().background(colors.bg).clickable(remember { androidx.compose.foundation.interaction.MutableInteractionSource() }, null) {}.imePadding()) {
        YouHeader(title, trailing, back)
        Column(Modifier.verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(4))) {
            content()
            Spacer(Modifier.height(space(10)))
        }
    }
}

@Composable
private fun Overview(shell: Shell, server: JoinedServer, connection: ServerConnection) {
    val c = colors
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3))) {
        ServerIcon(shell, server, 56.dp)
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(server.name.ifEmpty { server.host }, c.text, 18.sp, weight = FontWeight.W600, oneLine = true)
            BasicTextOneLine(server.host)
        }
    }
    GrytButton(tr("Invite a friend"), modifier = Modifier.fillMaxWidth()) {
        val o = connection.overview
        if (o != null && o.join == "open") shell.copyInvite(o.link) else shell.settingsPage = AdminPage.Invites
    }
    Row(horizontalArrangement = Arrangement.spacedBy(space(2))) {
        Stat(tr("Members"), "${connection.members.size}")
        connection.overview?.messageCount?.let { Stat(tr("Messages"), "%,d".format(it)) }
        Stat(tr("Online"), "${connection.members.count { it.presence != "offline" }}")
    }
    val pages = pagesFor(connection.rights).filter { it.second != AdminPage.Templates || connection.canManageRoles }
    val forms = connection.overview?.pages.orEmpty() + connection.settingsForms.filter { it.getString("value") != "storage" }
    if (pages.isEmpty() && forms.isEmpty()) Txt(tr("Your role does not include any of the permissions these settings need."), c.muted, 14.sp)
    forms.forEach { f ->
        val value = f.getString("value")
        AdminRow(SETTINGS_ICONS[value] ?: Icon.GearSixFill, f.getString("label"), f.getString("hint")) { shell.settingsForm = value }
    }
    pages.forEach { (label, page) -> Box(Modifier.tourTarget("server-settings-${page.tab}")) { AdminRow(page.icon, label, tr(page.hint)) { shell.settingsPage = page } } }
    if (connection.owner) {
        Txt(tr("Show me around"), colors.accentText, 14.sp, Modifier.clickable(role = Role.Button) { shell.startTour(TourKind.Owner, asks = false) }.padding(vertical = 4.dp), weight = FontWeight.W600)
    }
}

@Composable
private fun BasicTextOneLine(text: String) {
    androidx.compose.foundation.text.BasicText(text, style = TextStyle(color = colors.muted, fontSize = 13.sp, fontFamily = FontFamily.Monospace), maxLines = 1)
}

@Composable
private fun androidx.compose.foundation.layout.RowScope.Stat(label: String, value: String) {
    val c = colors
    val shape = RoundedCornerShape(Radius.lg)
    Column(
        Modifier.weight(1f).clip(shape).background(c.surface).border(1.dp, c.border, shape).padding(space(3)).semantics(mergeDescendants = true) {},
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Txt(label.uppercase(), c.muted, 11.sp, weight = FontWeight.W600, letterSpacing = 0.9.sp)
        Txt(value, c.text, 20.sp, weight = FontWeight.W700)
    }
}

@Composable
fun AdminRow(icon: Icon, label: String, hint: String, onClick: () -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.lg)
    Row(
        Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape)
            .clickable(role = Role.Button, onClick = onClick).padding(space(3)),
        horizontalArrangement = Arrangement.spacedBy(space(3)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconView(icon, 20.dp, c.muted)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(label, c.text, 15.sp, weight = FontWeight.W600)
            Txt(hint, c.muted, 12.sp)
        }
        IconView(Icon.CaretRightBold, 14.dp, c.muted)
    }
}

@Composable
fun AdminCard(content: @Composable ColumnScope.() -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.lg)
    Column(
        Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape).padding(space(3)),
        verticalArrangement = Arrangement.spacedBy(space(3)),
        content = content,
    )
}

@Composable
fun AdminField(label: String, value: String, placeholder: String = "", number: Boolean = false, lines: Boolean = false, count: String = "", done: (() -> Unit)? = null, onChange: (String) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (label.isNotEmpty()) SettingsLabel(label, count)
        BasicTextField(
            value,
            onChange,
            Modifier.fillMaxWidth().heightIn(min = 44.dp).clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape).semantics { contentDescription = label }.then(if (done != null) Modifier.leaving(done) else Modifier),
            textStyle = TextStyle(color = c.text, fontSize = 15.sp, fontFamily = Atkinson),
            singleLine = !lines,
            cursorBrush = SolidColor(c.accent),
            keyboardOptions = KeyboardOptions(keyboardType = if (number) KeyboardType.Decimal else if (done != null) KeyboardType.Text else KeyboardType.Ascii, autoCorrectEnabled = false),
            decorationBox = { inner ->
                Box(Modifier.padding(horizontal = space(3), vertical = 12.dp)) {
                    if (value.isEmpty()) Txt(placeholder, c.muted, 15.sp, oneLine = true)
                    inner()
                }
            },
        )
    }
}

@Composable
fun AdminToggle(label: String, on: Boolean, note: String? = null, onChange: (Boolean) -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().semantics { toggleableState = ToggleableState(on) }.clickable(role = Role.Switch) { onChange(!on) },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = space(2)), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(label, c.text, 14.sp, weight = FontWeight.W600)
            note?.let { Txt(it, c.muted, 12.sp, lineHeight = 17.sp) }
        }
        Box(
            Modifier.width(44.dp).height(26.dp).clip(CircleShape).background(if (on) c.accent else c.surfaceRaised).border(1.dp, c.border, CircleShape).padding(3.dp),
            contentAlignment = if (on) Alignment.CenterEnd else Alignment.CenterStart,
        ) { Box(Modifier.size(20.dp).clip(CircleShape).background(if (on) c.onAccent else c.muted)) }
    }
}

@Composable
private fun InvitesScreen(shell: Shell, connection: ServerConnection) {
    val c = colors
    var draft by remember { mutableStateOf(InviteDraft()) }
    var creating by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { connection.ask(JSONObject(mapOf("type" to "invites"))) }
    LaunchedEffect(connection.inviteList, connection.refusals) { creating = false }
    AdminPageFrame(tr("Invites"), { shell.settingsPage = null }) {
        val list = connection.inviteList
        if (list == null) {
            Txt(tr("Loading…"), c.muted, 14.sp)
            return@AdminPageFrame
        }
        Txt(list.intro, c.muted, 13.sp, lineHeight = 18.sp)
        AdminCard {
            AdminToggle(tr("Infinite uses"), draft.infinite) { draft = draft.copy(infinite = it) }
            if (!draft.infinite) AdminField(tr("Max uses"), draft.maxUses, "1", number = true) { draft = draft.copy(maxUses = it) }
            AdminField(tr("Expires (hours)"), draft.expiresInHours, tr("e.g. 24"), number = true) { draft = draft.copy(expiresInHours = it) }
            AdminField(tr("Custom code"), draft.customCode, tr("Leave blank for random")) { draft = draft.copy(customCode = it) }
            AdminField(tr("Note"), draft.note, tr("Optional")) { draft = draft.copy(note = it) }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Txt(tr("Gives the role"), c.text, 13.sp, weight = FontWeight.W600)
                if (list.roles.isEmpty()) {
                    Hint(tr("No role can be handed out by an invite yet, so there’s nothing to pick here. Turn on “Can be given out by an invite” for a role in the Role editor and it’ll show up. Owner, admin, and any role that can hand out permissions are never eligible."))
                } else {
                    val none = tr("No role, they join as normal")
                    GrytButton(list.roles.firstOrNull { it.id == draft.grantsRole }?.name ?: none, Tone.Neutral, size = ButtonSize.Medium) {
                        shell.sheet = Sheet(tr("Gives the role"), null, listOf(SheetOption(none) { draft = draft.copy(grantsRole = "") }) + list.roles.map { r -> SheetOption(r.name) { draft = draft.copy(grantsRole = r.id) } })
                    }
                    Hint(tr("Anybody joining on this link arrives holding that role, so the link is worth as much as the role is. Set the uses or an expiry unless you mean to hand it out forever. Only roles you have marked as invite-grantable appear here, and only ones below your own."))
                }
            }
            GrytButton(if (creating) tr("Creating…") else tr("Create invite"), modifier = Modifier.fillMaxWidth()) {
                if (creating) return@GrytButton
                creating = true
                connection.ask(draft.command())
            }
        }
        Txt(tr("Active & past invites"), c.text, 14.sp, weight = FontWeight.W600)
        if (list.invites.isEmpty()) Txt(tr("No invites yet."), c.muted, 14.sp)
        list.invites.forEach { InviteRow(shell, connection, it) }
    }
}

@Composable
private fun Hint(text: String) = Txt(text, colors.muted, 12.sp, lineHeight = 17.sp)

@Composable
private fun InviteRow(shell: Shell, connection: ServerConnection, invite: Invite) {
    val c = colors
    AdminCard {
        Column(Modifier.semantics(mergeDescendants = true) {}, verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Txt(invite.code, c.text, 15.sp, weight = FontWeight.W700)
            Txt(invite.line, c.muted, 12.sp)
            invite.note?.let { Txt(it, c.muted, 12.sp) }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(space(2))) {
            GrytButton(tr("Copy"), Tone.Ghost, Modifier.semantics { contentDescription = trf("Copy {code}", "code" to invite.code) }, ButtonSize.Small, { IconView(Icon.Copy, 16.dp, c.muted) }) {
                shell.copyInvite(invite.link)
            }
            if (!invite.revoked) GrytButton(tr("Revoke"), Tone.Ghost, Modifier.semantics { contentDescription = trf("Revoke {code}", "code" to invite.code) }, ButtonSize.Small) {
                connection.ask(JSONObject(mapOf("type" to "invite_revoke", "code" to invite.code)))
            }
        }
    }
}

@Composable
private fun StorageScreen(shell: Shell, connection: ServerConnection) {
    AdminPageFrame(tr("Storage"), { shell.settingsPage = null }) {
        if (!connection.canViewStorage) {
            Hint(tr("Manage server permission required."))
            return@AdminPageFrame
        }
        val cloud = connection.owner && shell.account != null && connection.server.host.endsWith(".gryt.host", ignoreCase = true)
        fun refresh() {
            connection.cloudUsage = null
            if (cloud) connection.ask(JSONObject().put("type", "cloud_usage"))
            connection.storageSummary = null
            connection.ask(JSONObject(mapOf("type" to "storage_overview")))
        }
        LaunchedEffect(connection, cloud, shell.account) { refresh() }
        if (cloud) {
            val usage = connection.cloudUsage
            val uri = androidx.compose.ui.platform.LocalUriHandler.current
            AdminCard {
                Hint(tr("Gryt Cloud"))
                when {
                    usage == null -> Hint(tr("Loading plan…"))
                    !usage.optBoolean("available") -> Hint(tr("Plan unavailable. Check your cloud account and refresh."))
                    else -> {
                        Txt(usage.getString("plan"), colors.text, 18.sp, weight = FontWeight.W600)
                        Hint(usage.getString("cycle"))
                        Hint(trf("Storage: {used} of {limit}", "used" to (usage.text("used") ?: tr("Not counted yet")), "limit" to usage.getString("limit")))
                        Hint(trf("Transfer this month: {used}", "used" to (usage.text("sent") ?: tr("Not counted yet"))))
                        usage.text("manage")?.let { url ->
                            GrytButton(tr("Manage in Gryt Cloud"), Tone.Neutral) {
                                runCatching { uri.openUri(url) }.onFailure { shell.show(tr("Could not open Gryt Cloud.")) }
                            }
                        }
                    }
                }
            }
        }
        val summary = connection.storageSummary
        when {
            summary == null -> Hint(tr("Loading storage usage…"))
            summary.optString("type") == "storage_error" -> Hint(summary.optString("message"))
            else -> {
                val used = summary.getString("used")
                Txt(if (summary.isNull("limit")) trf("{used} used", "used" to used) else trf("{used} of {limit} used", "used" to used, "limit" to summary.getString("limit")), colors.text, 18.sp, weight = FontWeight.W600)
                for ((key, title) in listOf("kinds" to tr("Categories"), "channels" to tr("Channels"))) {
                    val rows = summary.getJSONArray(key).objects()
                    if (rows.isEmpty()) continue
                    Hint(title)
                    AdminCard {
                        for (row in rows) {
                            val count = if (row.has("files")) " · " + trn(row.getInt("files"), "{count} file", "{count} files") else ""
                            Txt(row.getString("label") + " · " + row.getString("size") + count, colors.text, 14.sp)
                        }
                    }
                }
            }
        }
        GrytButton(tr("Refresh"), modifier = Modifier.fillMaxWidth()) { refresh() }
    }
}

@Composable
private fun TemplatesScreen(shell: Shell, connection: ServerConnection) {
    var draft by remember(connection) { mutableStateOf<JSONObject?>(null) }
    var refresh by remember(connection) { mutableStateOf(0) }
    val roles = connection.roleDefinitions
    val templates = connection.templateDefinitions
    AdminPageFrame(tr("Permission templates"), { shell.settingsPage = null }, { GrytButton(tr("New template"), size = ButtonSize.Small) { draft = JSONObject().put("id", "__new__") } }) {
        LaunchedEffect(connection, refresh) {
            if (refresh > 0) kotlinx.coroutines.delay(450)
            connection.ask(JSONObject().put("type", "definitions"))
        }
        if (templates == null || roles == null) Hint(tr("Loading…"))
        templates?.getJSONArray("templates")?.objects()?.forEach { item ->
            val label = item.text("name") ?: item.getString("id")
            if (item.optBoolean("editable")) AdminRow(Icon.FileTextFill, label, trf("Channels using this template: {count}", "count" to item.optInt("channels"))) { draft = item } else Hint(trf("{label} (read only)", "label" to label))
        }
    }
    SlidePage(draft, { it }, { draft = null }, shell.bare) { edit ->
        AdminPageFrame(tr("Permission templates"), { draft = null }) {
            if (roles == null || templates == null) return@AdminPageFrame
            TemplateEditor(edit, roles, templates) { command ->
                connection.ask(command)
                draft = null
                refresh++
            }
        }
    }
}

@Composable
private fun TemplateEditor(item: JSONObject, roles: JSONObject, data: JSONObject, save: (JSONObject) -> Unit) {
    val original = item.optJSONArray("rules") ?: org.json.JSONArray()
    var name by remember(item) { mutableStateOf(item.text("name").orEmpty()) }
    var rules by remember(item) { mutableStateOf(original.objects()) }
    val available = roles.getJSONArray("roles").objects().filter { it.optBoolean("editable") }
    var role by remember(item) { mutableStateOf(available.firstOrNull()?.getString("id")) }
    AdminField(tr("Template name"), name) { name = it }
    val count = item.optInt("channels")
    if (count > 0) Hint(trn(count, "Saving changes permissions for {count} channel.", "Saving changes permissions for {count} channels."))
    Hint(tr("Select a role, then tap a permission to cycle through inherit, deny and allow."))
    for (r in available) {
        val id = r.getString("id")
        GrytButton(r.text("name") ?: id, if (role == id) Tone.Primary else Tone.Neutral, size = ButtonSize.Small) { role = id }
    }
    for (permission in data.strings("permissions")) {
        val selected = role ?: continue
        val rule = rules.find { it.optString("roleId") == selected && it.optString("permission") == permission }
        val effect = rule?.optString("effect") ?: "inherit"
        AdminRow(Icon.FileTextFill, permission.replace('_', ' '), if (effect == "allow") tr("allow") else if (effect == "deny") tr("deny") else tr("inherit")) {
            val rest = rules.filterNot { it === rule }
            rules = if (effect == "allow") rest else rest + JSONObject().put("roleId", selected)
                .put("permission", permission).put("effect", if (effect == "deny") "allow" else "deny")
        }
    }
    if (name.isNotBlank()) GrytButton(tr("Save changes")) {
        save(
            JSONObject().put("type", "save_template").put("id", item.getString("id")).put("original", original)
                .put("originalName", item.text("name").orEmpty()).put("name", name.trim()).put("rules", org.json.JSONArray(rules)),
        )
    }
}

