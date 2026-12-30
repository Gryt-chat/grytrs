package chat.gryt.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Person as AndroidPerson
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.telecom.CallAudioState
import android.telecom.Connection
import android.telecom.ConnectionRequest
import android.telecom.ConnectionService
import android.telecom.DisconnectCause
import android.telecom.PhoneAccount
import android.telecom.PhoneAccountHandle
import android.telecom.TelecomManager
import chat.gryt.core.tr
import java.util.UUID

private const val HOST = "gryt.host"
private const val CONVERSATION = "gryt.conversation"
private const val TITLE = "gryt.title"
private const val EXPIRES = "gryt.expires"
private const val NONCE = "gryt.nonce"
const val ANSWER = "chat.gryt.app.ANSWER"
const val SHOW_RING = "chat.gryt.app.SHOW_RING"
const val DECLINE = "chat.gryt.app.DECLINE"
private const val RING_CHANNEL = "calls"

private fun key(host: String, conversation: String) = "$host $conversation"

class SystemCalls(private val context: Context) {
    private val telecom = context.getSystemService(TelecomManager::class.java)
    private val account = PhoneAccountHandle(ComponentName(context, GrytConnectionService::class.java), "gryt")

    init {
        runCatching {
            telecom.registerPhoneAccount(PhoneAccount.builder(account, "Gryt").setCapabilities(PhoneAccount.CAPABILITY_SELF_MANAGED).build())
        }
    }

    private fun extras(host: String, conversation: String, title: String, expiresAt: Long = 0) = Bundle().apply {
        putString(HOST, host)
        putString(CONVERSATION, conversation)
        putString(TITLE, title)
        putLong(EXPIRES, expiresAt)
    }

    fun reportIncoming(host: String, conversation: String, title: String, expiresAt: Long) {
        if (live.containsKey(key(host, conversation))) return
        val extras = Bundle().apply { putBundle(TelecomManager.EXTRA_INCOMING_CALL_EXTRAS, extras(host, conversation, title, expiresAt)) }
        runCatching { telecom.addNewIncomingCall(account, extras) }
    }

    fun startOutgoing(host: String, conversation: String, title: String) {
        if (live.containsKey(key(host, conversation))) return
        val extras = Bundle().apply {
            putParcelable(TelecomManager.EXTRA_PHONE_ACCOUNT_HANDLE, account)
            putBundle(TelecomManager.EXTRA_OUTGOING_CALL_EXTRAS, extras(host, conversation, title))
        }
        runCatching { telecom.placeCall(Uri.fromParts("gryt", conversation, null), extras) }
    }

    fun answered(host: String, conversation: String) {
        live[key(host, conversation)]?.takeIf { it.ringing }?.run {
            ringing = false
            clearRing()
            setActive()
        }
    }

    fun ringing(host: String, conversation: String) = live[key(host, conversation)]?.ringing == true

    fun connected(host: String, conversation: String) {
        live[key(host, conversation)]?.takeIf { !it.ringing && it.state != Connection.STATE_ACTIVE }?.setActive()
    }

    fun ended(host: String, conversation: String) {
        live.remove(key(host, conversation))?.end(DisconnectCause.REMOTE)
    }

    fun endCalls(host: String) {
        live.filterValues { it.host == host }.keys.forEach { live.remove(it)?.end(DisconnectCause.REMOTE) }
    }

    companion object {
        val live = mutableMapOf<String, CallConnection>()
    }
}

class GrytConnectionService : ConnectionService() {
    override fun onCreateIncomingConnection(manager: PhoneAccountHandle?, request: ConnectionRequest): Connection =
        connection(request.extras.getBundle(TelecomManager.EXTRA_INCOMING_CALL_EXTRAS) ?: request.extras, ringing = true)

    override fun onCreateOutgoingConnection(manager: PhoneAccountHandle?, request: ConnectionRequest): Connection =
        connection(request.extras.getBundle(TelecomManager.EXTRA_OUTGOING_CALL_EXTRAS) ?: request.extras, ringing = false)

    private fun connection(extras: Bundle, ringing: Boolean): Connection {
        val host = extras.getString(HOST).orEmpty()
        val conversation = extras.getString(CONVERSATION).orEmpty()
        val made = CallConnection(applicationContext, host, conversation, extras.getString(TITLE) ?: "Gryt", ringing)
        SystemCalls.live[key(host, conversation)] = made
        val expires = extras.getLong(EXPIRES)
        if (ringing && expires > 0) {
            Handler(Looper.getMainLooper()).postDelayed({
                if (made.ringing && SystemCalls.live[key(host, conversation)] === made) {
                    SystemCalls.live.remove(key(host, conversation))
                    made.end(DisconnectCause.MISSED)
                }
            }, maxOf(0, expires - System.currentTimeMillis()))
        }
        return made
    }

    companion object {
        var shell: Shell? = null
    }
}

