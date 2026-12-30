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
    Emoji("emoji", Icon.FileFill, "Upload, rename and check the processing queue"),
    Roles("roles", Icon.FileTextFill, "Role definitions and permission templates"),
    Folders("folders", Icon.FileTextFill, "Organize channels and edit folder permissions"),
    Storage("hosting", Icon.FileFill, "Server storage usage by category and channel"),
    Invites("invites", Icon.LinkFill, "Codes that let people in"),
    Bans("moderation", Icon.FlagFill, "Who is banned, and unbanning"),
}

fun rightsTabs(e: JSONObject) = e.getJSONArray("tabs").objects().map { SettingsTab(it.getString("value"), it.getString("label"), it.getJSONArray("pages").objects().map { p -> p.getString("value") }) }

fun serverOverview(e: JSONObject) = ServerOverview(if (e.isNull("message_count")) null else e.getLong("message_count"), e.optString("join"), e.optString("link"), e.optJSONArray("pages")?.objects().orEmpty())

fun inviteListOf(e: JSONObject) = InviteList(
    e.optString("intro"),
    e.getJSONArray("invites").objects().map { Invite(it.getString("code"), it.optString("line"), it.text("note"), it.optBoolean("revoked"), it.optString("link")) },
    e.getJSONArray("roles").objects().map { RoleName(it.getString("id"), it.getString("name")) },
)

fun pagesFor(tabs: List<SettingsTab>) = tabs.filter { it.value != "moderation" || "bans" in it.pages }.mapNotNull { tab -> AdminPage.entries.firstOrNull { it.tab == tab.value }?.let { (if (it == AdminPage.Bans) "Bans" else tab.label) to it } }

@Composable
fun ServerSettingsScreen(shell: Shell, server: JoinedServer, connection: ServerConnection) {
    AdminPageFrame("Server settings", { shell.settingsOpen = false }) {
        LaunchedEffect(Unit) { connection.ask(JSONObject(mapOf("type" to "server_settings"))) }
        Overview(shell, server, connection)
    }
    SlidePage(shell.settingsForm, { it }, { shell.settingsForm = null }, shell.bare) { SettingsFormScreen(shell, connection, it) }
    SlidePage(shell.settingsPage, { it }, { shell.settingsPage = null }, shell.bare) { AdminPageScreen(shell, connection, it) }
}

@Composable
private fun AdminPageScreen(shell: Shell, connection: ServerConnection, page: AdminPage) {
    when (page) {
        AdminPage.Emoji -> EmojiAdmin(shell, connection)
        AdminPage.Roles -> DefinitionsScreen(shell, connection)
        AdminPage.Folders -> FoldersScreen(shell, connection)
        AdminPage.Storage -> StorageScreen(shell, connection)
        AdminPage.Invites -> InvitesScreen(shell, connection)
        AdminPage.Bans -> BansScreen(shell, connection)
    }
}

