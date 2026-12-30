package chat.gryt.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.Manifest
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build
import android.os.IBinder
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.layout.offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import chat.gryt.core.tr
import kotlin.math.roundToInt
import kotlinx.coroutines.delay

data class CallPerson(val id: String, val name: String, val muted: Boolean, val deafened: Boolean, val speaking: Boolean, val picture: String? = null, val camera: Boolean = false, val shares: Int = 0)

fun ServerConnection.people(call: VoiceCall): List<CallPerson> {
    val seats = voiceSeats[call.channelId].orEmpty()
    val myName = seats.firstOrNull { it.user == me }?.name ?: member(me)?.name ?: "You"
    val mine = CallPerson(me ?: "me", myName, call.muted || serverMuted, call.deafened || serverDeafened, call.micSpeaking && !call.muted, this.mine?.picture)
    if (!call.conversation) return listOf(mine) + seats.filter { it.user != me }.map { CallPerson(it.user, it.name, it.muted, it.deafened, it.user in call.speaking, member(it.user)?.picture, it.camera, it.shares) }
    val convo = conversations.firstOrNull { it.id == call.channelId }
    val people = listOfNotNull(convo?.other) + convo?.members.orEmpty()
    fun name(id: String) = people.firstOrNull { it.id == id }?.nickname ?: member(id)?.name ?: "Someone"
    return listOf(mine) + callMembers[call.channelId].orEmpty().filter { it.user != me }.map { CallPerson(it.user, name(it.user), it.muted, it.deafened, it.user in call.speaking, member(it.user)?.picture) }
}

fun callClock(seconds: Long): String {
    val (h, m, s) = Triple(seconds / 3600, seconds / 60 % 60, seconds % 60)
    return if (h > 0) "%d:%02d:%02d".format(h, m, s) else "%d:%02d".format(m, s)
}

private const val TELECOM = "gryt.telecom"

data class Route(val id: String, val name: String, val kind: String)

class CallAudio(private val context: Context) {
    private val audio = context.getSystemService(AudioManager::class.java)

    fun start(telecom: Boolean = false) {
        audio.mode = AudioManager.MODE_IN_COMMUNICATION
        if (telecom || context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
            runCatching { context.startForegroundService(Intent(context, CallService::class.java).putExtra(TELECOM, telecom)) }
        }
    }

    fun stop() {
        if (Build.VERSION.SDK_INT >= 31) audio.clearCommunicationDevice()
        audio.mode = AudioManager.MODE_NORMAL
        context.stopService(Intent(context, CallService::class.java))
    }

    fun outputs(): List<Route> {
        if (Build.VERSION.SDK_INT >= 31) return audio.availableCommunicationDevices.map(::route)
        val devices = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
        val builtIn = listOf(AudioDeviceInfo.TYPE_BUILTIN_SPEAKER, AudioDeviceInfo.TYPE_BUILTIN_EARPIECE)
        return listOfNotNull(
            Route("speaker", "Speaker", "speaker"),
            Route("receiver", "Phone", "receiver").takeIf { devices.any { it.type == AudioDeviceInfo.TYPE_BUILTIN_EARPIECE } },
        ) + devices.filter { it.type !in builtIn }.map(::route)
    }

    @Suppress("DEPRECATION")
    fun current(): Route? = when {
        Build.VERSION.SDK_INT >= 31 -> audio.communicationDevice?.let(::route)
        audio.isBluetoothScoOn -> Route("bluetooth", "Bluetooth", "bluetooth")
        audio.isSpeakerphoneOn -> Route("speaker", "Speaker", "speaker")
        audio.isWiredHeadsetOn -> Route("headphones", "Headphones", "headphones")
        else -> Route("receiver", "Phone", "receiver")
    }

    @Suppress("DEPRECATION")
    fun select(id: String): Boolean {
        if (Build.VERSION.SDK_INT >= 31) {
            val device = audio.availableCommunicationDevices.firstOrNull { route(it).id == id } ?: return false.also { audio.clearCommunicationDevice() }
            return audio.setCommunicationDevice(device)
        }
        when (id) {
            "speaker", "receiver" -> {
                audio.stopBluetoothSco()
                audio.isBluetoothScoOn = false
                audio.isSpeakerphoneOn = id == "speaker"
            }
            else -> {
                audio.isSpeakerphoneOn = false
                audio.startBluetoothSco()
                audio.isBluetoothScoOn = true
            }
        }
        return true
    }

