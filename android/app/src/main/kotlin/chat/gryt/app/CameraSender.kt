package chat.gryt.app

import android.content.Context
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Bundle
import android.util.Size
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import chat.gryt.core.GrytSession
import chat.gryt.core.tr
import java.util.concurrent.Executors

// Your camera in a call: upright CameraX frames encoded to H.264 and sent on track 0, and shown on your own tile.
class CameraSender(private val context: Context, private val session: GrytSession, private val me: String) : LifecycleOwner {
    private val registry = LifecycleRegistry(this)
    override val lifecycle: Lifecycle get() = registry
    private val worker = Executors.newSingleThreadExecutor()
    private val info = MediaCodec.BufferInfo()
    private var encoder: MediaCodec? = null
    private var config = ByteArray(0)
    @Volatile private var stopped = false

    fun start(front: Boolean, failed: (String) -> Unit) {
        registry.currentState = Lifecycle.State.RESUMED
        val future = ProcessCameraProvider.getInstance(context)
        future.addListener({
            if (stopped) return@addListener
            val provider = runCatching { future.get() }.getOrNull() ?: return@addListener failed(tr("The camera didn't start."))
            val size = ResolutionSelector.Builder().setResolutionStrategy(ResolutionStrategy(Size(1280, 720), ResolutionStrategy.FALLBACK_RULE_CLOSEST_LOWER_THEN_HIGHER)).build()
            val analysis = ImageAnalysis.Builder().setResolutionSelector(size).setOutputImageRotationEnabled(true)
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
            analysis.setAnalyzer(worker) { image -> image.use { runCatching { encode(it) } } }
            val camera = if (front) CameraSelector.DEFAULT_FRONT_CAMERA else CameraSelector.DEFAULT_BACK_CAMERA
            if (runCatching { provider.bindToLifecycle(this, camera, analysis) }.isFailure) failed(tr("The camera didn't start."))
        }, context.mainExecutor)
    }

    fun stop() {
        stopped = true
        context.mainExecutor.execute {
            registry.currentState = Lifecycle.State.DESTROYED
            worker.execute { encoder?.let { runCatching { it.stop() }; it.release() }; encoder = null }
            worker.shutdown()
        }
    }

    fun keyframe() {
        worker.execute { encoder?.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) }) }
    }

    private fun encode(image: ImageProxy) {
        if (stopped) return
        val codec = encoder ?: open(image.width, image.height)
        val i = codec.dequeueInputBuffer(10_000)
        if (i >= 0) {
            val input = codec.getInputImage(i)!!
            for (p in 0..2) {
                val (w, h) = if (p == 0) image.width to image.height else image.width / 2 to image.height / 2
                copy(image.planes[p], input.planes[p], w, h)
            }
            codec.queueInputBuffer(i, 0, image.width * image.height * 3 / 2, image.imageInfo.timestamp / 1000, 0)
        }
        while (true) {
            val o = codec.dequeueOutputBuffer(info, 0)
            if (o == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                val f = codec.outputFormat
                config = listOf("csd-0", "csd-1").mapNotNull { k -> f.getByteBuffer(k)?.let { b -> ByteArray(b.remaining()).also { b.get(it) } } }.fold(ByteArray(0), ByteArray::plus)
                continue
            }
            if (o < 0) break
            val out = codec.getOutputBuffer(o)!!.apply { position(info.offset); limit(info.offset + info.size) }
            val bytes = ByteArray(info.size).also { out.get(it) }
            codec.releaseOutputBuffer(o, false)
            if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) { config = bytes; continue }
            val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
            val frame = if (key) config + bytes else bytes
            VideoFeed.frame(me, 0, 1, frame)
            if (session.sendVideo(0, key, frame) == true) keyframe()
        }
    }

    private fun open(w: Int, h: Int): MediaCodec {
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, w, h).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatYUV420Flexible)
            setInteger(MediaFormat.KEY_BIT_RATE, 1_500_000)
            setInteger(MediaFormat.KEY_FRAME_RATE, 30)
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 10)
        }
        return MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC).apply { configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE); start() }.also { encoder = it }
    }

    private fun copy(from: ImageProxy.PlaneProxy, to: android.media.Image.Plane, w: Int, h: Int) {
        val (src, dst) = from.buffer to to.buffer
        val row = ByteArray(w)
        for (y in 0 until h) {
            if (from.pixelStride == 1 && to.pixelStride == 1) {
                src.position(y * from.rowStride); src.get(row)
                dst.position(y * to.rowStride); dst.put(row)
            } else for (x in 0 until w) dst.put(y * to.rowStride + x * to.pixelStride, src.get(y * from.rowStride + x * from.pixelStride))
        }
    }
}
