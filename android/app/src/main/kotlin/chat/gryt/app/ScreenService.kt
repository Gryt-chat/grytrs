package chat.gryt.app

import android.app.*
import android.content.Context
import android.content.Intent
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Surface
import chat.gryt.core.GrytSession
import chat.gryt.core.tr
import kotlin.math.min

internal fun screenSize(width: Int, height: Int): Pair<Int, Int> {
    val scale = min(1.0, min(1280.0 / maxOf(width, height), 720.0 / minOf(width, height)))
    fun aligned(value: Int) = ((value * scale).toInt() / 16).coerceAtLeast(1) * 16
    return aligned(width) to aligned(height)
}

class ScreenService : Service() {
    private class Request(val owner: ServerConnection, val session: GrytSession, val failed: (String) -> Unit) {
        val id = java.util.UUID.randomUUID().toString()
        var stop: (() -> Unit)? = null
        var announced = false
    }

    companion object {
        private var current: Request? = null

        fun start(context: Context, owner: ServerConnection, session: GrytSession, consent: Intent, failed: (String) -> Unit) {
            if (current != null) return failed(tr("A screen share is already active."))
            val request = Request(owner, session, failed)
            current = request
            owner.sharing = true
            try {
                context.startForegroundService(Intent(context, ScreenService::class.java).putExtra("request", request.id).putExtra("consent", consent))
            } catch (_: Exception) {
                stop(owner)
                failed(tr("Couldn't start screen sharing."))
            }
        }

        fun stop(owner: ServerConnection) {
            val request = current?.takeIf { it.owner === owner } ?: return
            current = null
            owner.sharing = false
            request.stop?.invoke()
            if (request.announced) owner.announceScreen(false)
        }
    }

    private var active: Request? = null
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var encoder: MediaCodec? = null
    private var surface: Surface? = null
    private val handler = Handler(Looper.getMainLooper())

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val request = current
        if (intent?.action == "stop") {
            active?.let { stop(it.owner) }
            if (active == null) stopSelf(startId)
            return START_NOT_STICKY
        }
        if (request == null || intent == null) {
            stopSelf(startId)
            return START_NOT_STICKY
        }
        if (intent.getStringExtra("request") != request.id) return START_NOT_STICKY
        active = request
        request.stop = {
            release()
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf(startId)
        }
        try {
            val channel = "screen-share"
            getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(channel, tr("Screen sharing"), NotificationManager.IMPORTANCE_LOW)
            )
            val end = PendingIntent.getService(this, 0, Intent(this, ScreenService::class.java).setAction("stop"), PendingIntent.FLAG_IMMUTABLE)
            startForeground(4812, Notification.Builder(this, channel).setSmallIcon(R.drawable.ic_call)
                .setContentTitle(tr("Gryt is sharing your screen")).setOngoing(true)
                .addAction(Notification.Action.Builder(null, tr("Stop sharing"), end).build()).build())
            val consent = requireNotNull(intent.getParcelableExtra<Intent>("consent"))
            val capture = requireNotNull(getSystemService(MediaProjectionManager::class.java).getMediaProjection(Activity.RESULT_OK, consent))
            projection = capture
            capture.registerCallback(object : MediaProjection.Callback() {
                override fun onStop() {
                    if (current === request) stop(request.owner)
                }
            }, handler)
            val metrics = resources.displayMetrics
            val (width, height) = screenSize(metrics.widthPixels, metrics.heightPixels)
            val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
                setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                setInteger(MediaFormat.KEY_BIT_RATE, 2_000_000)
                setInteger(MediaFormat.KEY_FRAME_RATE, 20)
                if (Build.VERSION.SDK_INT >= 29) setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, 20f)
                setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 500_000L)
                setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 3)
            }
            val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
            encoder = codec
            codec.setCallback(output(request), handler)
            codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            surface = codec.createInputSurface()
            codec.start()
            display = requireNotNull(capture.createVirtualDisplay("Gryt", width, height, metrics.densityDpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, surface, null, handler))
            request.announced = true
            request.owner.announceScreen(true)
        } catch (_: Exception) {
            fail(request)
        }
        return START_NOT_STICKY
    }

    private fun output(request: Request) = object : MediaCodec.Callback() {
        private var config = ByteArray(0)

        override fun onInputBufferAvailable(codec: MediaCodec, index: Int) = Unit
        override fun onError(codec: MediaCodec, error: MediaCodec.CodecException) = fail(request)
        override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) {
            if (current !== request) return
            config = listOf("csd-0", "csd-1").mapNotNull { key ->
                format.getByteBuffer(key)?.let { buffer -> ByteArray(buffer.remaining()).also { buffer.get(it) } }
            }.fold(ByteArray(0), ByteArray::plus)
        }

        override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
            if (current !== request) return
            try {
                val data = ByteArray(info.size)
                if (data.isNotEmpty()) requireNotNull(codec.getOutputBuffer(index)).get(data)
                codec.releaseOutputBuffer(index, false)
                if (data.isEmpty()) return
                if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
                    config = data
                    return
                }
                val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
                when (request.session.sendVideo(1, key, if (key) config + data else data)) {
                    true -> codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })
                    null -> fail(request)
                    false -> Unit
                }
            } catch (_: Exception) {
                fail(request)
            }
        }
    }

    private fun fail(request: Request) {
        if (current !== request) return
        stop(request.owner)
        request.failed(tr("Couldn't share the screen. Check your call and screen capture permissions."))
    }

    private fun release() {
        active = null
        runCatching { display?.release() }
        runCatching { projection?.stop() }
        runCatching { encoder?.release() }
        runCatching { surface?.release() }
        display = null
        projection = null
        encoder = null
        surface = null
    }

    override fun onDestroy() {
        active?.let { stop(it.owner) }
        super.onDestroy()
    }
}
