package chat.gryt.app

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.widget.MediaController
import android.widget.VideoView
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import androidx.compose.foundation.gestures.rememberTransformableState
import androidx.compose.foundation.gestures.transformable
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import java.io.File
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
            "image_deleted", "deleted" -> DeletedFile(file)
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
        if (file.full != null) Video(file, Modifier.fillMaxSize())
        Box(
            Modifier.align(Alignment.TopEnd).padding(6.dp).size(36.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.4f))
                .clickable(role = Role.Button) { full = true }.semantics { contentDescription = "Full screen" },
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.CornersOutFill, 18.dp, Color.White) }
    }
    if (full) Dialog({ full = false }, DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            if (file.full != null) Video(file, Modifier.fillMaxSize())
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
            // true stops the system's "Can't play this video" dialog; the tile stays blank, as in the TS app.
            setOnErrorListener { _, _, _ -> true }
            setVideoURI(Uri.parse(file.full))
            seekTo(1)
        }
    },
    modifier.semantics { contentDescription = file.name },
    onRelease = { it.stopPlayback() },
)

@Composable
fun Picture(shell: Shell, file: MessageFile, size: Pair<Dp, Dp> = box(file), onTap: () -> Unit) {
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

// A file an owner deleted: its name struck through, or an empty tile where a picture was.
@Composable
private fun DeletedFile(file: MessageFile) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    val box = Modifier.clip(shape).background(c.surface).border(1.dp, c.border, shape).semantics(mergeDescendants = true) {}
    if (file.state == "image_deleted") Column(
        box.size(240.dp, 140.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(space(1), Alignment.CenterVertically),
    ) {
        IconView(Icon.ImageFill, 20.dp, c.muted)
        Txt("Image deleted", c.muted, 12.sp)
    }
    else Row(box.padding(space(2)), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(2))) {
        IconView(Icon.FileFill, 18.dp, c.muted)
        val struck = buildAnnotatedString {
            withStyle(SpanStyle(textDecoration = TextDecoration.LineThrough)) { append(file.name) }
            append(" · Deleted")
        }
        Txt(struck, c.muted, 13.sp, oneLine = true)
    }
}

@Composable
private fun Lightbox(shell: Shell, files: List<MessageFile>, start: Int, onClose: () -> Unit) {
    val context = LocalContext.current
    val pager = rememberPagerState(start) { files.size }
    var zoomed by remember(pager.currentPage, files[pager.currentPage].full) { mutableStateOf(false) }
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            HorizontalPager(pager, Modifier.fillMaxSize(), userScrollEnabled = !zoomed) { i ->
                Box(Modifier.fillMaxSize()) {
                    val image = shell.image(files[i].full)
                    if (image == null) Box(Modifier.align(Alignment.Center)) { Spinner(Color.White) }
                    else androidx.compose.runtime.key(files[i].full, image, pager.currentPage == i) {
                        Zoomable(image, files[i].name, onClose) { zoomed = it }
                    }
                }
            }
            Row(Modifier.fillMaxWidth().padding(space(4)), verticalAlignment = Alignment.CenterVertically) {
                Chrome(Icon.XBold, "Close", onClose)
                Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                    if (files.size > 1) Txt("${pager.currentPage + 1} of ${files.size}", Color.White.copy(alpha = 0.6f), 12.sp)
                }
                Chrome(Icon.ShareFill, "Share") { shell.image(files[pager.currentPage].full)?.let { context.sharePicture(it.asAndroidBitmap(), files[pager.currentPage].name) } }
            }
        }
    }
}

@Composable
private fun Chrome(icon: Icon, label: String, onClick: () -> Unit) = Box(
    Modifier.size(44.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.15f))
        .clickable(role = Role.Button, onClick = onClick).semantics { contentDescription = label },
    contentAlignment = Alignment.Center,
) { IconView(icon, 20.dp, Color.White) }

// Pinch or double tap to zoom; while zoomed a drag moves the picture instead of paging.
internal fun boundedPan(image: IntSize, view: IntSize, zoom: Float, offset: Offset): Offset {
    if (view.width <= 0 || view.height <= 0 || image.width <= 0 || image.height <= 0 || zoom <= 1f) return Offset.Zero
    val fit = minOf(view.width.toFloat() / image.width, view.height.toFloat() / image.height)
    val x = ((image.width * fit * zoom - view.width) / 2).coerceAtLeast(0f)
    val y = ((image.height * fit * zoom - view.height) / 2).coerceAtLeast(0f)
    return Offset(if (x == 0f) 0f else offset.x.coerceIn(-x, x), if (y == 0f) 0f else offset.y.coerceIn(-y, y))
}

@Composable
private fun Zoomable(image: ImageBitmap, name: String, onClose: () -> Unit, onZoom: (Boolean) -> Unit) {
    var scale by remember { mutableFloatStateOf(1f) }
    var offset by remember { mutableStateOf(Offset.Zero) }
    var drag by remember { mutableFloatStateOf(0f) }
    var view by remember { mutableStateOf(IntSize.Zero) }
    val source = IntSize(image.width, image.height)
    fun zoom(to: Float, pan: Offset = Offset.Zero) {
        scale = if (to <= 1.02f) 1f else to.coerceAtMost(4f)
        offset = boundedPan(source, view, scale, offset + pan)
        drag = 0f
        onZoom(scale > 1f)
    }
    val state = rememberTransformableState { change, pan, _ -> zoom(scale * change, pan) }
    Image(
        image, name,
        Modifier.fillMaxSize()
            .onSizeChanged { view = it; offset = boundedPan(source, view, scale, offset) }
            .pointerInput(Unit) { detectTapGestures(onDoubleTap = { zoom(if (scale > 1f) 1f else 2.4f) }) }
            .pointerInput(scale > 1f) {
                if (scale == 1f) detectVerticalDragGestures(
                    onDragCancel = { drag = 0f },
                    onDragEnd = {
                        if (scale == 1f && drag >= 96.dp.toPx()) onClose()
                        drag = 0f
                    },
                ) { _, amount -> drag = (drag + amount).coerceAtLeast(0f) }
            }
            .transformable(state, canPan = { scale > 1f })
            .graphicsLayer { scaleX = scale; scaleY = scale; translationX = offset.x; translationY = offset.y + drag },
        contentScale = ContentScale.Fit,
    )
}

// Drawn out as a PNG for the share sheet, since the picture only exists here as pixels.
private fun Context.sharePicture(bitmap: Bitmap, name: String) {
    val file = File(File(cacheDir, "shared").apply { mkdirs() }, name.substringBeforeLast('.') + ".png")
    file.outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
    val send = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, shareable(file)).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    startActivity(Intent.createChooser(send, null))
}
