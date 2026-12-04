package chat.gryt.app

import android.graphics.SurfaceTexture
import android.media.MediaCodec
import android.media.MediaFormat
import android.view.Surface
import android.view.TextureView
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.viewinterop.AndroidView
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap

// Frames from the call, handed to whichever tile shows that person's camera or window.
object VideoFeed {
    private val screens = ConcurrentHashMap<String, VideoDecoder>()

    fun show(decoder: VideoDecoder?, user: String, track: Int) {
        if (decoder == null) screens.remove("$user/$track")?.close() else screens["$user/$track"] = decoder
    }

    fun frame(user: String, track: Int, codec: Int, data: ByteArray) {
        if (codec == 1) screens["$user/$track"]?.decode(data)
    }
}

// H.264 in Annex B straight into MediaCodec, drawn on the tile's surface; called on the call's thread.
class VideoDecoder(private val surface: Surface, private val sized: (Float) -> Unit) {
    private var codec: MediaCodec? = null
    private val info = MediaCodec.BufferInfo()

    @Synchronized fun decode(data: ByteArray) {
        val codec = codec ?: start(data) ?: return
        runCatching {
            val i = codec.dequeueInputBuffer(10_000)
            if (i >= 0) {
                codec.getInputBuffer(i)!!.put(data)
                codec.queueInputBuffer(i, 0, data.size, System.nanoTime() / 1000, 0)
            }
            while (true) {
                val o = codec.dequeueOutputBuffer(info, 0)
                if (o == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) aspect(codec.outputFormat)
                else if (o >= 0) codec.releaseOutputBuffer(o, true)
                else break
            }
        }.onFailure { close() }
    }

    private fun start(data: ByteArray): MediaCodec? {
        val units = units(data)
        val sps = units.firstOrNull { it.second == 7 } ?: return null
        val pps = units.firstOrNull { it.second == 8 } ?: return null
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, 1280, 720)
        format.setByteBuffer("csd-0", ByteBuffer.wrap(data, sps.first, sps.third))
        format.setByteBuffer("csd-1", ByteBuffer.wrap(data, pps.first, pps.third))
        return runCatching {
            MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC).apply { configure(format, surface, null, 0); start() }
        }.getOrNull().also { codec = it }
    }

    private fun aspect(f: MediaFormat) {
        val w = if (f.containsKey("crop-right")) f.getInteger("crop-right") - f.getInteger("crop-left") + 1 else f.getInteger(MediaFormat.KEY_WIDTH)
        val h = if (f.containsKey("crop-bottom")) f.getInteger("crop-bottom") - f.getInteger("crop-top") + 1 else f.getInteger(MediaFormat.KEY_HEIGHT)
        if (w > 0 && h > 0) sized(w.toFloat() / h)
    }

    @Synchronized fun close() {
        codec?.let { runCatching { it.stop() }; it.release() }
        codec = null
    }

    companion object {
        // (start code offset, NAL type, length including its start code) for each unit.
        fun units(data: ByteArray): List<Triple<Int, Int, Int>> {
            val starts = mutableListOf<Pair<Int, Int>>()
            var i = 0
            while (i + 3 <= data.size) {
                if (data[i] == 0.toByte() && data[i + 1] == 0.toByte() && data[i + 2] == 1.toByte()) {
                    val from = if (i > 0 && data[i - 1] == 0.toByte()) i - 1 else i
                    starts += from to i + 3
                    i += 3
                } else i++
            }
            return starts.mapIndexedNotNull { n, (from, body) ->
                val end = starts.getOrNull(n + 1)?.first ?: data.size
                if (body < end) Triple(from, data[body].toInt() and 0x1f, end - from) else null
            }
        }
    }
}

// Asks the call for someone's camera (track 0) or window (1 and up) while it's on screen, and draws it.
@Composable
fun VideoView(connection: ServerConnection, user: String, track: Int, modifier: Modifier, fill: Boolean = false) {
    var aspect by remember { mutableStateOf<Float?>(null) }
    DisposableEffect(user, track) { onDispose { VideoFeed.show(null, user, track); connection.watch(user, track, false) } }
    BoxWithConstraints(modifier.clipToBounds().background(Color.Black), contentAlignment = Alignment.Center) {
        val a = aspect ?: (maxWidth / maxHeight)
        val tall = (maxWidth / maxHeight > a) != fill
        val size = if (tall) Modifier.requiredSize(maxHeight * a, maxHeight) else Modifier.requiredSize(maxWidth, maxWidth / a)
        AndroidView(factory = { context ->
            TextureView(context).apply {
                surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                    override fun onSurfaceTextureAvailable(texture: SurfaceTexture, width: Int, height: Int) {
                        VideoFeed.show(VideoDecoder(Surface(texture)) { aspect = it }, user, track)
                        connection.watch(user, track, true)
                    }
                    override fun onSurfaceTextureDestroyed(texture: SurfaceTexture): Boolean {
                        VideoFeed.show(null, user, track)
                        connection.watch(user, track, false)
                        return true
                    }
                    override fun onSurfaceTextureSizeChanged(texture: SurfaceTexture, width: Int, height: Int) {}
                    override fun onSurfaceTextureUpdated(texture: SurfaceTexture) {}
                }
            }
        }, modifier = size)
    }
}