    private fun route(d: AudioDeviceInfo): Route {
        val kind = when (d.type) {
            AudioDeviceInfo.TYPE_BUILTIN_SPEAKER -> "speaker"
            AudioDeviceInfo.TYPE_BUILTIN_EARPIECE -> "receiver"
            AudioDeviceInfo.TYPE_WIRED_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADPHONES, AudioDeviceInfo.TYPE_USB_HEADSET -> "headphones"
            AudioDeviceInfo.TYPE_BLUETOOTH_SCO, AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_BLE_HEADSET, AudioDeviceInfo.TYPE_BLE_SPEAKER -> "bluetooth"
            else -> "other"
        }
        return when (kind) {
            "speaker" -> Route("speaker", "Speaker", kind)
            "receiver" -> Route("receiver", "Phone", kind)
            else -> Route(d.id.toString(), d.productName?.toString()?.takeIf { it.isNotBlank() } ?: kind.replaceFirstChar(Char::uppercase), kind)
        }
    }
}

class CallService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        getSystemService(NotificationManager::class.java).createNotificationChannel(NotificationChannel(CHANNEL, "In a call", NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val notification = Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.ic_call).setContentTitle("Gryt")
            .setContentText("In a voice call").setOngoing(true).setContentIntent(open).build()
        val mic = checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
        val phone = if (intent?.getBooleanExtra(TELECOM, false) == true) ServiceInfo.FOREGROUND_SERVICE_TYPE_PHONE_CALL else 0
        val type = phone or (if (mic) ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE else 0)
        if (Build.VERSION.SDK_INT >= 29 && type != 0) startForeground(ID, notification, type) else startForeground(ID, notification)
        return START_NOT_STICKY
    }

    companion object {
        const val CHANNEL = "call"
        const val ID = 4201
    }
}