@Composable
fun AdminPageFrame(title: String, back: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxSize().background(colors.bg).clickable(remember { androidx.compose.foundation.interaction.MutableInteractionSource() }, null) {}.imePadding()) {
        YouHeader(title, back)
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
    GrytButton("Invite a friend", modifier = Modifier.fillMaxWidth()) {
        val o = connection.overview
        if (o != null && o.join == "open") shell.copyInvite(o.link) else shell.settingsPage = AdminPage.Invites
    }
    Row(horizontalArrangement = Arrangement.spacedBy(space(2))) {
        Stat("Members", "${connection.members.size}")
        connection.overview?.messageCount?.let { Stat("Messages", "%,d".format(it)) }
        Stat("Online", "${connection.members.count { it.presence != "offline" }}")
    }
    val pages = pagesFor(connection.rights).filter { (it.second != AdminPage.Roles || connection.canManageRoles) && (it.second != AdminPage.Emoji || connection.canManageEmoji) } + if (connection.canManageFolders) listOf("Folders" to AdminPage.Folders) else emptyList()
    val forms = connection.overview?.pages.orEmpty() + connection.settingsForms
    if (pages.isEmpty() && forms.isEmpty()) Txt("Your role does not include any of the permissions these settings need.", c.muted, 14.sp)
    forms.forEach { f ->
        val value = f.getString("value")
        AdminRow(SETTINGS_ICONS[value] ?: Icon.GearSixFill, f.getString("label"), f.getString("hint")) { shell.settingsForm = value }
    }
    pages.forEach { (label, page) -> Box(Modifier.tourTarget("server-settings-${page.tab}")) { AdminRow(page.icon, label, page.hint) { shell.settingsPage = page } } }
    if (connection.owner) {
        Txt("Show me around", colors.accentText, 14.sp, Modifier.clickable(role = Role.Button) { shell.startTour(TourKind.Owner, asks = false) }.padding(vertical = 4.dp), weight = FontWeight.W600)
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
fun AdminField(label: String, value: String, placeholder: String = "", number: Boolean = false, lines: Boolean = false, done: (() -> Unit)? = null, onChange: (String) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Txt(label, c.text, 13.sp, weight = FontWeight.W600)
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
    AdminPageFrame("Invites", { shell.settingsPage = null }) {
        val list = connection.inviteList
        if (list == null) {
            Txt("Loading…", c.muted, 14.sp)
            return@AdminPageFrame
        }
        Txt(list.intro, c.muted, 13.sp, lineHeight = 18.sp)
        AdminCard {
            AdminToggle("Infinite uses", draft.infinite) { draft = draft.copy(infinite = it) }
            if (!draft.infinite) AdminField("Max uses", draft.maxUses, "1", number = true) { draft = draft.copy(maxUses = it) }
            AdminField("Expires (hours)", draft.expiresInHours, "e.g. 24", number = true) { draft = draft.copy(expiresInHours = it) }
            AdminField("Custom code", draft.customCode, "Leave blank for random") { draft = draft.copy(customCode = it) }
            AdminField("Note", draft.note, "Optional") { draft = draft.copy(note = it) }
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Txt("Gives the role", c.text, 13.sp, weight = FontWeight.W600)
                if (list.roles.isEmpty()) {
                    Hint("No role can be handed out by an invite yet, so there’s nothing to pick here. Turn on “Can be given out by an invite” for a role in the Role editor and it’ll show up. Owner, admin, and any role that can hand out permissions are never eligible.")
                } else {
                    val none = "No role, they join as normal"
                    GrytButton(list.roles.firstOrNull { it.id == draft.grantsRole }?.name ?: none, Tone.Neutral, size = ButtonSize.Medium) {
                        shell.sheet = Sheet("Gives the role", null, listOf(SheetOption(none) { draft = draft.copy(grantsRole = "") }) + list.roles.map { r -> SheetOption(r.name) { draft = draft.copy(grantsRole = r.id) } })
                    }
                    Hint("Anybody joining on this link arrives holding that role, so the link is worth as much as the role is. Set the uses or an expiry unless you mean to hand it out forever. Only roles you have marked as invite-grantable appear here, and only ones below your own.")
                }
            }
            GrytButton(if (creating) "Creating…" else "Create invite", modifier = Modifier.fillMaxWidth()) {
                if (creating) return@GrytButton
                creating = true
                connection.ask(draft.command())
            }
        }
        Txt("Active & past invites", c.text, 14.sp, weight = FontWeight.W600)
        if (list.invites.isEmpty()) Txt("No invites yet.", c.muted, 14.sp)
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
            GrytButton("Copy", Tone.Ghost, Modifier.semantics { contentDescription = "Copy ${invite.code}" }, ButtonSize.Small, { IconView(Icon.Copy, 16.dp, c.muted) }) {
                shell.copyInvite(invite.link)
            }
            if (!invite.revoked) GrytButton("Revoke", Tone.Ghost, Modifier.semantics { contentDescription = "Revoke ${invite.code}" }, ButtonSize.Small) {
                connection.ask(JSONObject(mapOf("type" to "invite_revoke", "code" to invite.code)))
            }
        }
    }
}

