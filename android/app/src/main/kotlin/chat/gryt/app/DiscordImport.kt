package chat.gryt.app

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.foundation.Image
import android.graphics.BitmapFactory
import chat.gryt.core.trn
import kotlinx.coroutines.sync.withPermit
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.Lang
import chat.gryt.core.tr
import chat.gryt.core.trf
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

data class DiscordDm(val channelId: String, val name: String, val avatarUrl: String?, val messages: Int, val files: Int)

data class DiscordImport(
    val busy: Boolean = false,
    val error: String? = null,
    val dms: List<DiscordDm> = emptyList(),
    val picked: DiscordDm? = null,
    val plan: Pair<Int, Int>? = null,
    val started: Boolean = false,
    val progress: JSONObject? = null,
    val done: JSONObject? = null,
)

private fun fmt(n: Int) = "%,d".format(Locale.forLanguageTag(Lang.code), n)

// Pick the package, pick the chat, import from here.
@Composable
fun DiscordImportSheet(connection: ServerConnection, conversation: Conversation, onClose: () -> Unit) {
    val c = colors
    val d = connection.discord
    val peer = conversation.other?.nickname ?: tr("They")
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var everything by remember { mutableStateOf(false) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        connection.discord = DiscordImport(busy = true)
        scope.launch {
            val dest = File(context.cacheDir, "discord-package.zip")
            val copied = withContext(Dispatchers.IO) { runCatching { context.contentResolver.openInputStream(uri)!!.use { i -> dest.outputStream().use { i.copyTo(it) } } }.isSuccess }
            if (copied) connection.discordOpen(dest.path) else connection.discord = DiscordImport(error = tr("That file couldn’t be read."))
        }
    }
    BottomSheet(onClose, 0.94f) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Txt(tr("Import from Discord"), c.text, 20.sp, weight = FontWeight.W700)
            val done = d.done
            val plan = d.plan
            val picked = d.picked
            when {
                done != null -> {
                    Hint(done.optInt("messages").let { trn(it, "{count} message is in.", "{count} messages are in.", "count" to fmt(it)) })
                    val tooLarge = done.optInt("too_large")
                    val leftOut = done.optJSONArray("left_out")?.objects().orEmpty()
                    if (tooLarge > 0) {
                        val mb = Math.ceil((leftOut.maxOfOrNull { it.optDouble("size", 0.0) } ?: 0.0) / (1024 * 1024)).toInt()
                        Hint(trn(tooLarge, "{count} file was too big for this server, and its message says so. Ask whoever runs it to raise the upload limit to at least {size} MB, then import the same package again.", "{count} files were too big for this server, and their messages say so. Ask whoever runs it to raise the upload limit to at least {size} MB, then import the same package again.", "count" to fmt(tooLarge), "size" to fmt(mb)))
                    }
                    leftOut.forEach { Txt(it.optString("name"), c.muted, 13.sp, oneLine = true) }
                    done.optInt("missing").takeIf { it > 0 }?.let { Hint(trn(it, "{count} file couldn’t be downloaded, and its message says so. A newer package from Discord gets it: import it the same way.", "{count} files couldn’t be downloaded, and their messages say so. A newer package from Discord gets them: import it the same way.", "count" to fmt(it))) }
                    val withFiles = plan?.second ?: 0
                    if (!everything && withFiles > 0) Hint(trn(withFiles, "The {count} message with files is left for your computer. Open Gryt there, go to this chat, and import the same package.", "The {count} messages with files are left for your computer. Open Gryt there, go to this chat, and import the same package.", "count" to fmt(withFiles)))
                    GrytButton(tr("Done"), onClick = onClose)
                }
                d.started -> {
                    Hint(tr("Keep Gryt open until it’s done."))
                    val p = d.progress
                    p?.optDouble("finishes_at")?.takeIf { !it.isNaN() }?.let { at ->
                        Hint(trf("Finishes around {time}.", "time" to DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).format(Instant.ofEpochMilli(at.toLong()).atZone(ZoneId.systemDefault()))))
                    }
                    if (p != null) {
                        Bar(tr("Messages"), p.optJSONObject("messages"))
                        p.optJSONObject("downloaded")?.takeIf { it.optInt("total") > 0 }?.let { Bar(tr("Downloaded"), it) }
                        p.optJSONObject("sent")?.takeIf { it.optInt("total") > 0 }?.let { Bar(tr("Sent to server"), it) }
                    }
                    GrytButton(tr("Stop"), Tone.Neutral, onClick = onClose)
                }
                picked != null && plan != null -> {
                    Hint(trf("Found {name} in your package: {messages} and {files}.", "name" to picked.name, "messages" to trn(picked.messages, "{count} message", "{count} messages", "count" to fmt(picked.messages)), "files" to trn(picked.files, "{count} file", "{count} files", "count" to fmt(picked.files))))
                    Option(tr("Messages now, files on desktop"), trn(plan.first - plan.second, "{count} message imports here in a few minutes. The {files} with files come over when you import the same package in Gryt on your computer.", "{count} messages import here in a few minutes. The {files} with files come over when you import the same package in Gryt on your computer.", "count" to fmt(plan.first - plan.second), "files" to fmt(plan.second)), !everything) { everything = false }
                    Option(tr("Everything on this phone"), trf("All {messages} and {files}. Files download to this phone first, so it needs the space. Wi-Fi is best, and Gryt has to stay open.", "messages" to trn(picked.messages, "{count} message", "{count} messages", "count" to fmt(picked.messages)), "files" to trn(picked.files, "{count} file", "{count} files", "count" to fmt(picked.files))), everything) { everything = true }
                    Hint(trf("Only your side is in your package. {peer} sees yours come in, tagged Discord, and can add theirs from their own package.", "peer" to peer))
                    d.error?.let { Hint(it, danger = true) }
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                        GrytButton(tr("Cancel"), Tone.Neutral, onClick = onClose)
                        GrytButton(tr("Start")) { connection.discordStart(conversation.id, everything, context.cacheDir.path) }
                    }
                }
                d.dms.isNotEmpty() -> {
                    Hint(trn(d.dms.size, "Your package has {count} DM. The one you talk most in is first. Tap the one to import.", "Your package has {count} DMs. The one you talk most in is first. Tap the one to import.", "count" to fmt(d.dms.size)))
                    val duplicates = remember(d.dms) { d.dms.groupingBy { it.name }.eachCount().filterValues { it > 1 }.keys }
                    d.dms.forEach { dm ->
                        Row(
                            Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(c.surfaceRaised).clickable(role = Role.Button) { if (!d.busy) connection.discordPlan(dm) }.padding(12.dp),
                            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            ImportAvatar(dm)
                            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Txt(dm.name, c.text, 15.sp, weight = FontWeight.W700)
                                if (dm.name in duplicates) Txt(dm.channelId, c.muted, 12.sp)
                                Txt(trn(dm.messages, "{count} message from you", "{count} messages from you", "count" to fmt(dm.messages)) + " · " + trn(dm.files, "{count} file", "{count} files", "count" to fmt(dm.files)), c.muted, 12.5.sp)
                            }
                        }
                    }
                    d.error?.let { Hint(it, danger = true) }
                }
                else -> {
                    Hint(trf("Bring your Discord chat with {peer} over. Gryt doesn’t log in to Discord: you ask Discord for a copy of your data, and this phone reads it.", "peer" to peer))
                    Hint(tr("1. In Discord, open Settings → Data & Privacy → Request all of my data."))
                    Hint(tr("2. Tick Account, Messages and Servers. Discord emails you a .zip, usually within a few days."))
                    Hint(tr("3. Choose the .zip here the day the email comes."))
                    d.error?.let { Hint(it, danger = true) }
                    GrytButton(if (d.busy) tr("Reading the package…") else tr("Choose the .zip")) { if (!d.busy) pick.launch(arrayOf("application/zip")) }
                }
            }
        }
    }
}

