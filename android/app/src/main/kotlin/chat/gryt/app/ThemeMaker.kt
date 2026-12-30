package chat.gryt.app

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import android.util.Base64
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.msg
import chat.gryt.core.tr
import chat.gryt.core.trf
import org.json.JSONObject
import java.io.File
import java.nio.ByteBuffer
import java.util.UUID
import kotlin.math.min

val PICTURES = msg("Pictures")
private const val LOOKED = 64
private const val TURNED = 1200
private const val LARGEST = 2560

class ThemeHalf(val file: File, val small: String, val shown: Bitmap, val made: Boolean = false)

data class ThemeMaking(val light: ThemeHalf? = null, val dark: ThemeHalf? = null, val leads: List<List<String>> = emptyList(), val pick: Int = 0, val busy: Boolean = false) {
    fun side(night: Boolean) = if (night) dark else light
    fun with(night: Boolean, half: ThemeHalf?) = if (night) copy(dark = half) else copy(light = half)

    fun command(type: String): JSONObject? {
        val (day, night) = (light ?: return null) to (dark ?: return null)
        return JSONObject(mapOf("type" to type, "light" to day.small, "dark" to night.small, "light_path" to day.file.path, "dark_path" to night.file.path, "pick" to pick))
    }
}

private fun Bitmap.rgba(side: Int): ByteArray = ByteBuffer.allocate(side * side * 4).also { Bitmap.createScaledBitmap(this, side, side, true).copyPixelsToBuffer(it) }.array()

private fun half(context: Context, square: Bitmap, made: Boolean): ThemeHalf {
    val file = File(context.cacheDir, "${UUID.randomUUID()}.jpg")
    file.outputStream().use { square.compress(Bitmap.CompressFormat.JPEG, 92, it) }
    return ThemeHalf(file, Base64.encodeToString(square.rgba(LOOKED), Base64.NO_WRAP), square, made)
}

// The middle square, upright and as large as a screen needs.
fun themeHalf(context: Context, uri: Uri): ThemeHalf? = runCatching {
    val whole = if (Build.VERSION.SDK_INT >= 28) ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { d, info, _ ->
        d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        val short = min(info.size.width, info.size.height)
        if (short > LARGEST) d.setTargetSize(info.size.width * LARGEST / short, info.size.height * LARGEST / short)
    } else context.contentResolver.openInputStream(uri)!!.use { BitmapFactory.decodeStream(it)!! }
    val side = min(whole.width, whole.height)
    half(context, Bitmap.createBitmap(whole, (whole.width - side) / 2, (whole.height - side) / 2, side, side).copy(Bitmap.Config.ARGB_8888, false), false)
}.getOrNull()

fun themeRaw(context: Context, from: Bitmap, dark: Boolean): File? = runCatching {
    File(context.cacheDir, "${if (dark) "dark" else "light"}-${UUID.randomUUID()}").also { it.writeBytes(from.rgba(TURNED)) }
}.getOrNull()

fun themeUnraw(context: Context, file: File): ThemeHalf? = runCatching {
    val square = Bitmap.createBitmap(TURNED, TURNED, Bitmap.Config.ARGB_8888).also { it.copyPixelsFromBuffer(ByteBuffer.wrap(file.readBytes())) }
    half(context, square, true)
}.getOrNull()

private fun Modifier.dashed(color: Color) = drawBehind {
    val line = 1.dp.toPx()
    drawRoundRect(color, cornerRadius = CornerRadius(Radius.md.toPx()), style = Stroke(line, pathEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 3.dp.toPx()))))
}

@Composable
fun ThemeMakerTile(shell: Shell, modifier: Modifier) {
    val c = colors
    Column(modifier.semantics(mergeDescendants = true) { contentDescription = tr("Make a theme from pictures") }.clickable(role = Role.Button) { shell.making = ThemeMaking() }, verticalArrangement = Arrangement.spacedBy(5.dp)) {
        Box(Modifier.fillMaxWidth().aspectRatio(0.6f).dashed(c.muted), contentAlignment = Alignment.Center) { IconView(Icon.ImageFill, 24.dp, c.muted) }
        Txt(tr(PICTURES), c.text, 12.sp, weight = FontWeight.W500, oneLine = true)
    }
}