@Composable
private fun StorageScreen(shell: Shell, connection: ServerConnection) {
    AdminPageFrame("Storage", { shell.settingsPage = null }) {
        if (!connection.canViewStorage) {
            Hint("Manage server permission required.")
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
                Hint("Gryt Cloud")
                when {
                    usage == null -> Hint("Loading plan…")
                    !usage.optBoolean("available") -> Hint("Plan unavailable. Check your cloud account and refresh.")
                    else -> {
                        Txt(usage.getString("plan"), colors.text, 18.sp, weight = FontWeight.W600)
                        Hint(usage.getString("cycle"))
                        Hint("Storage: " + (usage.text("used") ?: "Not counted yet") + " of " + usage.getString("limit"))
                        Hint("Transfer this month: " + (usage.text("sent") ?: "Not counted yet"))
                        usage.text("manage")?.let { url ->
                            GrytButton("Manage in Gryt Cloud", Tone.Neutral) {
                                runCatching { uri.openUri(url) }.onFailure { shell.show("Could not open Gryt Cloud.") }
                            }
                        }
                    }
                }
            }
        }
        val summary = connection.storageSummary
        when {
            summary == null -> Hint("Loading storage usage…")
            summary.optString("type") == "storage_error" -> Hint(summary.optString("message"))
            else -> {
                val quota = if (summary.isNull("limit")) "" else " of " + summary.getString("limit")
                Txt(summary.getString("used") + quota + " used", colors.text, 18.sp, weight = FontWeight.W600)
                for ((key, title) in listOf("kinds" to "Categories", "channels" to "Channels")) {
                    val rows = summary.getJSONArray(key).objects()
                    if (rows.isEmpty()) continue
                    Hint(title)
                    AdminCard {
                        for (row in rows) {
                            val count = if (row.has("files")) " · " + row.getLong("files") + " files" else ""
                            Txt(row.getString("label") + " · " + row.getString("size") + count, colors.text, 14.sp)
                        }
                    }
                }
            }
        }
        GrytButton("Refresh", modifier = Modifier.fillMaxWidth()) { refresh() }
    }
}

@Composable
private fun FoldersScreen(shell: Shell, connection: ServerConnection) {
    AdminPageFrame("Folders", { shell.settingsPage = null }) {
        if (!connection.canManageFolders) {
            Hint("Manage channels permission required.")
            return@AdminPageFrame
        }
        val folders = connection.folderRows.filter { it.optString("kind") == "folder" }
        var name by remember(connection) { mutableStateOf("") }
        var moving by remember(connection) { mutableStateOf<String?>(null) }
        fun save(id: String, label: String, create: Boolean) {
            connection.ask(JSONObject().put("type", "folder_save").put("id", id).put("label", label.trim()).put("new", create))
        }
        fun move(id: String, parent: String?) {
            connection.ask(JSONObject().put("type", "folder_move").put("id", id).put("parent", parent ?: JSONObject.NULL))
            moving = null
        }
        AdminField("New folder", name) { name = it.take(80) }
        if (name.isNotBlank()) GrytButton("Create folder") {
            save("sb_fold_" + java.util.UUID.randomUUID().toString(), name, true)
            name = ""
        }
        for (folder in folders) {
            val id = folder.getString("id")
            val original = folder.text("label") ?: "Folder"
            var label by remember(id, original) { mutableStateOf(original) }
            AdminCard {
                AdminField("Folder name", label) { label = it.take(80) }
                if (label.isNotBlank() && original != label.trim()) GrytButton("Rename") { save(id, label, false) }
                GrytButton("Edit permissions", Tone.Neutral) { connection.openScope(Channel(id, original, "folder")) }
            }
        }
        Hint("Channel placement")
        for (row in connection.folderRows) {
            val channel = row.optJSONObject("channel") ?: continue
            val id = row.getString("id")
            val parent = row.text("parent")
            val current = folders.find { it.getString("id") == parent }?.text("label") ?: "Top level"
            AdminRow(Icon.FileTextFill, channel.getString("name"), current) { moving = if (moving == id) null else id }
            if (moving == id) {
                Hint("Move this channel. Review its permissions after moving.")
                if (parent != null) GrytButton("Top level", Tone.Neutral) { move(id, null) }
                for (target in folders) {
                    val destination = target.getString("id")
                    if (parent != destination) GrytButton(target.text("label") ?: "Folder", Tone.Neutral) { move(id, destination) }
                }
                GrytButton("Cancel", Tone.Ghost) { moving = null }
            }
        }
    }
}

private data class DefinitionDraft(val template: Boolean, val source: JSONObject)