class CallConnection(private val context: Context, val host: String, val conversation: String, private val title: String, var ringing: Boolean) : Connection() {
    val nonce = UUID.randomUUID().toString()
    private var lastMuted: Boolean? = null

    init {
        connectionProperties = PROPERTY_SELF_MANAGED
        connectionCapabilities = CAPABILITY_MUTE
        audioModeIsVoip = true
        setAddress(Uri.fromParts("gryt", conversation, null), TelecomManager.PRESENTATION_ALLOWED)
        setCallerDisplayName(title, TelecomManager.PRESENTATION_ALLOWED)
        if (ringing) setRinging() else setDialing()
    }

    private fun intent(action: String) = Intent(context, MainActivity::class.java).setAction(action).putExtra(HOST, host).putExtra(CONVERSATION, conversation)
        .putExtra(NONCE, nonce).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)

    override fun onShowIncomingCallUi() {
        val manager = context.getSystemService(NotificationManager::class.java)
        val ringtone = Uri.parse("android.resource://${context.packageName}/${R.raw.ring_classic}")
        val channel = NotificationChannel(RING_CHANNEL, tr("Calls"), NotificationManager.IMPORTANCE_HIGH).apply {
            setSound(ringtone, AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE).build())
        }
        manager.createNotificationChannel(channel)
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        val decline = PendingIntent.getBroadcast(context, 1, Intent(context, CallActions::class.java).setAction(DECLINE).putExtra(HOST, host).putExtra(CONVERSATION, conversation).putExtra(NONCE, nonce), flags)
        val answer = PendingIntent.getActivity(context, 2, intent(ANSWER), flags)
        val show = PendingIntent.getActivity(context, 3, intent(SHOW_RING), flags)
        val builder = Notification.Builder(context, RING_CHANNEL).setSmallIcon(R.drawable.ic_call).setContentTitle(title)
            .setContentText(tr("Incoming call")).setCategory(Notification.CATEGORY_CALL).setOngoing(true).setFullScreenIntent(show, true)
        if (Build.VERSION.SDK_INT >= 31) {
            builder.setStyle(Notification.CallStyle.forIncomingCall(AndroidPerson.Builder().setName(title).build(), decline, answer))
        } else {
            builder.addAction(Notification.Action.Builder(null, tr("Decline"), decline).build())
                .addAction(Notification.Action.Builder(null, tr("Answer"), answer).build())
        }
        manager.notify(NOTIFICATION, builder.build().apply { this.flags = this.flags or Notification.FLAG_INSISTENT })
    }

    override fun onAnswer() {
        ringing = false
        clearRing()
        setActive()
        GrytConnectionService.shell?.answer(host, conversation)
    }

    override fun onReject() {
        SystemCalls.live.remove(key(host, conversation))
        GrytConnectionService.shell?.hangUp(host, conversation, ringing = true)
        end(DisconnectCause.REJECTED)
    }

    override fun onDisconnect() {
        SystemCalls.live.remove(key(host, conversation))
        GrytConnectionService.shell?.hangUp(host, conversation, ringing)
        end(DisconnectCause.LOCAL)
    }

    override fun onAbort() = onDisconnect()

    @Deprecated("Deprecated in Java")
    override fun onCallAudioStateChanged(state: CallAudioState) {
        val was = lastMuted
        lastMuted = state.isMuted
        if (was != null && was != state.isMuted) GrytConnectionService.shell?.setMuted(host, conversation, state.isMuted)
    }

    fun end(cause: Int) {
        clearRing()
        setDisconnected(DisconnectCause(cause))
        destroy()
    }

    fun clearRing() = context.getSystemService(NotificationManager::class.java).cancel(NOTIFICATION)

    companion object {
        const val NOTIFICATION = 4202
    }
}

class CallActions : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == DECLINE) ringFor(intent)?.onReject()
    }
}

private fun ringFor(intent: Intent): CallConnection? {
    val host = intent.getStringExtra(HOST) ?: return null
    val conversation = intent.getStringExtra(CONVERSATION) ?: return null
    return SystemCalls.live[key(host, conversation)]?.takeIf { it.ringing && it.nonce == intent.getStringExtra(NONCE) }
}

fun answerFrom(intent: Intent) {
    if (intent.action == ANSWER) ringFor(intent)?.onAnswer()
}

class InAppRingtone(private val context: Context, private val id: String?) {
    private var player: MediaPlayer? = null

    fun start() {
        if (player != null) return
        player = MediaPlayer.create(context, soundRes(context, "ring", id ?: "classic"), AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE).build(), 0)?.apply {
            isLooping = true
            start()
        }
    }

    fun stop() {
        player?.release()
        player = null
    }
}

@android.annotation.SuppressLint("DiscouragedApi")
fun soundRes(context: Context, kind: String, id: String) =
    context.resources.getIdentifier("${kind}_${id.replace('-', '_')}", "raw", context.packageName).takeIf { it != 0 } ?: R.raw.ring_classic
