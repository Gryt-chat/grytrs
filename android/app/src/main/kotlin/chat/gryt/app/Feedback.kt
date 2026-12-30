package chat.gryt.app

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import org.json.JSONObject

class ReportForm(e: JSONObject) {
    val title: String = e.getString("title")
    val description: String = e.getString("description")
    val placeholder: String = e.getString("placeholder")
    val send: String = e.getString("send")
    val privacy: String = e.getString("privacy")
    val attached: String = e.getString("attached")
    val max = e.getInt("max")
    val sentTitle: String = e.getString("sent_title")
    val sentBody: String = e.getString("sent_body")
    val lines = e.getJSONArray("lines").objects().map { it.getString("label") to it.getString("value") }
}

@Composable
fun FeedbackScreen(shell: Shell, kind: String) {
    val c = colors
    val focus = LocalFocusManager.current
    var message by remember { mutableStateOf("") }
    var sending by remember { mutableStateOf(false) }
    var sent by remember { mutableStateOf(false) }
    var showing by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    DisposableEffect(kind) {
        shell.reportForm = null
        shell.reportSent = { error ->
            sending = false
            problem = error
            sent = error == null
        }
        shell.report(kind)
        onDispose { shell.reportSent = {} }
    }
    val form = shell.reportForm
    Column(Modifier.fillMaxSize().background(c.bg).imePadding()) {
        YouHeader(form?.title.orEmpty()) { shell.youPage = null }
        if (form != null) Column(Modifier.verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(4))) {
            if (sent) {
                Txt(form.sentTitle, c.text, 20.sp, weight = FontWeight.W700)
                Txt(form.sentBody, c.muted, 15.sp, lineHeight = 21.sp)
                GrytButton(tr("Done"), modifier = Modifier.fillMaxWidth()) { shell.youPage = null }
            } else {
                Txt(form.description, c.muted, 15.sp, lineHeight = 21.sp)
                TopicField(message, form.placeholder, false) { message = it; problem = null }
                problem?.let { Txt(it, c.dangerText, 14.sp) }
                GrytButton(if (sending) tr("Sending…") else form.send, modifier = Modifier.fillMaxWidth()) {
                    val text = message.trim()
                    if (sending) return@GrytButton
                    if (text.isEmpty()) { problem = tr("Write something first."); return@GrytButton }
                    sending = true
                    problem = null
                    focus.clearFocus()
                    shell.report(kind, text.take(form.max))
                }
                Txt(form.privacy, c.muted, 13.sp, lineHeight = 18.sp)
                Row(
                    Modifier.heightIn(min = 44.dp).clickable(remember { MutableInteractionSource() }, null, role = Role.Button) { showing = !showing },
                    horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically,
                ) {
                    Txt(form.attached, c.text, 14.sp, weight = FontWeight.W600)
                    IconView(Icon.CaretRightBold, 13.dp, c.muted, Modifier.rotate(if (showing) 90f else 0f))
                }
                AnimatedVisibility(showing) {
                    Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
                        form.lines.forEach { (label, value) ->
                            Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(space(3))) {
                                Txt(label, c.muted, 13.sp, Modifier.width(110.dp))
                                Txt(value, c.text, 13.sp, Modifier.weight(1f))
                            }
                        }
                    }
                }
            }
            Spacer(Modifier.height(Bar.space()))
        }
    }
}