@Composable
fun ThemeMaker(shell: Shell, modifier: Modifier) {
    val c = colors
    val making = shell.making ?: return
    val context = LocalContext.current
    Column(modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            Box(Modifier.size(40.dp).clip(RoundedCornerShape(Radius.full)).background(c.surfaceRaised).semantics { contentDescription = tr("Back") }.clickable(role = Role.Button, onClick = shell::stopMaking), contentAlignment = Alignment.Center) { IconView(Icon.CaretLeftBold, 18.dp, c.text) }
            Txt(tr("Make a theme"), c.text, 20.sp, weight = FontWeight.W700)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Well(shell, tr("Light picture"), false, making.light, Modifier.weight(1f))
            Well(shell, tr("Dark picture"), true, making.dark, Modifier.weight(1f))
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (making.leads.isEmpty()) Txt(tr("One picture is enough. The other one is made from it."), c.muted, 13.sp, Modifier.weight(1f), lineHeight = 18.sp)
            making.leads.forEachIndexed { at, (day, night) ->
                val on = at == making.pick
                Box(
                    Modifier.size(48.dp).semantics { contentDescription = trf("Colour {number}", "number" to at + 1); selected = on }.clickable(role = Role.Button) { shell.pickThemeLead(at) }.padding(4.dp)
                        .border(2.dp, if (on) c.text else Color.Transparent, RoundedCornerShape(Radius.full)).padding(4.dp).clip(RoundedCornerShape(Radius.full)),
                ) {
                    // Half in each mode's colour, since the light and the dark app get their own.
                    Row(Modifier.fillMaxSize()) { for (hex in listOf(day, night)) Box(Modifier.weight(1f).fillMaxHeight().background(parseHex(hex) ?: Color.Gray)) }
                }
            }
            if (making.leads.isNotEmpty()) Spacer(Modifier.weight(1f))
            GrytButton(if (making.busy) tr("One moment\u2026") else tr("Use this theme"), onClick = shell::wearTheme)
        }
        Box(Modifier.fillMaxWidth().height(1.dp).background(c.border))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Txt(tr("Let an AI draw them"), c.text, 15.sp, Modifier.weight(1f), weight = FontWeight.W700)
            GrytButton(tr("Copy prompt"), Tone.Neutral) {
                context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(tr("Prompt"), shell.themePrompt))
                // Android 13 and later show their own note that something was copied.
                if (Build.VERSION.SDK_INT < 33) shell.show(tr("Copied"))
            }
        }
        Txt(tr("Paste the prompt into an image generator and add what it should show. You get a day and a night picture to put here."), c.muted, 13.sp, lineHeight = 18.sp)
        Txt(tr("Theme pictures aren\u2019t end-to-end encrypted."), c.muted, 13.sp, Modifier.padding(bottom = 16.dp), lineHeight = 18.sp)
    }
}

@Composable
private fun Well(shell: Shell, label: String, dark: Boolean, half: ThemeHalf?, modifier: Modifier) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri -> uri?.let { shell.addThemePicture(it, dark) } }
    Column(
        modifier.semantics(mergeDescendants = true) { contentDescription = if (dark) tr("Choose the dark picture") else tr("Choose the light picture") }.clickable(role = Role.Button) { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Txt(label, c.text, 13.sp, weight = FontWeight.W700)
        Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(shape).background(c.surfaceRaised).then(if (half == null) Modifier.dashed(c.muted) else Modifier.border(1.dp, c.border, shape)), contentAlignment = Alignment.Center) {
            if (half == null) IconView(Icon.ImageFill, 24.dp, c.muted) else Image(half.shown.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            if (half?.made == true) Txt(tr("Made for you"), Color.White, 12.sp, Modifier.align(Alignment.BottomStart).padding(8.dp).background(Color.Black.copy(alpha = 0.7f), RoundedCornerShape(Radius.full)).padding(horizontal = 10.dp, vertical = 3.dp))
        }
    }
}
