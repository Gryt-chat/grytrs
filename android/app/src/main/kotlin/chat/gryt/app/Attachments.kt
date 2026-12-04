package chat.gryt.app

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlin.math.min
import kotlin.math.roundToInt

@Composable
fun Attachments(shell: Shell, files: List<MessageFile>) {
    var open by remember { mutableStateOf<MessageFile?>(null) }
    Column(Modifier.padding(top = space(2)), verticalArrangement = Arrangement.spacedBy(space(2))) {
        for (file in files) when (file.state) {
            "image" -> Picture(shell, file) { open = file }
            "checking" -> Checking(file)
            "refused" -> FileCard(file, "Couldn't be used")
            else -> FileCard(file)
        }
    }
    open?.let { Lightbox(shell, it) { open = null } }
}

// The phone app's imageBox: a 4:3 guess when the upload has no dimensions.
private fun box(file: MessageFile, available: Float = 300f): Pair<Dp, Dp> {
    if (file.width <= 0 || file.height <= 0) return min(available, 260f).dp to (min(available, 260f) * 3 / 4).roundToInt().dp
    val scale = minOf(available / file.width, 320f / file.height, 1f)
    return (file.width * scale).roundToInt().dp to (file.height * scale).roundToInt().dp
}

@Composable
private fun Picture(shell: Shell, file: MessageFile, onTap: () -> Unit) {
    val (w, h) = box(file)
    val shape = RoundedCornerShape(Radius.md)
    val image = shell.image(file.url)
    val modifier = Modifier.size(w, h).clip(shape).background(colors.surfaceRaised)
    if (image == null) Box(modifier)
    else Image(image, file.name, modifier.clickable(role = Role.Button, onClick = onTap), contentScale = ContentScale.Crop)
}

@Composable
private fun Checking(file: MessageFile) {
    val c = colors
    Row(
        Modifier.heightIn(min = 56.dp).clip(RoundedCornerShape(Radius.md)).background(c.surfaceRaised).padding(space(2))
            .semantics(mergeDescendants = true) { contentDescription = "${file.name}, still being checked" },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        Spinner(c.muted, 18.dp)
        Txt("Checking…", c.muted, 13.sp)
    }
}

@Composable
private fun FileCard(file: MessageFile, note: String? = null) {
    val c = colors
    Row(
        Modifier.clip(RoundedCornerShape(Radius.md)).background(c.surfaceRaised).padding(space(2)).semantics(mergeDescendants = true) {},
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        IconView(Icon.FileFill, 20.dp, c.muted)
        Column {
            Txt(file.name, c.text, 14.sp, oneLine = true)
            val detail = listOfNotNull(note, file.size.ifEmpty { null }).joinToString(" · ")
            if (detail.isNotEmpty()) Txt(detail, c.muted, 12.sp)
        }
    }
}

@Composable
private fun Lightbox(shell: Shell, file: MessageFile, onClose: () -> Unit) {
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            val image = shell.image(file.full)
            if (image == null) Box(Modifier.align(Alignment.Center)) { Spinner(Color.White) }
            else Image(image, file.name, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
            Box(
                Modifier.align(Alignment.TopEnd).padding(space(4)).size(44.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.15f))
                    .clickable(role = Role.Button, onClick = onClose).semantics { contentDescription = "Close" },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.XBold, 20.dp, Color.White) }
        }
    }
}