@Composable
fun CallSheet(shell: Shell, connection: ServerConnection, call: VoiceCall, audio: CallAudio) {
    val c = colors
    val context = LocalContext.current
    var routes by remember { mutableStateOf<List<Route>?>(null) }
    var pendingShare by remember { mutableStateOf<Pair<ServerConnection, Long>?>(null) }
    val consent = androidx.activity.compose.rememberLauncherForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult()
    ) { result ->
        val requested = pendingShare
        pendingShare = null
        val data = result.data
        if (requested != null && requested.first === connection && requested.second == connection.call?.since &&
            result.resultCode == android.app.Activity.RESULT_OK && data != null) {
            connection.shareScreen(context, data) { shell.show(it) }
        }
    }
    var cameraMenu by remember { mutableStateOf(false) }
    BottomSheet({ shell.callOpen = false }, 0.94f) {
        BackHandler(routes != null || cameraMenu) { routes = null; cameraMenu = false }
        CallHeader(shell, connection.server, call, connection.channels.firstOrNull { it.id == call.channelId && it.textInVoice }?.let { { shell.openVoiceChat(connection, it) } }) { shell.callOpen = false }
        if (connection.sharing || connection.canShareScreen()) {
            Txt(if (connection.sharing) "Stop sharing screen" else "Share screen", if (connection.sharing) c.dangerText else c.text, 14.sp,
                Modifier.fillMaxWidth().clickable(enabled = pendingShare == null) {
                    if (connection.sharing) ScreenService.stop(connection)
                    else call.since?.let { since ->
                        pendingShare = connection to since
                        try {
                            consent.launch(context.getSystemService(android.media.projection.MediaProjectionManager::class.java).createScreenCaptureIntent())
                        } catch (_: Exception) {
                            pendingShare = null
                            shell.show("Screen capture isn't available.")
                        }
                    }
                }.padding(space(3)), weight = FontWeight.W600, align = TextAlign.Center)
        }
        val line = when (val p = call.phase) {
            CallPhase.Asking -> "Asking the server…" to false
            CallPhase.Connecting -> "Connecting…" to false
            CallPhase.Connected -> null
            is CallPhase.Failed -> p.message to true
        }
        line?.let { (text, problem) ->
            Txt(text, if (problem) c.dangerText else c.muted, 14.sp, Modifier.fillMaxWidth().padding(horizontal = space(4), vertical = space(2)), weight = FontWeight.W600, align = TextAlign.Center)
        }
        Box(Modifier.weight(1f)) {
            CallTiles(connection, connection.people(call), shell::image)
            routes?.let { list -> RoutePicker(list, audio.current()) { if (audio.select(it.id)) routes = null } }
            if (cameraMenu && call.camera) CameraMenu(
                switch = { cameraMenu = false; connection.setCamera(context, true, !call.front) { shell.show(it) } },
                off = { cameraMenu = false; connection.setCamera(context, false) },
            )
        }
        Row(Modifier.fillMaxWidth().padding(vertical = space(3)), horizontalArrangement = Arrangement.spacedBy(space(3), Alignment.CenterHorizontally)) {
            val (lockedMic, lockedEar) = connection.serverMuted to connection.serverDeafened
            if (connection.pushToTalk && !call.muted && !lockedMic) TalkButton(connection)
            else ControlButton(if (call.muted || lockedMic) Icon.MicrophoneSlashFill else Icon.MicrophoneFill, if (call.muted || lockedMic) "Unmute" else "Mute", call.muted, blocked = lockedMic) {
                if (lockedMic) shell.show("You are server muted by an admin.") else connection.setVoice(!call.muted, call.deafened)
            }
            ControlButton(if (call.deafened || lockedEar) Icon.EarSlashFill else Icon.EarFill, if (call.deafened || lockedEar) "Undeafen" else "Deafen", call.deafened, blocked = lockedEar) {
                if (lockedEar) shell.show("You are server deafened by an admin.") else connection.setVoice(call.muted, !call.deafened)
            }
            if (call.camera) ControlButton(Icon.CameraFill, "Camera is on", live = true, selected = cameraMenu) { routes = null; cameraMenu = !cameraMenu }
            else if (call.conversation || connection.may(call.channelId, "share_video")) ControlButton(Icon.CameraSlashFill, "Turn the camera on") {
                shell.askCamera { ok ->
                    if (ok) connection.setCamera(context, true, call.front) { shell.show(it) } else shell.show("Gryt can't use the camera. Allow it in Settings.")
                }
            }
            ControlButton(Icon.SpeakerHighFill, audio.current()?.let { "Output: ${it.name}" } ?: "Choose output", selected = routes != null) {
                cameraMenu = false
                routes = if (routes == null) audio.outputs() else null
            }
            Box(
                Modifier.size(52.dp).clip(CircleShape).background(c.danger).clickable(role = Role.Button, onClick = shell::leaveCall).semantics { contentDescription = "Leave" },
                contentAlignment = Alignment.Center,
            ) { IconView(if (call.conversation) Icon.PhoneDisconnectFill else Icon.SignOutFill, 22.dp, ON_DANGER) }
        }
    }
}

val ON_DANGER = Color(0xFF2A0C0A)

@Composable
private fun CallHeader(shell: Shell, server: JoinedServer, call: VoiceCall, chat: (() -> Unit)?, shrink: () -> Unit) {
    val c = colors
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(call.since) {
        while (call.since != null) {
            now = System.currentTimeMillis()
            delay(1000)
        }
    }
    Row(Modifier.fillMaxWidth().padding(start = space(2), end = space(3), bottom = space(3)), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Box(Modifier.size(40.dp).clip(CircleShape).clickable(onClick = shrink).semantics { contentDescription = "Shrink the call" }, contentAlignment = Alignment.Center) {
            IconView(Icon.CaretDownBold, 20.dp, c.text)
        }
        ServerIcon(shell, server, 34.dp)
        Column(Modifier.weight(1f)) {
            Txt(call.name, c.text, 17.sp, weight = FontWeight.W700, oneLine = true)
            Row {
                Txt(shell.serverName(server.host), c.muted, 12.sp, oneLine = true)
                call.since?.let { Txt(" · ${callClock(maxOf(0, now - it) / 1000)}", c.success, 12.sp, oneLine = true) }
            }
        }
        chat?.let {
            Box(Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape).clickable(role = Role.Button, onClick = it).semantics { contentDescription = "Open the chat" }, contentAlignment = Alignment.Center) {
                IconView(Icon.ChatTeardropTextFill, 20.dp, c.text)
            }
        }
    }
}

