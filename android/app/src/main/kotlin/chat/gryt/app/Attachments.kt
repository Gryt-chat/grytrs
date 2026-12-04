package chat.gryt.app

import android.net.Uri
import android.widget.MediaController
import android.widget.VideoView
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PageSize
import androidx.compose.foundation.pager.rememberPagerState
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
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlin.math.min
import kotlin.math.roundToInt

@Composable
fun Attachments(shell: Shell, files: List<MessageFile>) {
    var open by remember { mutableStateOf<Int?>(null) }
    val pictures = files.filter { it.state == "image" }
    Column(Modifier.padding(top = space(2)), verticalArrangement = Arrangement.spacedBy(space(2))) {
        for (file in files) when (file.state) {
            // Two or more pictures go in one gallery, where the first of them would be.
            "image" -> if (pictures.size < 2) Picture(shell, file) { open = 0 } else if (file == pictures[0]) Gallery(shell, pictures) { open = it }
            "video" -> Clip(file)
            "checking" -> Checking(file)
            "refused" -> FileCard(file, "Couldn't be used")
            else -> FileCard(file)
        }
    }
    open?.let { Lightbox(shell, pictures, it) { open = null } }
}

// The phone app's imageBox: a 4:3 guess when the upload has no dimensions.
private fun box(file: MessageFile, available: Float = 300f): Pair<Dp, Dp> {
    if (file.width <= 0 || file.height <= 0) return min(available, 260f).dp to (min(available, 260f) * 3 / 4).roundToInt().dp
    val scale = minOf(available / file.width, 320f / file.height, 1f)
    return (file.width * scale).roundToInt().dp to (file.height * scale).roundToInt().dp
}

// A video plays in the row with the system's own controls, and goes full screen from there.
@Composable
private fun Clip(file: MessageFile) {
    val (w, h) = if (file.width > 0 && file.height > 0) box(file) else 300.dp to 169.dp
    var full by remember { mutableStateOf(false) }
    Box(Modifier.size(w, h).background(colors.surfaceRaised)) {
        Video(file, Modifier.fillMaxSize())
        Box(
            Modifier.align(Alignment.TopEnd).padding(6.dp).size(36.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.4f))
                .clickable(role = Role.Button) { full = true }.semantics { contentDescription = "Full screen" },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.CornersOutFill, 18.dp, Color.White) }
    }
    if (full) Dialog({ full = false }, DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            Video(file, Modifier.fillMaxSize())
            Box(
                Modifier.align(Alignment.TopEnd).padding(space(4)).size(44.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.15f))
                    .clickable(role = Role.Button) { full = false }.semantics { contentDescription = "Close" },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.XBold, 20.dp, Color.White) }
        }
    }
}

@Composable
private fun Video(file: MessageFile, modifier: Modifier) = AndroidView(
    { context ->
        VideoView(context).apply {
            setMediaController(MediaController(context).also { it.setAnchorView(this) })
            setVideoURI(Uri.parse(file.full))
            seekTo(1)
        }
    },
    modifier.semantics { contentDescription = file.name },
    onRelease = { it.stopPlayback() },
)

@Composable
private fun Picture(shell: Shell, file: MessageFile, size: Pair<Dp, Dp> = box(file), onTap: () -> Unit) {
    val (w, h) = size
    val shape = RoundedCornerShape(Radius.md)
    val image = shell.image(file.url)
    val modifier = Modifier.size(w, h).clip(shape).background(colors.surfaceRaised)
    if (image == null) Box(modifier)
    else Image(image, file.name, modifier.clickable(role = Role.Button, onClick = onTap), contentScale = ContentScale.Crop)
}

// The desktop's shape: the first picture's, kept between 4:5 and 16:9, with the next one peeking in.
// shortcut: stops at either end where the TS gallery loops round.
@Composable
private fun Gallery(shell: Shell, files: List<MessageFile>, onTap: (Int) -> Unit) {
    val first = files[0]
    val ratio = if (first.width > 0 && first.height > 0) first.width.toFloat() / first.height else 1f
    val slide = 300.dp - 28.dp
    val height = slide / ratio.coerceIn(4f / 5, 16f / 9)
    val pager = rememberPagerState { files.size }
    val count = "${pager.currentPage + 1} / ${files.size}"
    Column(Modifier.width(300.dp), horizontalAlignment = Alignment.End) {
        HorizontalPager(pager, Modifier.height(height).semantics { stateDescription = count }, pageSize = PageSize.Fixed(slide), pageSpacing = 6.dp) { i ->
            Picture(shell, files[i], slide to height) { onTap(i) }
        }
        Txt(count, colors.muted, 13.sp, Modifier.padding(top = 6.dp, end = 28.dp).clearAndSetSemantics {})
    }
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
private fun Lightbox(shell: Shell, files: List<MessageFile>, start: Int, onClose: () -> Unit) {
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            HorizontalPager(rememberPagerState(start) { files.size }, Modifier.fillMaxSize()) { i ->
                Box(Modifier.fillMaxSize()) {
                    val image = shell.image(files[i].full)
                    if (image == null) Box(Modifier.align(Alignment.Center)) { Spinner(Color.White) }
                    else Image(image, files[i].name, Modifier.fillMaxSize(), contentScale = ContentScale.Fit)
                }
            }
            Box(
                Modifier.align(Alignment.TopEnd).padding(space(4)).size(44.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.15f))
                    .clickable(role = Role.Button, onClick = onClose).semantics { contentDescription = "Close" },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.XBold, 20.dp, Color.White) }
        }
    }
}