@Composable
private fun DefinitionsScreen(shell: Shell, connection: ServerConnection) {
    var draft by remember(connection) { mutableStateOf<DefinitionDraft?>(null) }
    var refresh by remember(connection) { mutableStateOf(0) }
    AdminPageFrame("Roles and templates", { shell.settingsPage = null }) {
        if (!connection.canManageRoles) {
            Hint("Manage roles permission required.")
            return@AdminPageFrame
        }
        LaunchedEffect(connection, refresh) {
            if (refresh > 0) kotlinx.coroutines.delay(450)
            connection.ask(JSONObject().put("type", "definitions"))
        }
        val roles = connection.roleDefinitions
        val templates = connection.templateDefinitions
        GrytButton("Refresh", Tone.Neutral) { refresh++ }
        for ((isTemplate, data) in listOf(false to roles, true to templates)) {
            val key = if (isTemplate) "templates" else "roles"
            Hint(if (isTemplate) "Permission templates" else "Roles")
            if (data == null || roles == null) {
                Hint("Loading…")
                continue
            }
            GrytButton(if (isTemplate) "New template" else "New role") {
                draft = DefinitionDraft(isTemplate, JSONObject().put("id", "__new__"))
            }
            for (item in data.getJSONArray(key).objects()) {
                val label = item.text("name") ?: item.getString("id")
                if (item.optBoolean("editable")) {
                    val detail = if (isTemplate) "Channels using this template: " + item.optInt("channels") else "Rank " + item.optInt("rank")
                    AdminRow(Icon.FileTextFill, label, detail) { draft = DefinitionDraft(isTemplate, item) }
                } else Hint("$label (read only)")
            }
        }
    }
    SlidePage(draft, { it }, { draft = null }, shell.bare) { edit ->
        AdminPageFrame("Roles and templates", { draft = null }) {
            val roles = connection.roleDefinitions ?: return@AdminPageFrame
            val data = if (edit.template) connection.templateDefinitions ?: return@AdminPageFrame else roles
            DefinitionEditor(edit, roles, data) { command ->
                connection.ask(command)
                shell.show("Edit sent. Check the refreshed list to confirm it was saved.")
                draft = null
                refresh++
            }
            GrytButton("Cancel", Tone.Ghost) { draft = null }
        }
    }
}

@Composable
private fun DefinitionEditor(edit: DefinitionDraft, roles: JSONObject, data: JSONObject, save: (JSONObject) -> Unit) {
    val item = edit.source
    val key = if (edit.template) "rules" else "permissions"
    val original = item.optJSONArray(key) ?: org.json.JSONArray()
    var name by remember(edit) { mutableStateOf(item.text("name").orEmpty()) }
    var enabled by remember(edit) { mutableStateOf(item.strings("permissions")) }
    var rules by remember(edit) { mutableStateOf(if (edit.template) original.objects() else emptyList()) }
    val available = roles.getJSONArray("roles").objects().filter { it.optBoolean("editable") }
    var role by remember(edit) { mutableStateOf(available.firstOrNull()?.getString("id")) }
    AdminField(if (edit.template) "Template name" else "Role name", name) { name = if (edit.template) it else it.take(32) }
    if (edit.template) {
        val count = item.optInt("channels")
        if (count > 0) Hint("Saving changes permissions for $count channels.")
        Hint("Select a role, then tap a permission to cycle through inherit, deny and allow.")
        for (r in available) {
            val id = r.getString("id")
            GrytButton(r.text("name") ?: id, if (role == id) Tone.Primary else Tone.Neutral, size = ButtonSize.Small) { role = id }
        }
    }
    for (permission in data.strings("permissions")) {
        val label = permission.replace('_', ' ')
        if (!edit.template) {
            AdminToggle(label, permission in enabled) { on -> enabled = if (on) enabled + permission else enabled - permission }
        } else {
            val selected = role ?: continue
            val rule = rules.find { it.optString("roleId") == selected && it.optString("permission") == permission }
            val effect = rule?.optString("effect") ?: "inherit"
            AdminRow(Icon.FileTextFill, label, effect) {
                val rest = rules.filterNot { it === rule }
                rules = if (effect == "allow") rest else rest + JSONObject().put("roleId", selected)
                    .put("permission", permission).put("effect", if (effect == "deny") "allow" else "deny")
            }
        }
    }
    if (name.isNotBlank()) GrytButton("Save changes") {
        val command = JSONObject().put("type", if (edit.template) "save_template" else "save_definition")
            .put("id", item.getString("id")).put("original", original).put("originalName", item.text("name").orEmpty())
            .put("name", name.trim()).put(key, if (edit.template) org.json.JSONArray(rules) else org.json.JSONArray(enabled))
        save(command)
    }
}