@Composable
private fun CallTiles(connection: ServerConnection, people: List<CallPerson>, image: (String?) -> ImageBitmap?) {
    val shares = people.filter { it.id != connection.me }.flatMap { p -> (1..p.shares).map { p to it } }
    BoxWithConstraints(Modifier.fillMaxSize().padding(horizontal = space(2))) {
        // Shares sit full width above everyone, as in the phone app.
        val shareHeight = if (shares.isEmpty()) 0.dp else min(maxWidth * 9 / 16, maxHeight / 2)
        val left = maxHeight - (shareHeight + 8.dp) * shares.size
        val columns = if (people.size <= 2 && left > maxWidth) 1 else if (people.size <= 4) 2 else 3
        val rows = people.chunked(columns)
        val height = maxOf(80.dp, (left - 8.dp * (rows.size - 1)) / rows.size.coerceAtLeast(1))
        Column(Modifier.verticalScroll(rememberScrollState(), enabled = left < 0.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            shares.forEach { (p, track) -> key("${p.id}/$track") { ShareTile(connection, p, track, Modifier.fillMaxWidth().height(shareHeight)) } }
            rows.forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    row.forEach { CallTile(connection, it, image(it.picture), Modifier.weight(1f).height(height)) }
                    repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
    }
}

@Composable
private fun ShareTile(connection: ServerConnection, person: CallPerson, track: Int, modifier: Modifier) {
    val c = colors
    var watching by remember { mutableStateOf(false) }
    var full by remember { mutableStateOf(false) }
    Box(modifier.clip(RoundedCornerShape(16.dp)).background(c.surfaceRaised), contentAlignment = Alignment.Center) {
        if (watching) {
            VideoView(connection, person.id, track, Modifier.fillMaxSize().clickable(role = Role.Button, onClickLabel = "Opens it fullscreen") { full = true })
            if (full) FullscreenShare(connection, person.id, track) { full = false }
            Box(
                Modifier.align(Alignment.TopEnd).padding(8.dp).size(26.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.45f))
                    .clickable(role = Role.Button) { watching = false }.semantics { contentDescription = "Stop watching ${person.name}" },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.XBold, 14.dp, Color.White) }
        } else {
            Box(Modifier.clip(RoundedCornerShape(8.dp)).border(1.dp, c.muted, RoundedCornerShape(8.dp)).clickable(role = Role.Button) { watching = true }.padding(horizontal = 14.dp, vertical = 7.dp)) {
                Txt("Watch", c.text, 15.sp, weight = FontWeight.W600)
            }
        }
        Txt(person.name, if (watching) Color.White else c.text, 16.sp, Modifier.align(Alignment.BottomStart).padding(start = 12.dp, bottom = 9.dp, end = 34.dp), weight = FontWeight.W500, oneLine = true)
    }
}

// A watched share filling the screen, turned sideways when it's wider than a portrait phone.
@Composable
private fun FullscreenShare(connection: ServerConnection, user: String, track: Int, close: () -> Unit) {
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false)) {
        VideoView(connection, user, track, Modifier.fillMaxSize(), turn = true) {
            Box(
                Modifier.align(Alignment.TopEnd).padding(16.dp).size(40.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.5f))
                    .clickable(role = Role.Button, onClick = close).semantics { contentDescription = "Exit fullscreen" },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.CornersInBold, 20.dp, Color.White) }
        }
    }
}

// How loud one person is for you, held out of their tile.
@Composable
private fun VolumeSheet(connection: ServerConnection, person: CallPerson, close: () -> Unit) {
    val c = colors
    val percent = connection.volumes[person.id] ?: 100
    FloatingSheet(close) {
        Column(Modifier.padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(space(3))) {
            Txt(person.name, c.text, 20.sp, weight = FontWeight.W700, oneLine = true)
            Row {
                Txt(tr("Volume"), c.muted, 15.sp, Modifier.weight(1f), weight = FontWeight.W600)
                Txt("$percent%", c.text, 15.sp, weight = FontWeight.W600)
            }
            GrytSlider(percent, 0..200, 5, tr("Volume")) { if (it != percent) connection.askVolumes(person.id, it) }
            GrytButton(tr("Reset volume"), Tone.Neutral, Modifier.fillMaxWidth()) { connection.askVolumes(person.id) }
        }
    }
}

