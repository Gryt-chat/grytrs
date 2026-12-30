package chat.gryt.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Handler
import android.os.Looper
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.AccountList
import chat.gryt.core.DeviceStorage
import chat.gryt.core.GrytSession
import chat.gryt.core.tr
import chat.gryt.core.trf
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage

const val PUSH_CHANNEL = "messages"
const val PUSH_TAG = "c"
const val PUSH_BLOB = "p"

class GrytMessaging : FirebaseMessagingService() {
    override fun onNewToken(token: String) {
        Handler(Looper.getMainLooper()).post { GrytConnectionService.shell?.pushToken = token }
    }

    override fun onMessageReceived(message: RemoteMessage) {
        val tag = message.data[PUSH_TAG] ?: return
        val fallback = message.data["b"] ?: return
        val blob = message.data[PUSH_BLOB]
        val opened = GrytSession.openPush(DeviceStorage(this), tag, blob.orEmpty())
        // Sent before a switch, for an account that isn't in use any more.
        if (opened?.text("host") == null && runCatching { AccountList.ask(AccountList.folder(this), "list").accounts.size > 1 }.getOrDefault(false)) return
        val preview = opened?.optJSONObject("preview")
        val manager = getSystemService(NotificationManager::class.java)
        setLanguage(this)
        messagesChannel(this)
        val id = System.currentTimeMillis().toInt()
        val tap = Intent(this, MainActivity::class.java).putExtra(PUSH_TAG, tag).putExtra(PUSH_BLOB, blob)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        val notification = Notification.Builder(this, PUSH_CHANNEL).setSmallIcon(R.drawable.notification_icon).setColor(getColor(R.color.notification_color))
            .setContentTitle(preview?.text("t") ?: message.data["t"] ?: "Gryt").setContentText(preview?.text("b") ?: fallback).setSubText(preview?.text("s"))
            .setAutoCancel(true).setContentIntent(PendingIntent.getActivity(this, id, tap, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        manager.notify(id, notification.build())
    }
}

fun messagesChannel(context: Context) {
    context.getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel(PUSH_CHANNEL, tr("Messages"), NotificationManager.IMPORTANCE_HIGH))
}

@Composable
fun PushPrompt(shell: Shell) {
    val server = shell.pushAsking ?: return
    Prompt(trf("Notifications from {server}?", "server" to server.name.ifEmpty { server.host }), tr("Get the notifications you'd get with the app open, even when it's closed."), { shell.answerPush(server.host, false) }) {
        GrytButton(tr("Not now"), Tone.Ghost, size = ButtonSize.Medium) { shell.answerPush(server.host, false) }
        GrytButton(tr("Turn on"), size = ButtonSize.Medium) { shell.answerPush(server.host, true) }
    }
}

// Back and a tap outside do nothing: an ask from a new device has to be answered, as on desktop.
@Composable
fun ApprovePrompt(shell: Shell) {
    val ask = shell.approveAsks.firstOrNull() ?: return
    Prompt(ask.title, ask.body, {}) {
        GrytButton(ask.notMe, Tone.Ghost, size = ButtonSize.Medium) { shell.answerApprove(false) }
        GrytButton(ask.approve, size = ButtonSize.Medium) { shell.answerApprove(true) }
    }
}

@Composable
private fun Prompt(title: String, text: String, away: () -> Unit, buttons: @Composable RowScope.() -> Unit) {
    val c = colors
    BackHandler(onBack = away)
    Box(
        Modifier.fillMaxSize().background(Scrim).clickable(remember { MutableInteractionSource() }, null, onClick = away).padding(space(5)),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            Modifier.widthIn(max = 480.dp).fillMaxWidth().clip(RoundedCornerShape(Radius.lg)).background(c.surface).border(1.dp, c.border, RoundedCornerShape(Radius.lg))
                .clickable(remember { MutableInteractionSource() }, null) {}.padding(space(5)),
            verticalArrangement = Arrangement.spacedBy(space(3)),
        ) {
            Txt(title, c.text, 18.sp, weight = FontWeight.W600)
            Txt(text, c.muted, 15.sp, lineHeight = 21.sp)
            Row(Modifier.fillMaxWidth().padding(top = space(1)), horizontalArrangement = Arrangement.spacedBy(space(2), Alignment.End), content = buttons)
        }
    }
}
