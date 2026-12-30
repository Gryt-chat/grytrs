package chat.gryt.app

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.os.Build
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf
import java.io.File
import java.util.UUID
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.max
import kotlin.math.sin
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

data class VoiceNote(val seconds: Int, val wave: List<Float>)

fun voiceNote(e: JSONObject?): VoiceNote? = e?.let { v -> VoiceNote(v.getInt("seconds"), v.getJSONArray("wave").let { a -> (0 until a.length()).map { a.getDouble(it).toFloat() } }) }

fun voiceTime(seconds: Double) = "%d:%02d".format(seconds.toInt() / 60, seconds.toInt() % 60)

// The loudest of each share, so the wave has the same width whatever its length.
fun fittedWave(wave: List<Float>, count: Int): List<Float> = if (wave.isEmpty()) emptyList() else List(count) { i ->
    val from = i * wave.size / count
    wave.subList(from, max(from + 1, (i + 1) * wave.size / count)).max()
}

private const val LIMIT = 600.0
private const val TICK = 100L

// One recording waiting to be sent. It lives in the shell, so leaving the chat stops it without losing it.
class VoiceRecorder(context: Context, private val scope: CoroutineScope, private val pretend: Boolean) {
    val levels = mutableStateListOf<Float>()
    var seconds by mutableDoubleStateOf(0.0)
        private set
    var recording by mutableStateOf(false)
        private set
    private val file = File(File(context.cacheDir, UUID.randomUUID().toString()).apply { mkdirs() }, "voice-message.m4a")
    private val recorder = if (Build.VERSION.SDK_INT >= 31) MediaRecorder(context) else @Suppress("DEPRECATION") MediaRecorder()
    private var started = 0L

    // False when the microphone couldn't be opened.
    fun start(): Boolean = runCatching {
        recorder.setAudioSource(MediaRecorder.AudioSource.MIC)
        recorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
        recorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
        recorder.setAudioChannels(1)
        recorder.setAudioSamplingRate(44_100)
        recorder.setAudioEncodingBitRate(48_000)
        recorder.setOutputFile(file.path)
        recorder.setOnErrorListener { _, _, _ -> stop() }
        recorder.prepare()
        recorder.start()
        started = android.os.SystemClock.elapsedRealtime()
        recording = true
        scope.launch {
            while (recording) {
                delay(TICK)
                if (recording) listen()
            }
        }
    }.onFailure { recorder.release(); file.delete() }.isSuccess

    private fun listen() {
        seconds = (android.os.SystemClock.elapsedRealtime() - started) / 1000.0
        val loud = 20 * log10(max(recorder.maxAmplitude, 1) / 32767.0)
        // GRYT_DEV_MIC: made-up levels, since a test's microphone hears nothing.
        levels += if (pretend) (if (abs(sin(seconds * 2.1)) > 0.45) abs(sin(seconds * 7.3)) else 0.0).toFloat() else ((loud + 48) / 42).coerceIn(0.0, 1.0).toFloat()
        if (seconds >= LIMIT) stop()
    }

    fun stop() {
        if (!recording) return
        recording = false
        // stop() throws when nothing was recorded yet, and then there's no file either.
        runCatching { recorder.stop() }
        recorder.release()
    }

    fun drop() {
        stop()
        file.parentFile?.deleteRecursively()
    }

    fun finish(): JSONObject {
        stop()
        return JSONObject(mapOf("path" to file.path, "name" to file.name, "mime" to "audio/mp4", "seconds" to max(seconds, 1.0), "levels" to JSONArray(levels.map { it.toDouble() })))
    }
}

class VoicePlayer(context: Context, private val scope: CoroutineScope) {
    private val manager = context.getSystemService(AudioManager::class.java)
    private val attributes = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build()
    private val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT).setAudioAttributes(attributes).setOnAudioFocusChangeListener { if (it < 0) stop() }.build()
    var current by mutableStateOf<String?>(null)
        private set
    val times = mutableStateMapOf<String, Double>()
    var rate by mutableFloatStateOf(1f)
        private set
    // The next voice message from the same person, if one follows straight after.
    var next: (String) -> MessageFile? = { null }
    private var player: MediaPlayer? = null
    private var ticking: Job? = null

    fun toggle(file: MessageFile): Boolean {
        if (current == file.id) return true.also { stop() }
        stop()
        val path = file.url?.removePrefix("file://") ?: return false
        val made = MediaPlayer()
        return runCatching {
            made.setAudioAttributes(attributes)
            made.setDataSource(path)
            made.prepare()
            manager.requestAudioFocus(focus)
            made.seekTo(((times[file.id] ?: 0.0) * 1000).toInt())
            made.setOnCompletionListener {
                stop()
                times[file.id] = 0.0
                next(file.id)?.let(::toggle)
            }
            made.start()
            if (rate != 1f) made.playbackParams = made.playbackParams.setSpeed(rate)
            player = made
            current = file.id
            ticking = scope.launch {
                while (player === made) {
                    times[file.id] = made.currentPosition / 1000.0
                    delay(60)
                }
            }
        }.onFailure { made.release() }.isSuccess
    }

    fun seek(file: MessageFile, part: Float) {
        val at = part.coerceIn(0f, 0.99f) * (file.voice?.seconds ?: 0).toDouble()
        times[file.id] = at
        if (current == file.id) player?.seekTo((at * 1000).toInt())
    }

    fun faster() {
        rate = when (rate) { 1f -> 1.5f; 1.5f -> 2f; else -> 1f }
        player?.let { it.playbackParams = it.playbackParams.setSpeed(rate) }
    }

    fun stop() {
        ticking?.cancel()
        player?.release()
        player = null
        current = null
        manager.abandonAudioFocusRequest(focus)
    }
}