@Composable
private fun CallTiles(connection: ServerConnection, people: List<CallPerson>, image: (String?) -> ImageBitmap?) {
    val shares = people.filter { it.id != connection.me }.flatMap { p -> (1..p.shares).map { p to it } }
    BoxWithConstraints(Modifier.fillMaxSize().padding(horizontal = space(2))) {
        // Shares sit full width above everyone, as in the phone app.
        val shareHeight = if (shares.isEmpty()) 0.dp else min(maxWidth * 9 / 16, maxHeight / 2)
        val left = maxHeight - (shareHeight + 8.dp) * shares.size
        val columns = if (people.size <= 2 && left > maxWidth) 1 else if (people.size <= 4) 2 else 3
        val rows = people.chunked(columns)
        val height = maxOf(80.dp, (left - 8.dp * (rows.size - 1)) / rows.size.coerceAtLeast(1))
        Column(Modifier.verticalScroll(rememberScrollState(), enabled = left < 0.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            shares.forEach { (p, track) -> key("${p.id}/$track") { ShareTile(connection, p, track, Modifier.fillMaxWidth().height(shareHeight)) } }
            rows.forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    row.forEach { CallTile(connection, it, image(it.picture), Modifier.weight(1f).height(height)) }
                    repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
    }
}

@Composable
private fun ShareTile(connection: ServerConnection, person: CallPerson, track: Int, modifier: Modifier) {
    val c = colors
    var watching by remember { mutableStateOf(false) }
    var full by remember { mutableStateOf(false) }
    Box(modifier.clip(RoundedCornerShape(16.dp)).background(c.surfaceRaised), contentAlignment = Alignment.Center) {
        if (watching) {
            VideoView(connection, person.id, track, Modifier.fillMaxSize().clickable(role = Role.Button, onClickLabel = "Opens it fullscreen") { full = true })
            if (full) FullscreenShare(connection, person.id, track) { full = false }
            Box(
                Modifier.align(Alignment.TopEnd).padding(8.dp).size(26.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.45f))
                    .clickable(role = Role.Button) { watching = false }.semantics { contentDescription = "Stop watching ${person.name}" },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.XBold, 14.dp, Color.White) }
        } else {
            Box(Modifier.clip(RoundedCornerShape(8.dp)).border(1.dp, c.muted, RoundedCornerShape(8.dp)).clickable(role = Role.Button) { watching = true }.padding(horizontal = 14.dp, vertical = 7.dp)) {
                Txt("Watch", c.text, 15.sp, weight = FontWeight.W600)
            }
        }
        Txt(person.name, if (watching) Color.White else c.text, 16.sp, Modifier.align(Alignment.BottomStart).padding(start = 12.dp, bottom = 9.dp, end = 34.dp), weight = FontWeight.W500, oneLine = true)
    }
}

// A watched share filling the screen, turned sideways when it's wider than a portrait phone.
@Composable
private fun FullscreenShare(connection: ServerConnection, user: String, track: Int, close: () -> Unit) {
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false)) {
        VideoView(connection, user, track, Modifier.fillMaxSize(), turn = true) {
            Box(
                Modifier.align(Alignment.TopEnd).padding(16.dp).size(40.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.5f))
                    .clickable(role = Role.Button, onClick = close).semantics { contentDescription = "Exit fullscreen" },
                contentAlignment = Alignment.Center,
            ) { IconView(Icon.CornersInBold, 20.dp, Color.White) }
        }
    }
}

// How loud one person is for you, held out of their tile.
@Composable
private fun VolumeSheet(connection: ServerConnection, person: CallPerson, close: () -> Unit) {
    val c = colors
    val percent = connection.volumes[person.id] ?: 100
    FloatingSheet(close) {
        Column(Modifier.padding(SheetPadding), verticalArrangement = Arrangement.spacedBy(space(3))) {
            Txt(person.name, c.text, 20.sp, weight = FontWeight.W700, oneLine = true)
            Row {
                Txt(tr("Volume"), c.muted, 15.sp, Modifier.weight(1f), weight = FontWeight.W600)
                Txt("$percent%", c.text, 15.sp, weight = FontWeight.W600)
            }
            GrytSlider(percent, 0..200, 5, tr("Volume")) { if (it != percent) connection.askVolumes(person.id, it) }
            GrytButton(tr("Reset volume"), Tone.Neutral, Modifier.fillMaxWidth()) { connection.askVolumes(person.id) }
        }
    }
}

