package chat.gryt.app

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.ui.Alignment
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

data class IncomingShare(val text: String?, val files: List<SharedFile>)

data class SharedFile(val uri: Uri, val name: String?)

fun readShare(context: Context, intent: Intent): IncomingShare? {
    if (intent.action != Intent.ACTION_SEND && intent.action != Intent.ACTION_SEND_MULTIPLE) return null
    val uris = if (intent.action == Intent.ACTION_SEND) listOfNotNull(streamOf(intent)) else streamsOf(intent).orEmpty()
    val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.trim()?.ifEmpty { null }
        ?: intent.getStringExtra(Intent.EXTRA_SUBJECT)?.trim()?.ifEmpty { null }
    val files = uris.take(4).map { SharedFile(it, nameOf(context, it)) }
    return if (text == null && files.isEmpty()) null else IncomingShare(text, files)
}

@Suppress("DEPRECATION")
private fun streamOf(intent: Intent): Uri? =
    if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java) else intent.getParcelableExtra(Intent.EXTRA_STREAM)

@Suppress("DEPRECATION")
private fun streamsOf(intent: Intent): List<Uri>? =
    if (Build.VERSION.SDK_INT >= 33) intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java) else intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)

private fun nameOf(context: Context, uri: Uri): String? = try {
    context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
        val column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        if (column >= 0 && cursor.moveToFirst()) cursor.getString(column) else null
    }
} catch (_: Exception) {
    null
}

@Composable
fun ShareSheet(shell: Shell, share: IncomingShare) {
    val c = colors
    val card = RoundedCornerShape(26.dp)
    BackHandler { shell.share = null }
    Column(
        Modifier.fillMaxSize().background(Scrim).clickable(remember { MutableInteractionSource() }, null) { shell.share = null }
            .padding(WindowInsets.systemBars.union(WindowInsets.ime).asPaddingValues()).padding(space(3.5f)),
        verticalArrangement = Arrangement.Bottom,
    ) {
        Column(
            Modifier.fillMaxWidth().clip(card).background(c.surface).border(1.dp, c.border, card)
                .clickable(remember { MutableInteractionSource() }, null) {}.padding(space(5)),
            verticalArrangement = Arrangement.spacedBy(space(3)),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Txt("Share to", c.text, 21.sp, Modifier.weight(1f), weight = FontWeight.W700)
                Box(Modifier.size(34.dp).semantics { contentDescription = "Close" }.clickable(role = Role.Button) { shell.share = null }, contentAlignment = Alignment.Center) {
                    IconView(Icon.XBold, 18.dp, c.muted)
                }
            }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md)).background(c.surfaceRaised).padding(space(3)), verticalArrangement = Arrangement.spacedBy(space(1.5f))) {
                share.text?.let { Txt(it, c.text, 14.sp, maxLines = 4) }
                share.files.forEach { Txt(it.name ?: "A file", c.muted, 13.sp, oneLine = true) }
            }
            if (share.text == null) {
                Txt("Gryt can’t send files from this app yet. Share them from the Gryt app on your computer for now.", c.muted, 13.sp)
            } else {
                val ready = shell.servers.mapNotNull { s -> shell.connections[s.host]?.let { s to it } }
                LazyColumn(Modifier.fillMaxWidth().heightIn(max = 340.dp)) {
                    if (ready.all { (_, conn) -> conn.channels.isEmpty() }) {
                        item { Txt(if (shell.servers.isEmpty()) "Add a server first, then share again." else "Waiting for your servers to connect…", c.muted, 13.sp, Modifier.padding(vertical = space(2))) }
                    }
                    ready.forEach { (server, conn) ->
                        item(key = server.host) { SectionLabel(server.name) }
                        items(conn.channels.filter { it.kind == "text" }, key = { "${server.host}/${it.id}" }) { channel ->
                            DestinationRow("# ${channel.name}") { shell.shareTo(server.host, channel.id) }
                        }
                    }
                }
                if (share.files.isNotEmpty()) Txt("Gryt can’t send files from this app yet, so only the text goes.", c.muted, 12.sp)
            }
        }
    }
}

@Composable
private fun DestinationRow(title: String, onClick: () -> Unit) {
    Txt(
        title, colors.text, 15.sp,
        Modifier.fillMaxWidth().clip(RoundedCornerShape(Radius.md)).clickable(role = Role.Button, onClick = onClick).padding(vertical = space(2.5f), horizontal = space(2)),
        weight = FontWeight.W600, oneLine = true,
    )
}
