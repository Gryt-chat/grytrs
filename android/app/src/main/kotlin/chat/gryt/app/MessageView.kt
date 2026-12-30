package chat.gryt.app

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr
import chat.gryt.core.trf

// One message in any chat, in the layout picked in Settings, with the day or time above it.
@Composable
fun MessageView(
    shell: Shell, connection: ServerConnection, message: ChatMessage, place: MessagePlace, parent: ChatMessage? = null,
    named: Boolean = true, pinned: Boolean = false, threads: Boolean = true, answer: Boolean = false, lit: Boolean = false,
    themes: (() -> Unit)? = null, jump: (() -> Unit)? = null, reply: (() -> Unit)? = null,
) = Column {
    val state = connection.dmStates[message.id]
    val glow by animateFloatAsState(if (lit) 0.35f else 0f, tween(if (lit) 200 else 800))
    Column(Modifier.background(colors.accent.copy(alpha = glow)).alpha(if (state == DmState.Sending || state == DmState.Waiting) 0.5f else 1f)) {
        val bubbles = shell.messageLayout == "bubbles"
        val discord = message.importedFrom != null
        val mine = message.sender == connection.me
        val picture by remember(connection, message.sender, message.senderPicture) { derivedStateOf { shell.picture(connection, message.sender) ?: shell.image(message.senderPicture, FACE) } }
        val thread = connection.threads[message.id]?.takeIf { threads && it.replies > 0 && message.threadId == null }
        if (bubbles) place.time?.let { DmTime(if (discord) trf("{time} · Discord", "time" to it) else it) } else place.day?.let { DayDivider(it, discord) }
        if (message.sender == "system") DmLine(message, connection.me) { themes?.invoke() }
        else if (bubbles) BubbleRow(shell, connection, message, place, mine, named, pinned, picture, parent, answer, thread, jump, reply)
        else SwipeToReply(reply != null, { reply?.invoke() }) {
            MessageRow(shell, connection, message, place.first, mine, pinned, picture, parent, answer, thread, jump) { shell.held = Held(message, it) }
        }
    }
    if (state is DmState.Failed) Row(Modifier.padding(start = space(4) + 40.dp + space(3), end = space(2)).onPill(), horizontalArrangement = Arrangement.spacedBy(space(2)), verticalAlignment = Alignment.CenterVertically) {
        Txt(sendFailure(state.code), colors.dangerText, 13.sp, Modifier.weight(1f, fill = false))
        Txt(tr("Try again"), colors.text, 13.sp, Modifier.clickable(role = Role.Button) { connection.retrySend(message) }, weight = FontWeight.W700)
        Txt(tr("Discard"), colors.muted, 13.sp, Modifier.clickable(role = Role.Button) { connection.discardSend(message.id, message.conversation) })
    }
}

@Composable
fun AnswerMark() = Row(Modifier.onPill(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
    IconView(Icon.CheckBold, 12.dp, colors.success)
    Txt(tr("The answer"), colors.success, 12.sp, weight = FontWeight.W700)
}

// Somebody coming online redraws only what shows them.
@Composable
fun ServerConnection.shownMember(id: String) = remember(this, id) { derivedStateOf { member(id) } }.value

@Composable
fun Shell.cardOf(connection: ServerConnection, id: String): (() -> Unit)? =
    connection.shownMember(id)?.let { { card = CardOpen(connection.server.host, it) } }