@Composable
private fun VolumeSlider(percent: Int, set: (Int) -> Unit) {
    val c = colors
    val pick by rememberUpdatedState(set)
    val said = tr("Volume")
    BoxWithConstraints(
        Modifier.fillMaxWidth().height(48.dp)
            .semantics {
                contentDescription = said
                progressBarRangeInfo = ProgressBarRangeInfo(percent.toFloat(), 0f..200f, 39)
                setProgress { pick((it / 5).roundToInt() * 5); true }
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    val at = { x: Float -> pick(((x / size.width).coerceIn(0f, 1f) * 40).roundToInt() * 5) }
                    val down = awaitFirstDown()
                    down.consume()
                    at(down.position.x)
                    drag(down.id) { it.consume(); at(it.position.x) }
                }
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        val done = percent / 200f
        Box(Modifier.fillMaxWidth().height(6.dp).clip(CircleShape).background(c.surfaceHover))
        Box(Modifier.fillMaxWidth(done).height(6.dp).clip(CircleShape).background(c.accent))
        Box(Modifier.offset(x = (maxWidth - 24.dp) * done).size(24.dp).clip(CircleShape).background(c.accent))
    }
}

@Composable
private fun CallTile(connection: ServerConnection, person: CallPerson, picture: ImageBitmap?, modifier: Modifier) {
    val c = colors
    var louder by remember { mutableStateOf(false) }
    if (louder) VolumeSheet(connection, person) { louder = false }
    val label = listOfNotNull(person.name, "speaking".takeIf { person.speaking }, if (person.deafened) "deafened" else if (person.muted) "muted" else null).joinToString(", ")
    val hold = if (person.id == connection.me) Modifier else Modifier.combinedClickable(onLongClickLabel = tr("Volume"), onLongClick = { connection.askVolumes(); louder = true }) {}
    BoxWithConstraints(modifier.clip(RoundedCornerShape(16.dp)).background(c.surfaceRaised).then(hold).semantics { contentDescription = label }) {
        val avatar = min(maxWidth, maxHeight) * 0.38f
        val mine = person.id == connection.me
        val mirror = mine && connection.call?.front != false
        if (if (mine) connection.call?.camera == true else person.camera) VideoView(connection, person.id, 0, Modifier.fillMaxSize().graphicsLayer { scaleX = if (mirror) -1f else 1f }, fill = true)
        else Box(
            Modifier.align(Alignment.Center).size(avatar + 10.dp).border(3.dp, if (person.speaking) c.success else Color.Transparent, CircleShape),
            contentAlignment = Alignment.Center,
        ) { Avatar(avatar, picture = picture) }
        Txt(person.name, c.text, 16.sp, Modifier.align(Alignment.BottomStart).padding(start = 12.dp, bottom = 9.dp, end = 34.dp), weight = FontWeight.W500, oneLine = true)
        if (person.deafened || person.muted) {
            Box(Modifier.align(Alignment.TopEnd).padding(8.dp).size(22.dp).clip(CircleShape).background(Color.Black.copy(alpha = 0.35f)), contentAlignment = Alignment.Center) {
                IconView(if (person.deafened) Icon.EarSlashFill else Icon.MicrophoneSlashFill, 13.dp, Color.White)
            }
        }
    }
}

@Composable
private fun TalkButton(connection: ServerConnection) {
    val c = colors
    Box(
        Modifier.size(52.dp).clip(CircleShape).background(if (connection.talking) c.accent else c.surfaceRaised)
            .pointerInput(connection) { detectTapGestures(onPress = { connection.talk(true); tryAwaitRelease(); connection.talk(false) }) }
            .semantics { contentDescription = "Hold to talk"; role = Role.Button; selected = connection.talking },
        contentAlignment = Alignment.Center,
    ) { IconView(Icon.MicrophoneFill, 22.dp, if (connection.talking) c.onAccent else c.text) }
}

