package chat.gryt.app

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.trf
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID

const val MAX_ATTACHMENTS = 10

class StagedFile(val name: String, val json: JSONObject, val preview: ImageBitmap?) {
    val id: String = UUID.randomUUID().toString()
}

// Where the camera app writes a photo; it's handed over through the FileProvider in the manifest.
fun newShot(context: Context): File = File(File(context.cacheDir, "camera").apply { mkdirs() }, "${UUID.randomUUID()}.jpg")

fun Context.shareable(file: File): Uri = androidx.core.content.FileProvider.getUriForFile(this, "$packageName.files", file)

// Copies go in their own folder, so the name the server sees is the one picked.
fun stage(context: Context, uri: Uri, photo: Boolean = false): StagedFile? = runCatching {
    val resolver = context.contentResolver
    val picked = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }
        ?: uri.lastPathSegment?.substringAfterLast('/') ?: "file"
    val type = resolver.getType(uri) ?: "application/octet-stream"
    val folder = File(context.cacheDir, UUID.randomUUID().toString()).apply { mkdirs() }
    val original = File(folder, picked)
    resolver.openInputStream(uri)!!.use { input -> original.outputStream().use { input.copyTo(it) } }
    val (file, mime) = if (photo && type.startsWith("image/") && type != "image/gif") redrawn(original, type == "image/png") else original to type
    val json = JSONObject(mapOf("path" to file.path, "name" to file.name, "mime" to mime))
    var preview: ImageBitmap? = null
    if (mime.startsWith("image/")) {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.path, bounds)
        val turned = ExifInterface(file.path).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1) in 5..8
        if (bounds.outWidth > 0) {
            json.put("width", if (turned) bounds.outHeight else bounds.outWidth).put("height", if (turned) bounds.outWidth else bounds.outHeight)
            val sample = Integer.highestOneBit(maxOf(1, minOf(bounds.outWidth, bounds.outHeight) / 168))
            val small = BitmapFactory.decodeFile(file.path, BitmapFactory.Options().apply { inSampleSize = sample })
            small?.let { json.put("colours", sixColours(upright(it, ExifInterface(file.path).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1)))) }
            preview = small?.asImageBitmap()
        }
    } else if (mime.startsWith("video/")) {
        val r = MediaMetadataRetriever()
        val frame = try { r.setDataSource(file.path); r.frameAtTime } finally { r.release() }
        if (frame != null) {
            json.put("width", frame.width).put("height", frame.height)
            preview = frame.asImageBitmap()
        }
    }
    StagedFile(file.name, json, preview)
}.getOrNull()

// What others see while the picture is on its way: three by two of it, or two by three when it's tall.
fun sixColours(b: Bitmap): JSONArray {
    val (cols, rows) = if (b.width >= b.height) 3 to 2 else 2 to 3
    return JSONArray((0 until cols * rows).map { i ->
        val (w, h) = maxOf(1, b.width / cols) to maxOf(1, b.height / rows)
        val part = IntArray(w * h).also { b.getPixels(it, 0, w, i % cols * w, i / cols * h, w, h) }.filter { it ushr 24 > 31 }
        if (part.isEmpty()) JSONObject.NULL else "#%02x%02x%02x".format(part.sumOf { it shr 16 and 255 } / part.size, part.sumOf { it shr 8 and 255 } / part.size, part.sumOf { it and 255 } / part.size)
    })
}

// BitmapFactory ignores the EXIF orientation, so a phone photo would draw on its side.
fun decodeUpright(bytes: ByteArray, side: Int = 0): Bitmap? {
    val how = BitmapFactory.Options()
    if (side > 0) {
        how.inJustDecodeBounds = true
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, how)
        how.inJustDecodeBounds = false
        how.inSampleSize = (minOf(how.outWidth, how.outHeight) / side).coerceAtLeast(1).takeHighestOneBit()
    }
    val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, how) ?: return null
    val orientation = runCatching { ExifInterface(bytes.inputStream()).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1) }.getOrDefault(1)
    return upright(bitmap, orientation)
}

private fun upright(bitmap: Bitmap, orientation: Int): Bitmap {
    val m = Matrix()
    when (orientation) {
        2 -> m.postScale(-1f, 1f)
        3 -> m.postRotate(180f)
        4 -> m.postScale(1f, -1f)
        5 -> m.apply { postRotate(90f); postScale(-1f, 1f) }
        6 -> m.postRotate(90f)
        7 -> m.apply { postRotate(270f); postScale(-1f, 1f) }
        8 -> m.postRotate(270f)
        else -> return bitmap
    }
    return Bitmap.createBitmap(bitmap, 0, 0, bitmap.width, bitmap.height, m, true)
}

// Drawn again rather than passed through, which drops the location a camera writes into the file.
private fun redrawn(original: File, png: Boolean): Pair<File, String> {
    val bitmap = upright(BitmapFactory.decodeFile(original.path)!!, ExifInterface(original.path).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1))
    val file = File(original.parentFile, if (png) "photo.png" else "photo.jpg")
    file.outputStream().use { bitmap.compress(if (png) Bitmap.CompressFormat.PNG else Bitmap.CompressFormat.JPEG, 90, it) }
    if (file != original) original.delete()
    return file to if (png) "image/png" else "image/jpeg"
}

@Composable
fun StagedStrip(files: List<StagedFile>, busy: Boolean, onRemove: (StagedFile) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = space(3), vertical = space(2)), horizontalArrangement = Arrangement.spacedBy(space(2))) {
        for (f in files) Box(Modifier.padding(top = 6.dp, end = 6.dp)) {
            val tile = Modifier.size(56.dp).clip(shape).alpha(if (busy) 0.5f else 1f)
            if (f.preview != null) Image(f.preview, f.name, tile, contentScale = ContentScale.Crop)
            else Column(
                tile.background(c.surfaceRaised).border(1.dp, c.border, shape).padding(4.dp).semantics(mergeDescendants = true) {},
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                IconView(Icon.FileFill, 18.dp, c.muted)
                Txt(f.name, c.muted, 9.sp, oneLine = true)
            }
            if (busy) Box(Modifier.size(56.dp), contentAlignment = Alignment.Center) { Spinner(c.text, 18.dp) }
            else Box(
                Modifier.align(Alignment.TopEnd).offset(6.dp, (-6).dp).size(22.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
                    .clickable(role = Role.Button) { onRemove(f) }.semantics { contentDescription = trf("Remove {name}", "name" to f.name) },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.XBold, 12.dp, c.text) }
        }
    }
}
