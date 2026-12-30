package chat.gryt.app

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.msg
import chat.gryt.core.tr

private const val BARS = 48
private const val SILENCE = -46.0

enum class MicVerdict { Stopped, Starting, Blocked, Silent, Working }

class MicCheck {
    var history by mutableStateOf(List(BARS) { -120.0 })
        private set
    var blocked by mutableStateOf(false)
    var running by mutableStateOf(false)
        private set
    private var started = 0L

    fun push(db: Double) {
        history = history.drop(1) + db
    }

    fun reset(running: Boolean) {
        history = List(BARS) { -120.0 }
        blocked = false
        this.running = running
        started = SystemClock.elapsedRealtime()
    }

    val verdict: MicVerdict
        get() = when {
            blocked -> MicVerdict.Blocked
            !running -> MicVerdict.Stopped
            history.any { it > SILENCE } -> MicVerdict.Working
            SystemClock.elapsedRealtime() - started < 3000 -> MicVerdict.Starting
            else -> MicVerdict.Silent
        }
}

private val ABOUT = listOf(
    msg("The bars show how loud the microphone is over the last couple of seconds. It’s a level, not an equaliser."),
    msg("Nothing is recorded, and nothing leaves the phone."),
    msg("If this says the microphone works and calls are still silent, the problem is in Gryt rather than in the phone or the permission. Put that in the bug report."),
)

@Composable
fun MicTestScreen(shell: Shell) {
    val c = colors
    val check = shell.micCheck
    var running by remember { mutableStateOf(true) }
    DisposableEffect(Unit) {
        shell.micTest(true)
        onDispose { shell.micTest(false) }
    }
    val verdict = check.verdict
    val tone = when (verdict) {
        MicVerdict.Working -> c.success
        MicVerdict.Blocked -> c.dangerText
        MicVerdict.Silent -> c.warning8
        else -> c.muted
    }
    val message = when (verdict) {
        MicVerdict.Working -> tr("The microphone works.")
        MicVerdict.Blocked -> tr("Gryt needs the microphone for voice.")
        MicVerdict.Silent -> tr("The microphone is open and completely silent. Not even room noise.")
        MicVerdict.Starting -> tr("Say something.")
        MicVerdict.Stopped -> tr("Stopped.")
    }
    Column(Modifier.fillMaxSize().background(c.bg)) {
        YouHeader(tr("Microphone test")) { shell.youPage = null }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(4))) {
            val shape = RoundedCornerShape(Radius.lg)
            Row(
                Modifier.fillMaxWidth().height(140.dp).clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape).padding(space(3))
                    .semantics { contentDescription = tr("Microphone level") },
                horizontalArrangement = Arrangement.spacedBy(3.dp),
                verticalAlignment = Alignment.Bottom,
            ) {
                for (db in check.history) {
                    val height = ((db + 60) / 60).coerceIn(0.02, 1.0).toFloat()
                    Box(Modifier.weight(1f).fillMaxHeight(height).clip(RoundedCornerShape(2.dp)).background(if (db > -120) tone else c.border))
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(space(2)), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(10.dp).clip(CircleShape).background(tone))
                Txt(message, c.text, 15.sp, lineHeight = 21.sp)
            }
            GrytButton(if (running) tr("Stop") else tr("Start again"), Tone.Neutral, Modifier.fillMaxWidth(), ButtonSize.Medium) {
                running = !running
                shell.micTest(running)
            }
            Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
                Txt(tr("WHAT THIS IS"), c.muted, 13.sp, weight = FontWeight.W600)
                for (line in ABOUT) Txt(tr(line), c.muted, 13.sp, lineHeight = 19.sp)
            }
            Spacer(Modifier.height(Bar.space()))
        }
    }
}