@Composable
private fun ControlButton(icon: Icon, label: String, off: Boolean = false, selected: Boolean = false, blocked: Boolean = false, live: Boolean = false, onClick: () -> Unit) {
    val c = colors
    val fill = when {
        blocked -> c.surfaceRaised
        off -> c.danger.copy(alpha = 0.18f)
        live -> c.success.copy(alpha = 0.18f)
        selected -> c.surfaceHover
        else -> c.surfaceRaised
    }
    Box(
        Modifier.size(52.dp).alpha(if (blocked) 0.6f else 1f).clip(CircleShape).background(fill).clickable(role = Role.Button, onClick = onClick).semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        IconView(icon, 22.dp, if (off || blocked) c.dangerText else if (live) c.success else c.text)
        if (blocked) IconView(Icon.LockSimpleFill, 12.dp, c.dangerText, Modifier.align(Alignment.BottomEnd).padding(8.dp))
    }
}

@Composable
private fun BoxScope.RoutePicker(routes: List<Route>, current: Route?, pick: (Route) -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.lg)
    Column(Modifier.align(Alignment.BottomCenter).padding(horizontal = space(4), vertical = space(2)).fillMaxWidth().clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape)) {
        if (routes.isEmpty()) Txt("Nothing to choose from yet.", c.muted, 14.sp, Modifier.padding(horizontal = space(4), vertical = space(3)))
        routes.forEach { route ->
            val on = route.id == current?.id
            Row(
                Modifier.fillMaxWidth().clickable(role = Role.Button) { pick(route) }.padding(horizontal = space(4), vertical = space(3)).semantics { contentDescription = route.name },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(space(3)),
            ) {
                IconView(routeIcon(route.kind), 20.dp, if (on) c.accent else c.text)
                Txt(route.name, if (on) c.accent else c.text, 16.sp, Modifier.weight(1f), weight = if (on) FontWeight.W600 else FontWeight.W400, oneLine = true)
                if (on) IconView(Icon.CheckBold, 18.dp, c.accent)
            }
        }
    }
}

@Composable
private fun BoxScope.CameraMenu(switch: () -> Unit, off: () -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.lg)
    Column(Modifier.align(Alignment.BottomCenter).padding(horizontal = space(4), vertical = space(2)).fillMaxWidth().clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape)) {
        listOf(Triple("Switch camera", c.text, switch), Triple("Turn camera off", c.dangerText, off)).forEach { (label, tint, act) ->
            Txt(label, tint, 16.sp, Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = act).padding(horizontal = space(4), vertical = space(3)))
        }
    }
}