@Composable
private fun Hint(text: String, danger: Boolean = false) = Txt(text, if (danger) colors.dangerText else colors.muted, 14.sp, lineHeight = 20.sp)

@Composable
private fun Bar(label: String, count: JSONObject?) {
    val c = colors
    val done = count?.optInt("done") ?: 0
    val total = count?.optInt("total") ?: 0
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(Modifier.fillMaxWidth()) {
            Txt(label, c.muted, 13.sp)
            Spacer(Modifier.weight(1f))
            Txt(trf("{number} of {total}", "number" to fmt(done), "total" to fmt(total)), c.muted, 13.sp)
        }
        Box(Modifier.fillMaxWidth().height(6.dp).clip(CircleShape).background(c.surfaceRaised)) {
            Box(Modifier.fillMaxWidth(if (total > 0) done.toFloat() / total else 1f).fillMaxHeight().clip(CircleShape).background(c.accent))
        }
    }
}

@Composable
private fun Option(title: String, sub: String, on: Boolean, pick: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(c.surfaceRaised)
            .border(1.5.dp, if (on) c.accent else c.surfaceRaised, RoundedCornerShape(16.dp))
            .semantics { selected = on }.clickable(role = Role.RadioButton, onClick = pick).padding(14.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.size(20.dp).border(if (on) 6.dp else 2.dp, if (on) c.accent else c.border, CircleShape))
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Txt(title, c.text, 15.5.sp, weight = FontWeight.W700)
            Hint(sub)
        }
    }
}

private val avatarSlots = kotlinx.coroutines.sync.Semaphore(3)
internal val avatarAddress = Regex("""https://cdn[.]discordapp[.]com/avatars/[0-9]{1,24}/[a-zA-Z0-9_]{1,80}[.]png[?]size=64""")

@Composable
private fun ImportAvatar(dm: DiscordDm) {
    val picture by produceState<androidx.compose.ui.graphics.ImageBitmap?>(null, dm.avatarUrl) {
        value = null
        val url = dm.avatarUrl?.takeIf { avatarAddress.matches(it) } ?: return@produceState
        value = avatarSlots.withPermit {
            withContext(Dispatchers.IO) {
                try {
                    val request = java.net.URL(url).openConnection() as javax.net.ssl.HttpsURLConnection
                    try {
                        request.instanceFollowRedirects = false
                        request.connectTimeout = 4000
                        request.readTimeout = 4000
                        if (request.responseCode != 200) return@withContext null
                        val bytes = request.inputStream.use { input ->
                            val buffer = ByteArray(256 * 1024)
                            var used = 0
                            while (used < buffer.size) {
                                val count = input.read(buffer, used, buffer.size - used)
                                if (count < 0) break
                                used += count
                            }
                            if (input.read() != -1) return@withContext null
                            buffer.copyOf(used)
                        }
                        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
                        if (bounds.outWidth !in 1..256 || bounds.outHeight !in 1..256) return@withContext null
                        BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()
                    } finally {
                        request.disconnect()
                    }
                } catch (_: java.io.IOException) {
                    null
                }
            }
        }
    }
    Box(Modifier.size(32.dp).clip(CircleShape).background(colors.surfaceHover), contentAlignment = Alignment.Center) {
        val avatar = picture
        if (avatar != null) Image(avatar, null, Modifier.size(32.dp))
        else Txt(dm.name.take(1).uppercase().ifBlank { "?" }, colors.muted, 15.sp, weight = FontWeight.W800)
    }
}
