package chat.gryt.app

import android.media.MediaPlayer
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.msg
import chat.gryt.core.tr

private val LEVELS = listOf("all" to msg("Everything"), "mentions" to msg("Only mentions"), "none" to msg("Nothing"))
private val LOUDNESS = mapOf("none" to 0, "mentions" to 1, "all" to 2)

fun pickServerLevel(shell: Shell, server: JoinedServer) {
    val now = shell.notify?.servers?.get(server.host)
    val option = { level: String?, label: String -> SheetOption(if (level == now) "$label ✓" else label) { shell.setNotify(mapOf("host" to server.host) + (level?.let { mapOf("level" to it) } ?: emptyMap())) } }
    shell.sheet = Sheet(server.name, tr("Notifications"), listOf(option(null, tr("Default"))) + LEVELS.map { (value, label) -> option(value, tr(label)) })
}

private fun serverLine(global: String, own: String?): String = when {
    (LOUDNESS[global] ?: 2) < (LOUDNESS[own ?: "all"] ?: 2) ->
        if (global == "none") tr("Muted by your notification level") else tr("Limited to mentions by your notification level")
    own != null -> LEVELS.firstOrNull { it.first == own }?.second?.let(::tr) ?: own
    else -> tr("Default")
}

@Composable
fun NotificationsScreen(shell: Shell) {
    val c = colors
    val prefs = shell.notify
    val global = prefs?.global ?: "all"
    LaunchedEffect(Unit) { shell.openNotify() }
    Column(Modifier.fillMaxSize().background(c.bg)) {
        YouHeader(tr("Notifications")) { shell.youPage = null }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(5))) {
            Group(tr("Notification level"), tr("Applies to every server. It can only quieten one, never make one louder — a server you have already muted stays muted.")) {
                for ((value, label) in LEVELS) ChoiceRow(tr(label), null, global == value) { shell.setNotify(mapOf("level" to value)) }
            }
            Group(tr("Message sound"), tr("Plays while Gryt is open. With the app closed, a notification uses the phone’s own sound.")) {
                SoundPicker(shell, "message", prefs?.messageSounds.orEmpty(), prefs?.messageSound)
            }
            Group(tr("Ringtone"), tr("Plays while somebody is calling you. Tap one to hear it.")) {
                SoundPicker(shell, "ring", prefs?.ringtones.orEmpty(), prefs?.ringtone)
            }
            Group(tr("Per server"), tr("How loud each server is on its own. Set from its long-press menu too — this is the same setting, in one place.")) {
                if (shell.servers.isEmpty()) Empty(tr("No servers yet. Join one and it will show up here."))
                for (server in shell.servers) {
                    YouRow(server.name, serverLine(global, prefs?.servers?.get(server.host))) {
                        pickServerLevel(shell, server)
                    }
                }
            }
            Group(tr("When the app is closed"), tr("A server you turn on here can wake this phone for whatever your notification settings let through. The others never reach the push service at all.")) {
                if (shell.servers.isEmpty()) Empty(tr("No servers yet."))
                for (server in shell.servers) {
                    val choice = shell.pushChoices[server.host]
                    SwitchRow(server.name, choice?.let { if (it) tr("On") else tr("Off") } ?: tr("Not asked yet"), choice == true) { shell.answerPush(server.host, it) }
                }
            }
            Group(tr("Message text"), tr("Shows the first line of a direct message in its notification. It’s sealed on the sender’s device to this phone, so the server and the push service never see it.")) {
                SwitchRow(tr("Show message text"), null, prefs?.dmText ?: true) { shell.setNotify(mapOf("dm_text" to it)) }
            }
            Spacer(Modifier.height(Bar.space()))
        }
    }
}

// USAGE_NOTIFICATION follows the ringer, so a phone on silent stays silent.
fun playSound(context: android.content.Context, name: String, delayMs: Long = 0) {
    val res = context.resources.getIdentifier(name.replace('-', '_'), "raw", context.packageName).takeIf { it != 0 } ?: return
    val attrs = android.media.AudioAttributes.Builder().setUsage(android.media.AudioAttributes.USAGE_NOTIFICATION).build()
    android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({
        MediaPlayer.create(context, res, attrs, 0)?.apply { setOnCompletionListener { it.release() }; start() }
    }, delayMs)
}

@Composable
private fun SoundPicker(shell: Shell, kind: String, presets: List<Pair<String, String>>, chosen: String?) {
    val context = LocalContext.current
    for ((id, label) in presets) ChoiceRow(label, null, chosen == id) {
        shell.setSound(if (kind == "ring") "ringtone" else "message_sound", id.takeIf { it != presets.first().first })
        MediaPlayer.create(context, soundRes(context, kind, id))?.apply { setOnCompletionListener { it.release() }; start() }
    }
}

@Composable
private fun Group(title: String, hint: String, content: @Composable ColumnScope.() -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.lg)
    Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
        Txt(title.uppercase(), c.muted, 13.sp, Modifier.padding(horizontal = space(1)), weight = FontWeight.W600, letterSpacing = 0.6.sp)
        Txt(hint, c.muted, 13.sp, Modifier.padding(horizontal = space(1)), lineHeight = 18.sp)
        Column(Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape), content = content)
    }
}

@Composable
private fun Empty(text: String) = Txt(text, colors.muted, 13.sp, Modifier.padding(space(4)))

@Composable
fun SwitchRow(label: String, detail: String?, on: Boolean, onChange: (Boolean) -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().semantics { toggleableState = ToggleableState(on) }.clickable(role = Role.Switch) { onChange(!on) }
            .padding(horizontal = space(4), vertical = space(3)),
        horizontalArrangement = Arrangement.spacedBy(space(3)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(label, c.text, 16.sp, weight = FontWeight.W500, maxLines = 1)
            detail?.let { Txt(it, c.muted, 13.sp) }
        }
        Box(
            Modifier.width(44.dp).height(26.dp).clip(CircleShape).background(if (on) c.accent else c.surfaceRaised).border(1.dp, c.border, CircleShape).padding(3.dp),
            contentAlignment = if (on) Alignment.CenterEnd else Alignment.CenterStart,
        ) { Box(Modifier.size(20.dp).clip(CircleShape).background(if (on) c.onAccent else c.muted)) }
    }
}