private fun emojiCommand(resolver: android.content.ContentResolver, uri: android.net.Uri, name: String): JSONObject {
    val ext = when (resolver.getType(uri)) {
        "image/png" -> "png"
        "image/jpeg" -> "jpg"
        "image/gif" -> "gif"
        "image/webp" -> "webp"
        "image/avif" -> "avif"
        else -> error("Unsupported image")
    }
    val output = java.io.ByteArrayOutputStream()
    requireNotNull(resolver.openInputStream(uri)).use { input ->
        val chunk = ByteArray(16384)
        while (true) {
            val count = input.read(chunk)
            if (count < 0) break
            require(output.size() + count <= 5 * 1024 * 1024)
            output.write(chunk, 0, count)
        }
    }
    require(output.size() > 0)
    return JSONObject().put("type", "emoji_stage").put("name", name.trim()).put("extension", ext)
        .put("image", android.util.Base64.encodeToString(output.toByteArray(), android.util.Base64.NO_WRAP))
}

@Composable
private fun EmojiAdmin(shell: Shell, connection: ServerConnection) {
    AdminPageFrame("Server emoji", { shell.settingsPage = null }) {
        if (!connection.canManageEmoji) {
            Hint("Manage emoji permission required.")
            return@AdminPageFrame
        }
        val resolver = androidx.compose.ui.platform.LocalContext.current.contentResolver
        val scope = androidx.compose.runtime.rememberCoroutineScope()
        var name by remember(connection) { mutableStateOf("") }
        var pending by remember(connection) { mutableStateOf<String?>(null) }
        val picker = androidx.activity.compose.rememberLauncherForActivityResult(
            androidx.activity.result.contract.ActivityResultContracts.GetContent()
        ) { uri ->
            val requested = pending
            pending = null
            if (uri != null && requested != null) scope.launch {
                try {
                    val command = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { emojiCommand(resolver, uri, requested) }
                    if (connection.canManageEmoji) connection.ask(command)
                } catch (cancel: kotlinx.coroutines.CancellationException) {
                    throw cancel
                } catch (_: Exception) {
                    shell.show("Choose a readable PNG, JPEG, GIF, WebP or AVIF up to 5 MiB.")
                }
            }
        }
        fun refresh() = connection.ask(JSONObject().put("type", "emoji_admin"))
        LaunchedEffect(connection) { refresh() }
        AdminField("New emoji name", name) { name = it.take(32) }
        Hint("Use 2 to 32 letters, digits or underscores. Images are processed by the server.")
        if (pending == null && name.matches(Regex("[A-Za-z0-9_]{2,32}")) && name !in connection.customEmojis) {
            GrytButton("Choose image to upload") {
                pending = name
                try { picker.launch("image/*") } catch (_: Exception) {
                    pending = null
                    shell.show("No image picker available.")
                }
            }
        }
        GrytButton("Refresh list and queue", Tone.Neutral) { refresh() }
        for (job in connection.emojiJobs) Hint(job.getString("name") + " - " + job.getString("status"))
        var query by remember(connection) { mutableStateOf("") }
        AdminField("Find emoji", query) { query = it }
        val matches = connection.customEmojis.filterKeys { it.contains(query, ignoreCase = true) }
        var limit by remember(connection, query) { mutableStateOf(20) }
        for ((old, url) in matches.entries.take(limit)) {
            var replacement by remember(old) { mutableStateOf(old) }
            AdminCard {
                EmojiGlyph(":$old:", 28, shell.image(url))
                AdminField(":$old:", replacement) { replacement = it.take(32) }
                if (replacement != old && replacement.isNotBlank()) GrytButton("Rename", Tone.Neutral) {
                    connection.ask(JSONObject().put("type", "emoji_rename").put("from", old).put("name", replacement))
                }
            }
        }
        if (matches.size > limit) GrytButton("Show more", Tone.Neutral) { limit += 20 }
    }
}
