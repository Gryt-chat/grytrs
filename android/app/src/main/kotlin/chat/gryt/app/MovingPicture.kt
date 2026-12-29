package chat.gryt.app

import android.animation.ValueAnimator
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.ImageDecoder
import android.graphics.PorterDuff
import android.graphics.drawable.AnimatedImageDrawable
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import java.nio.ByteBuffer

// Every picture ticks at the same moment, so they share the frames they redraw.
private const val TICK = 40L

// A GIF or moving WebP. It runs only while something on screen keeps reading it, and draws away from the main thread.
class MovingPicture private constructor(private val drawable: AnimatedImageDrawable) {
    private val w = drawable.intrinsicWidth
    private val h = drawable.intrinsicHeight
    val bytes = w * h * 4L * 3
    private val bitmaps by lazy { Array(3) { Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888) } }
    private var turn = 0
    @Volatile private var read = 0L
    private var shown = 0L
    private var running = false
    private var frame by mutableStateOf<ImageBitmap?>(null)

    init { drawable.repeatCount = AnimatedImageDrawable.REPEAT_INFINITE }

    fun current(): ImageBitmap? {
        read = SystemClock.uptimeMillis()
        // Android turns this off for people who've asked for less motion.
        if (!running && ValueAnimator.areAnimatorsEnabled()) {
            running = true
            drawer.post { drawable.start(); tick() }
        }
        return frame
    }

    // The drawable's own frame callbacks stop after a few when it's drawn into a bitmap, so this asks it instead.
    private fun tick() {
        draw()
        if (SystemClock.uptimeMillis() - read < 1500) drawer.postAtTime(::tick, (SystemClock.uptimeMillis() / TICK + 1) * TICK)
        else {
            drawable.stop()
            main.post { running = false }
        }
    }

    // The same frame again isn't shown again, except once a second to learn if anything still reads it.
    private fun draw() {
        val next = (turn + 1) % bitmaps.size
        val bitmap = bitmaps[next]
        Canvas(bitmap).run {
            drawColor(0, PorterDuff.Mode.CLEAR)
            drawable.setBounds(0, 0, w, h)
            drawable.draw(this)
        }
        val now = SystemClock.uptimeMillis()
        if (frame != null && now - shown < 1000 && bitmap.sameAs(bitmaps[turn])) return
        shown = now
        turn = next
        frame = bitmap.asImageBitmap()
    }

    companion object {
        private val main = Handler(Looper.getMainLooper())
        private val drawer by lazy { Handler(HandlerThread("moving-pictures").apply { start() }.looper) }

        // From Android 9. Older ones show the first frame.
        fun from(bytes: ByteArray): MovingPicture? {
            val gif = bytes.size > 12 && bytes.decodeToString(0, 4) == "GIF8"
            val webp = bytes.size > 21 && bytes.decodeToString(0, 4) == "RIFF" && bytes.decodeToString(8, 16) == "WEBPVP8X" && bytes[20].toInt() and 2 != 0
            if (Build.VERSION.SDK_INT < 28 || !gif && !webp) return null
            return runCatching {
                ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
                    decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                    val side = maxOf(info.size.width, info.size.height)
                    if (side > 900) decoder.setTargetSize((info.size.width * 900 / side).coerceAtLeast(1), (info.size.height * 900 / side).coerceAtLeast(1))
                } as? AnimatedImageDrawable
            }.getOrNull()?.let(::MovingPicture)
        }
    }
}
