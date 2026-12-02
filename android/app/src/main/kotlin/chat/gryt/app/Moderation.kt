package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.text.DateFormat
import java.util.Date
import org.json.JSONObject

data class MemberAction(val kind: String, val label: String, val danger: Boolean, val on: Boolean)

data class MemberActions(val id: String, val items: List<MemberAction>, val report: Boolean)

data class Ban(val id: String, val nickname: String?, val reason: String?, val by: String, val createdMs: Long?, val expiresMs: Long?)

data class BanList(val loaded: Boolean, val bans: List<Ban>)

enum class ModKind { Disconnect, Kick, Ban, Report }

data class Moderating(val kind: ModKind, val id: String, val name: String)

fun memberActionsOf(e: JSONObject) = MemberActions(
    e.getString("id"),
    e.getJSONArray("items").objects().map { MemberAction(it.getString("kind"), it.getString("label"), it.optBoolean("danger"), it.optBoolean("on")) },
    e.optBoolean("report"),
)

private fun JSONObject.millis(key: String) = if (isNull(key)) null else getDouble(key).toLong()

fun banListOf(e: JSONObject) = BanList(
    e.optBoolean("loaded"),
    e.getJSONArray("bans").objects().map { Ban(it.getString("id"), it.text("nickname"), it.text("reason"), it.optString("by"), it.millis("created_ms"), it.millis("expires_ms")) },
)

fun moderationOptions(shell: Shell, conn: ServerConnection, member: Member): List<SheetOption> {
    val actions = conn.memberActions?.takeIf { it.id == member.id } ?: return emptyList()
    val open = { kind: ModKind -> shell.moderating = Moderating(kind, member.id, member.name) }
    return actions.items.map { item ->
        SheetOption(item.label, item.danger) {
            when (item.kind) {
                "mute" -> conn.ask(JSONObject(mapOf("type" to "server_mute", "server_user_id" to member.id, "muted" to !item.on)))
                "deafen" -> conn.ask(JSONObject(mapOf("type" to "server_deafen", "server_user_id" to member.id, "deafened" to !item.on)))
                "disconnect" -> open(ModKind.Disconnect)
                "kick" -> open(ModKind.Kick)
                else -> open(ModKind.Ban)
            }
        }
    } + listOfNotNull(SheetOption("Report") { open(ModKind.Report) }.takeIf { actions.report })
}

private val durations = listOf("1h" to "1 hour", "1d" to "1 day", "7d" to "7 days", "30d" to "30 days", "permanent" to "Permanent")