private fun routeIcon(kind: String) = when (kind) {
    "receiver" -> Icon.DeviceMobile
    "headphones" -> Icon.Headphones
    "bluetooth" -> Icon.Bluetooth
    "car" -> Icon.Car
    "speaker" -> Icon.SpeakerHigh
    else -> Icon.Devices
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun BoxScope.CallButton(shell: Shell, connection: ServerConnection, call: VoiceCall) {
    val c = colors
    var fanned by remember { mutableStateOf(false) }
    BackHandler(fanned) { fanned = false }
    if (fanned) Box(Modifier.fillMaxSize().background(Color(5, 6, 9, 140)).clickable { fanned = false }.semantics { contentDescription = "Close call controls" })
    val bottom = Bar.space()
    val left = twoPane(shell)
    val corner = if (left) Alignment.BottomStart else Alignment.BottomEnd
    val side = if (left) Modifier.padding(start = Bar.inset) else Modifier.padding(end = Bar.inset)
    if (fanned) {
        Column(Modifier.align(corner).then(side).padding(bottom = bottom + 68.dp), horizontalAlignment = if (left) Alignment.Start else Alignment.End, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Txt(call.name, c.success, 12.sp, Modifier.padding(end = 6.dp), weight = FontWeight.W700, oneLine = true)
            FanItem(if (call.muted) "Unmute" else "Mute", if (call.muted) Icon.MicrophoneSlashFill else Icon.MicrophoneFill, if (call.muted) c.dangerText else c.text) {
                connection.setVoice(!call.muted, call.deafened)
            }
            FanItem(if (call.deafened) "Undeafen" else "Deafen", if (call.deafened) Icon.EarSlashFill else Icon.EarFill, if (call.deafened) c.dangerText else c.text) {
                connection.setVoice(call.muted, !call.deafened)
            }
            FanItem("Leave", Icon.SignOutFill, ON_DANGER, c.danger) {
                fanned = false
                shell.leaveCall()
            }
        }
    }
    Box(
        Modifier.align(corner).then(side).padding(bottom = bottom).size(56.dp).clip(CircleShape).border(3.dp, c.success, CircleShape)
            .combinedClickable(role = Role.Button, onLongClick = { fanned = !fanned }) {
                fanned = false
                shell.callOpen = true
            }
            .semantics { contentDescription = "Show the call, ${call.name}" },
        contentAlignment = Alignment.Center,
    ) { ServerIcon(shell, connection.server, 50.dp, Modifier.clip(CircleShape)) }
    Box(
        Modifier.align(corner).padding(start = if (left) Bar.inset + 39.dp else 0.dp, end = if (left) 0.dp else Bar.inset - 5.dp, bottom = bottom - 5.dp).size(22.dp).clip(CircleShape).background(c.success).border(2.dp, c.bg, CircleShape),
        contentAlignment = Alignment.Center,
    ) { IconView(Icon.PhoneFill, 11.dp, c.bg) }
}

@Composable
private fun FanItem(label: String, icon: Icon, ink: Color, fill: Color = colors.surfaceRaised, onClick: () -> Unit) {
    Row(
        Modifier.heightIn(min = 44.dp).clip(RoundedCornerShape(22.dp)).background(fill).clickable(role = Role.Button, onClick = onClick).padding(start = 12.dp, end = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        IconView(icon, 18.dp, ink)
        Txt(label, ink, 15.sp, weight = FontWeight.W600)
    }
}

@Composable
fun IncomingCallCard(shell: Shell, connection: ServerConnection, ring: Ring) {
    val c = colors
    val context = LocalContext.current
    DisposableEffect(ring.conversationId) {
        val tone = InAppRingtone(context, shell.notify?.ringtone).apply { if (!shell.calls.ringing(connection.server.host, ring.conversationId)) start() }
        onDispose { tone.stop() }
    }
    LaunchedEffect(ring) {
        delay(maxOf(0, ring.expiresAt - System.currentTimeMillis()))
        if (connection.ringing == ring) connection.ringing = null
    }
    val shape = RoundedCornerShape(Radius.lg)
    Column(
        Modifier.padding(WindowInsets.statusBars.asPaddingValues()).padding(top = space(2), start = space(3), end = space(3)).fillMaxWidth()
            .clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape).padding(space(4)),
        verticalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(space(3))) {
            Avatar(40.dp, picture = shell.picture(connection, ring.fromId))
            Column(Modifier.weight(1f)) {
                Txt(connection.title(ring.conversationId, ring.fromName), c.text, 17.sp, weight = FontWeight.W600, oneLine = true)
                Txt("${ring.fromName} is calling", c.muted, 13.sp, oneLine = true)
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(space(2))) {
            GrytButton("Answer", modifier = Modifier.weight(1f), size = ButtonSize.Medium) { shell.answer(connection.server.host, ring.conversationId) }
            GrytButton("Decline", Tone.Ghost, Modifier.weight(1f), size = ButtonSize.Medium) { connection.decline(ring.conversationId) }
        }
    }
}

@Composable
fun VoiceSeats(seats: List<Seat>, picture: (String) -> ImageBitmap? = { null }) {
    val c = colors
    Column(Modifier.fillMaxWidth().padding(bottom = 6.dp)) {
        seats.forEach { seat ->
            Row(Modifier.fillMaxWidth().heightIn(min = 30.dp).padding(start = 60.dp, end = 14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Avatar(22.dp, picture = picture(seat.user))
                Txt(seat.name, c.muted, 14.sp, Modifier.weight(1f), oneLine = true)
                if (seat.deafened) IconView(Icon.EarSlashFill, 14.dp, c.dangerText) else if (seat.muted) IconView(Icon.MicrophoneSlashFill, 14.dp, c.dangerText)
            }
        }
    }
}