// Silence is a dot, sound a bar. While recording, the newest sound stays in view once the box is full.
@Composable
fun VoiceWave(levels: List<Float>, ink: Color, modifier: Modifier, step: Dp = 6.dp, played: Float = 1f, tail: Boolean = false) {
    Canvas(modifier) {
        val gap = step.toPx()
        val wide = 3.dp.toPx()
        val shown = if (tail) levels.takeLast((size.width / gap).toInt()) else levels
        shown.forEachIndexed { i, level ->
            val tall = max(wide, level * size.height)
            drawRoundRect(ink.copy(alpha = if (tail || i < played * shown.size) 1f else 0.45f), Offset(i * gap, (size.height - tall) / 2), Size(wide, tall), CornerRadius(wide / 2))
        }
    }
}

// The message box while recording: the whole box is in your bubble's colour.
@Composable
fun VoiceBar(recorder: VoiceRecorder, sending: Boolean, modifier: Modifier, onDrop: () -> Unit, onSend: () -> Unit) {
    val c = colors
    Row(modifier.fillMaxWidth().height(43.dp).clip(CircleShape).background(c.accent).clickable(enabled = false) {}, verticalAlignment = Alignment.CenterVertically) {
        Box(
            Modifier.padding(start = 5.dp).size(34.dp).clip(CircleShape).background(c.onAccent).semantics { contentDescription = tr("Throw away") }.clickable(role = Role.Button, onClick = onDrop),
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.TrashSimpleFill, 20.dp, c.accent) }
        VoiceWave(recorder.levels, c.onAccent, Modifier.weight(1f).padding(start = 9.dp, end = 8.dp).height(34.dp), tail = true)
        val time = voiceTime(recorder.seconds)
        Txt(time, c.onAccent, 14.sp, Modifier.semantics { contentDescription = if (recorder.recording) trf("Recording, {time}", "time" to time) else trf("Recorded, {time}", "time" to time) }, weight = FontWeight.W600)
        Box(
            Modifier.padding(start = 9.dp, end = 5.dp).size(50.dp, 34.dp).clip(CircleShape).background(c.onAccent)
                .semantics { contentDescription = if (sending) tr("Sending") else tr("Send voice message") }.clickable(role = Role.Button, onClick = onSend),
            contentAlignment = Alignment.Center,
        ) { if (sending) Spinner(c.accent, 18.dp) else IconView(Icon.PaperPlaneTiltFill, 19.dp, c.accent) }
    }
}

@Composable
fun VoiceNoteView(shell: Shell, file: MessageFile, note: VoiceNote, modifier: Modifier) {
    val ink = colors.text
    val player = shell.voicePlayer
    val on = player.current == file.id
    val at = player.times[file.id] ?: 0.0
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(
            Modifier.size(36.dp).clip(CircleShape).background(ink.copy(alpha = 0.14f)).semantics { contentDescription = if (on) tr("Pause") else trf("Play voice message, {time}", "time" to voiceTime(note.seconds.toDouble())) }
                .clickable(role = Role.Button) { if (!player.toggle(file)) shell.show(if (file.url == null) tr("Still getting it") else tr("That voice message couldn’t be played")) },
            contentAlignment = Alignment.Center,
        ) { IconView(if (on) Icon.PauseFill else Icon.PlayFill, 17.dp, ink) }
        VoiceWave(
            fittedWave(note.wave, 24), ink, Modifier.size(118.dp, 26.dp).pointerInput(file) { detectTapGestures { player.seek(file, it.x / size.width) } },
            step = 5.dp, played = (at / note.seconds).toFloat(),
        )
        if (on) Box(
            Modifier.size(38.dp, 26.dp).clip(CircleShape).background(ink.copy(alpha = 0.14f)).semantics { contentDescription = tr("Speed") }.clickable(role = Role.Button, onClick = player::faster),
            contentAlignment = Alignment.Center,
        ) { Txt(if (player.rate == 1.5f) "1.5x" else "${player.rate.toInt()}x", ink, 13.sp, weight = FontWeight.W700) }
        else Txt(voiceTime(if (at > 0) at else note.seconds.toDouble()), ink, 13.sp, Modifier.width(38.dp), align = TextAlign.End)
    }
}