@Composable
fun ModerationSheet(shell: Shell, conn: ServerConnection, target: Moderating) {
    val c = colors
    var reason by remember(target) { mutableStateOf("") }
    var phrase by remember(target) { mutableStateOf("") }
    var duration by remember(target) { mutableStateOf("permanent") }
    var deleteContent by remember(target) { mutableStateOf(true) }
    val name = target.name
    val (title, text, confirm) = when (target.kind) {
        ModKind.Disconnect -> Triple("Disconnect $name?", "This will disconnect $name from the voice channel.", "Disconnect")
        ModKind.Kick -> Triple("Kick $name?", "They will be removed from the server and can rejoin later.", "Kick")
        ModKind.Ban -> Triple("Ban $name?", "They will be removed and cannot rejoin until the ban lifts.", "Ban")
        ModKind.Report -> Triple("Report $name?", "This goes to the moderators of this server, who can see that it came from you. $name is told nothing.", "Report")
    }
    val ready = when (target.kind) {
        ModKind.Ban -> phrase.trim().lowercase() == name.trim().lowercase()
        ModKind.Report -> reason.isNotBlank() && reason.trim().length <= 1000
        else -> true
    }
    Column(
        Modifier.fillMaxSize().background(Scrim).clickable(remember { MutableInteractionSource() }, null) { shell.moderating = null }.imePadding(),
        verticalArrangement = Arrangement.Bottom,
    ) {
        val shape = RoundedCornerShape(topStart = Radius.lg, topEnd = Radius.lg)
        Column(
            Modifier.fillMaxWidth().clip(shape).background(c.surface).clickable(remember { MutableInteractionSource() }, null) {}
                .padding(WindowInsets.navigationBars.asPaddingValues()).padding(space(5)),
            verticalArrangement = Arrangement.spacedBy(space(3)),
        ) {
            Txt(title, c.text, 19.sp, weight = FontWeight.W700)
            Txt(text, c.muted, 14.sp, lineHeight = 20.sp)
            when (target.kind) {
                ModKind.Disconnect -> {}
                ModKind.Kick -> AdminField("Reason (optional — shown to them)", reason, "Spamming the general channel") { reason = it }
                ModKind.Ban -> {
                    AdminField("Reason (optional — shown to them)", reason, "Repeated harassment after a warning") { reason = it }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Txt("Duration", c.text, 13.sp, Modifier.weight(1f), weight = FontWeight.W600)
                        GrytButton(durations.first { it.first == duration }.second, Tone.Neutral, size = ButtonSize.Small) {
                            shell.sheet = Sheet("Duration", null, durations.map { (id, label) -> SheetOption(label) { duration = id } })
                        }
                    }
                    AdminToggle("Delete their messages and reactions", deleteContent) { deleteContent = it }
                    if (!deleteContent) Txt("Their messages stay. Unbanning restores access but never restores deleted messages, so this is the only chance to keep them.", c.muted, 12.sp, lineHeight = 17.sp)
                    AdminField("Type $name to confirm", phrase) { phrase = it }
                }
                ModKind.Report -> {
                    AdminField("What happened?", reason, "Following me between channels and repeating it after I asked them to stop") { reason = it }
                    Txt("${reason.trim().length}/1000", c.muted, 12.sp)
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(space(2))) {
                GrytButton("Cancel", Tone.Neutral, Modifier.weight(1f)) { shell.moderating = null }
                GrytButton(confirm, modifier = Modifier.weight(1f).alpha(if (ready) 1f else 0.5f)) {
                    if (!ready) return@GrytButton
                    val id = target.id
                    conn.ask(
                        when (target.kind) {
                            ModKind.Disconnect -> JSONObject(mapOf("type" to "voice_disconnect", "server_user_id" to id))
                            ModKind.Kick -> JSONObject(mapOf("type" to "kick", "server_user_id" to id, "reason" to reason))
                            ModKind.Ban -> JSONObject(
                                mapOf("type" to "ban", "server_user_id" to id, "name" to name, "phrase" to phrase, "duration" to duration, "reason" to reason, "delete_content" to deleteContent),
                            )
                            ModKind.Report -> JSONObject(mapOf("type" to "report_user", "server_user_id" to id, "reason" to reason))
                        },
                    )
                    shell.moderating = null
                }
            }
        }
    }
}

@Composable
fun BansScreen(shell: Shell, conn: ServerConnection) {
    val c = colors
    LaunchedEffect(Unit) { conn.ask(JSONObject(mapOf("type" to "bans"))) }
    AdminPageFrame("Bans", { shell.settingsPage = null }) {
        val list = conn.bans
        if (list == null || !list.loaded) {
            Txt("Loading…", c.muted, 14.sp)
            return@AdminPageFrame
        }
        Txt(if (list.bans.size == 1) "1 ban" else "${list.bans.size} bans", c.text, 14.sp, weight = FontWeight.W600)
        if (list.bans.isEmpty()) Txt("Nobody is banned from this server.", c.muted, 14.sp)
        list.bans.forEach { BanRow(conn, it) }
    }
}

@Composable
private fun BanRow(conn: ServerConnection, ban: Ban) {
    val c = colors
    val who = ban.nickname ?: ban.id
    val stamp = { ms: Long -> DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(ms)) }
    val length = ban.expiresMs?.let { "until ${stamp(it)}" } ?: "permanent"
    AdminCard {
        Row(horizontalArrangement = Arrangement.spacedBy(space(3))) {
            Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}, verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
                    Txt(who, c.text, 14.sp, weight = FontWeight.W600, oneLine = true)
                    val tone = if (ban.expiresMs == null) c.danger else c.muted
                    Box(Modifier.clip(RoundedCornerShape(Radius.full)).border(1.dp, if (ban.expiresMs == null) c.danger else c.border, RoundedCornerShape(Radius.full)).padding(horizontal = 6.dp, vertical = 2.dp)) {
                        Txt(length, tone, 11.sp, weight = FontWeight.W600)
                    }
                }
                ban.reason?.let { Txt(it, c.text, 12.sp) }
                Txt("${ban.createdMs?.let(stamp).orEmpty()} · by ${ban.by}", c.muted, 12.sp)
            }
            GrytButton("Unban", Tone.Neutral, Modifier.semantics { contentDescription = "Unban $who" }, ButtonSize.Small) {
                conn.ask(JSONObject(mapOf("type" to "unban", "gryt_user_id" to ban.id)))
            }
        }
    }
}
