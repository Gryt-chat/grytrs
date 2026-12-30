package chat.gryt.app

import android.Manifest
import android.app.KeyguardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.ComponentActivity
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.setContent
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.zIndex
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import androidx.compose.ui.unit.sp
import chat.gryt.core.trn
import kotlin.math.abs
import kotlin.math.round
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import androidx.compose.ui.layout.ContentScale
import chat.gryt.core.tr
import chat.gryt.core.trf

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        // Any style but auto turns off Android's own strip behind the buttons. The theme picks the icon colour.
        enableEdgeToEdge(navigationBarStyle = SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT))
        super.onCreate(savedInstanceState)
        val shell = kept ?: Shell(applicationContext, intent, appScope).also { kept = it }
        var micAnswer: (Boolean) -> Unit = {}
        val notifyWaiting = mutableListOf<(Boolean) -> Unit>()
        val notify = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            notifyWaiting.toList().also { notifyWaiting.clear() }.forEach { it(granted) }
        }
        shell.askNotify = { then ->
            if (Build.VERSION.SDK_INT < 33 || checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) then(true)
            else if (notifyWaiting.add(then) && notifyWaiting.size == 1) notify.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        val mic = registerForActivityResult(ActivityResultContracts.RequestPermission()) {
            micAnswer(it)
            if (it && Build.VERSION.SDK_INT >= 33) notify.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        shell.askMic = { then ->
            micAnswer = then
            mic.launch(Manifest.permission.RECORD_AUDIO)
        }
        var cameraAnswer: (Boolean) -> Unit = {}
        val camera = registerForActivityResult(ActivityResultContracts.RequestPermission()) { cameraAnswer(it) }
        shell.askCamera = { then ->
            if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) then(true)
            else {
                cameraAnswer = then
                camera.launch(Manifest.permission.CAMERA)
            }
        }
        var ownerAnswer: (Boolean) -> Unit = {}
        val unlock = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { ownerAnswer(it.resultCode == RESULT_OK) }
        shell.askOwner = { title, then -> askOwner(title, then) { intent -> ownerAnswer = then; unlock.launch(intent) } }
        lifecycle.addObserver(LifecycleEventObserver { _, e ->
            if (e == Lifecycle.Event.ON_START) shell.foreground = true
            if (e == Lifecycle.Event.ON_STOP) shell.foreground = false
        })
        if (savedInstanceState == null) opened(intent)
        shell.speak()
        setContent {
            key(shell.language, shell.languageCame) { GrytTheme(shell.appearance, shell.palette) { FoldLayout(this, shell) } }
            LaunchedEffect(Unit) {
                kotlinx.coroutines.delay(5000)
                shell.awaitingLanguage = false
            }
            GrytTheme(shell.appearance, shell.palette) {
                AnimatedVisibility(shell.awaitingLanguage, enter = fadeIn(tween(0)), exit = fadeOut(tween(250))) {
                    Box(Modifier.fillMaxSize().background(colors.bg), contentAlignment = Alignment.Center) { Image(painterResource(R.drawable.logo), null, Modifier.size(72.dp).clip(CircleShape)) }
                }
            }
            // Out here, so it stays open when a language arrives and the rest is drawn again.
            if (shell.addingLanguage) GrytTheme(shell.appearance, shell.palette) { LanguageAddSheet(shell) }
        }
    }

    private fun askOwner(title: String, then: (Boolean) -> Unit, unlock: (Intent) -> Unit) {
        val keyguard = getSystemService(KeyguardManager::class.java)
        if (!keyguard.isDeviceSecure) return then(true)
        if (Build.VERSION.SDK_INT < 29) {
            @Suppress("DEPRECATION")
            return keyguard.createConfirmDeviceCredentialIntent(title, null)?.let(unlock) ?: then(false)
        }
        val prompt = BiometricPrompt.Builder(this).setTitle(title)
        if (Build.VERSION.SDK_INT >= 30) prompt.setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL)
        else @Suppress("DEPRECATION") prompt.setDeviceCredentialAllowed(true)
        prompt.build().authenticate(CancellationSignal(), mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
            override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = then(true)
            override fun onAuthenticationError(code: Int, message: CharSequence) = then(false)
        })
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        opened(intent)
    }

    private fun opened(intent: Intent) {
        if (Build.VERSION.SDK_INT >= 27 && (intent.action == SHOW_RING || intent.action == ANSWER)) {
            setShowWhenLocked(true)
            setTurnScreenOn(true)
        }
        answerFrom(intent)
        intent.data?.takeIf { it.scheme == "gryt" && it.host == "auth" }?.let { kept?.signedInAt(it.toString()) }
        readShare(this, intent)?.let { s ->
            kept?.share = s
            if (s.dropped > 0) kept?.show(trf("Only {count} at a time", "count" to MAX_ATTACHMENTS), trn(s.dropped, "{count} more file was left out.", "{count} more files were left out."))
        }
        intent.getStringExtra(PUSH_TAG)?.let { kept?.openPushed(it, intent.getStringExtra(PUSH_BLOB).orEmpty()) }
    }

    companion object {
        private val appScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        private var kept: Shell? = null
    }
}

private val UNREAD = Color(0xFFED756E)
private val ON_UNREAD = Color(0xFF2A0C0A)

object Bar {
    val height = 60.dp
    val inset = 21.dp
    val gap = 12.dp

    @Composable
    fun bottom(): Dp = max(21.dp, WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() + 8.dp)

    @Composable
    fun space(): Dp = height + bottom() + gap
}

@Composable
fun ShellView(shell: Shell) = WithServerEmoji(shell) { Screens(shell) }

@Composable
private fun Screens(shell: Shell) {
    val pager = remember { PagerState(shell.tab.ordinal) { Tab.entries.size } }
    LaunchedEffect(shell.tab) { if (pager.currentPage != shell.tab.ordinal || pager.currentPageOffsetFraction != 0f) pager.animateScrollToPage(shell.tab.ordinal) }
    LaunchedEffect(pager.settledPage) { shell.tab = Tab.entries[pager.settledPage] }
    BackHandler(shell.switcherOpen) { shell.switcherOpen = false }

    // Kept a moment longer: the page sliding off still shows the twenty-four words.
    val secret = shell.youPage == YouPage.Identity && shell.tab == Tab.You
    val window = LocalActivity.current?.window
    LaunchedEffect(secret) {
        if (secret) window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        else { delay(2L * SLIDE); window?.clearFlags(WindowManager.LayoutParams.FLAG_SECURE) }
    }

    val due = shell.tourDue
    LaunchedEffect(due) {
        delay(1500)
        if (due != null && shell.foreground) shell.startTour(due, asks = true)
    }

    val width = with(LocalDensity.current) { paneWidth().toPx() }
    val pull = remember(pager) { SwitcherPull({ pager.currentPage == 0 && pager.settledPage == 0 }, { width }, { shell.switcherPull = it }) { shell.switcherOpen = true } }
    Box(Modifier.fillMaxSize().background(colors.bg)) {
        HorizontalPager(pager, Modifier.fillMaxSize().behindLift(shell).nestedScroll(pull), beyondViewportPageCount = 1, overscrollEffect = null) { page ->
            when (Tab.entries[page]) {
                Tab.Server -> ServerTab(shell)
                Tab.Messages -> MessagesScreen(shell)
                Tab.Notifications -> InboxScreen(shell)
                Tab.You -> YouScreen(shell)
            }
        }
        val connection = shell.connection
        connection?.let { NotifyMenu(shell, it) }
        val beside = twoPane(shell)
        val channel = connection?.let { if (beside) openChannel(shell, it) else it.channels.firstOrNull { c -> c.id == shell.channelId && shell.tab == Tab.Server } }
        val dm = shell.openDm?.takeIf { shell.tab == Tab.Messages }?.let { t -> shell.connections[t.host]?.let { conn -> conn.conversations.firstOrNull { it.id == t.id }?.let { conn to it } } }
        val left = navigationWidth()
        TabBar(shell, pager, Modifier.behindLift(shell).then(if (left == null) Modifier.align(Alignment.BottomCenter) else Modifier.align(Alignment.BottomStart).width(left)))
        val over = connection?.takeIf { channel != null && !beside }
        SlidePage(over?.let { it to channel!! }, { (on, c) -> on.server.host to c.id }, { shell.channelId = null }, shell.bare) { (on, c) -> ChannelScreen(shell, on, c) }
        SlidePage(openChain(over, channel?.id), { it.summary.threadId }, { over?.chain = null }, shell.bare) { t -> if (over != null) ThreadScreen(shell, over, channel, t, false) }
        SlidePage(over?.thread, { it.summary.threadId }, { over?.thread = null }, shell.bare) { t -> if (over != null) ThreadScreen(shell, over, channel, t, false) }
        SlidePage(dm, { (on, c) -> on.server.host to c.id }, { shell.openDm = null }, shell.bare) { (on, c) -> DmThemed(shell) { DmScreen(shell, on, c) } }
        SlidePage(openChain(dm?.first, dm?.second?.id), { it.summary.threadId }, { dm?.first?.chain = null }, shell.bare) { t -> dm?.let { (on, c) -> ThreadScreen(shell, on, null, t, false, c) } }
        shell.inCall?.let { c -> c.call?.let { call -> if (!shell.callOpen) CallButton(shell, c, call) } }
        MembersDrawer(shell)
        (dm?.first ?: connection.takeIf { channel != null })?.let { on -> shell.held?.let { HeldMenu(shell, on, it, channel = dm == null) } }
        if (dm != null) {
            if (shell.dmInfoOpen) DmThemed(shell) { DmInfoSheet(shell, dm.first, dm.second, { shell.dmInfoOpen = false }) { shell.jumpTo = it } }
            if (shell.dmDraft?.trying == false) DmThemed(shell) { DmThemeSheet(shell) }
            if (shell.discordOpen) DiscordImportSheet(dm.first, dm.second) { shell.discordOpen = false; dm.first.discordStop() }
            if (shell.comparing) CompareSheet(shell, dm.first, dm.second) { shell.comparing = false }
            dm.first.picking?.let { EmojiPicker(shell, dm.first, it) }
        } else if (connection != null && channel != null) {
            if (shell.pinsOpen) PinsSheet(connection, channel.id, { shell.pinsOpen = false }) { connection.jumpTo(channel.id, it) { id -> shell.jumpTo = id } }
            if (connection.composingTopic) NewTopicSheet(connection, channel.tags)
            if (connection.polling) PollSheet(connection, channel.id)
            connection.picking?.let { EmojiPicker(shell, connection, it) }
        }
        ServerSwitcher(shell)
        if (shell.addServerOpen) AddServerSheet(shell)
        if (shell.importingTheme) ThemeImportSheet(shell)
        shell.editingColour?.let { ColourSheet(shell, it) }
        shell.heldDm?.let { ChatRowMenu(shell, it) }
        shell.heldServer?.let { ServerHoldMenu(shell, it) }
        SlidePage(Unit.takeIf { shell.requestsOpen }, { it }, { shell.requestsOpen = false }, shell.bare) { RequestsScreen(shell) }
        SlidePage(Unit.takeIf { shell.messageRequestsOpen }, { it }, { shell.messageRequestsOpen = false }, shell.bare) { MessageRequestsScreen(shell) }
        SlidePage(Unit.takeIf { shell.newMessageOpen }, { it }, { shell.newMessageOpen = false }, shell.bare) { NewMessageScreen(shell) }
        shell.share?.let { ShareSheet(shell, it) }
        shell.groupSettings?.let { t -> shell.connections[t.host]?.let { conn -> conn.conversations.firstOrNull { it.id == t.id }?.let { GroupSettingsSheet(shell, conn, it) } } }
        SlidePage(connection?.takeIf { shell.settingsOpen }, { it.server.host }, { shell.settingsOpen = false }, shell.bare) { ServerSettingsScreen(shell, it.server, it) }
        SlidePage(connection?.scopeChannel, { it.id }, { connection?.scopeChannel = null }, shell.bare) { channel -> connection?.let { ChannelPermissionsScreen(it, channel) } }
        shell.channelEditing?.let { e -> connection?.let { ChannelEditor(shell, it, e) } }
        SlidePage(connection?.let { shell.channelSettings }, { it }, { shell.channelSettings = null }, shell.bare) { page -> connection?.let { SettingsFormScreen(shell, it, page) { shell.channelSettings = null } } }
        shell.moderating?.let { m -> connection?.let { ModerationSheet(shell, it, m) } }
        if (shell.callOpen) shell.inCall?.let { c -> c.call?.let { CallSheet(shell, c, it, shell.audio) } }
        if (!shell.welcomeSeen && !shell.awaitingLanguage) Welcome(shell)
        shell.touring?.let { key(it) { TourOverlay(shell, it) } }
        shell.card?.let { open -> shell.connections[open.host]?.let { MemberCardSheet(shell, open, it) } }
        AnimatedVisibility(shell.backupUnreachable, enter = fadeIn(tween(200)), exit = fadeOut(tween(200))) { BackupUnreachable(shell) }
        shell.sheet?.let { ActionSheet(shell, it) }
        shell.accounts.switching?.let { Switching(it) }
        PushPrompt(shell)
        ApprovePrompt(shell)
        TermsPrompt(shell)
        shell.connections.values.firstOrNull { it.ringing != null }?.let { c -> c.ringing?.let { IncomingCallCard(shell, c, it) } }
        ToastView(shell)
    }
}

class SwitcherPull(private val atStart: () -> Boolean, private val width: () -> Float, private val follow: (Float) -> Unit, private val open: () -> Unit) : NestedScrollConnection {
    private var pulled = 0f

    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset {
        if (available.x >= 0 || pulled == 0f) return Offset.Zero
        val back = available.x.coerceAtLeast(-pulled)
        pulled += back
        follow(pulled / (width() * DRAWER))
        return Offset(back, 0f)
    }

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
        if (source == NestedScrollSource.UserInput && available.x > 0 && atStart()) {
            pulled = (pulled + available.x).coerceAtMost(width() * DRAWER)
            follow(pulled / (width() * DRAWER))
        }
        return Offset.Zero
    }

    override suspend fun onPreFling(available: Velocity): Velocity {
        val w = width()
        if (pulled > 0 && leaves(pulled, available.x, w * DRAWER)) open()
        pulled = 0f
        follow(0f)
        return Velocity.Zero
    }
}

const val DRAWER = 0.74f
private const val FLICK = 0.2f

fun selectTab(shell: Shell, tab: Tab, from: Tab = shell.tab) {
    if (from != tab) shell.tab = tab else if (tab == Tab.Server) shell.switcherOpen = true
}

@Composable
fun TabBar(shell: Shell, pager: PagerState, modifier: Modifier = Modifier) {
    val c = colors
    val pill = RoundedCornerShape(30.dp)
    val scope = rememberCoroutineScope()
    BoxWithConstraints(
        modifier.padding(start = Bar.inset, end = Bar.inset, bottom = Bar.bottom()).fillMaxWidth().height(Bar.height)
            .clip(pill).background(c.barFill).border(1.dp, c.neutralAlpha3, pill)
            .pointerInput(pager) {
                val last = Tab.entries.size - 1f
                val slotPx = size.width.toFloat() / Tab.entries.size
                val tracker = VelocityTracker()
                var at = 0f
                var start = Tab.Server
                detectHorizontalDragGestures(
                    onDragStart = {
                        at = pager.currentPage + pager.currentPageOffsetFraction
                        start = shell.tab
                        tracker.resetTracking()
                    },
                    onHorizontalDrag = { change, dx ->
                        tracker.addPosition(change.uptimeMillis, change.position)
                        at = (at + dx / slotPx).coerceIn(0f, last)
                        pager.requestScrollToPage(round(at).toInt(), at - round(at))
                    },
                    onDragEnd = {
                        val settled = round(at + tracker.calculateVelocity().x / slotPx * FLICK).coerceIn(0f, last).toInt()
                        scope.launch { pager.animateScrollToPage(settled) }
                        selectTab(shell, Tab.entries[settled], start)
                    },
                )
            },
    ) {
        val slot = maxWidth / Tab.entries.size
        val at = (pager.currentPage + pager.currentPageOffsetFraction).coerceIn(0f, Tab.entries.size - 1f)
        val away = abs(at - round(at))
        Box(
            Modifier.offset(x = 6.dp + slot * at, y = 6.dp).width(slot - 12.dp).height(Bar.height - 12.dp)
                .graphicsLayer { scaleX = 1 + away * 2 * 0.28f }.clip(RoundedCornerShape(24.dp)).background(c.capsule),
        )
        Row(Modifier.fillMaxSize()) {
            for (tab in Tab.entries) {
                val on = shell.tab == tab
                val tint = if (on) c.accent else c.text
                val count = when (tab) { Tab.Messages -> shell.dmsWaiting; Tab.Notifications -> shell.inbox.unseen; else -> 0 }
                val label = when (tab) {
                    Tab.Server -> tr("Server")
                    Tab.Messages -> if (count > 0) trf("Messages, {count} unread", "count" to count) else tr("Messages")
                    Tab.Notifications -> if (count > 0) trf("Notifications, {count} new", "count" to count) else tr("Notifications")
                    Tab.You -> tr("You")
                }
                Box(
                    Modifier.weight(1f).fillMaxHeight().tourTarget(if (tab == Tab.You) "you-tab" else null)
                        .semantics { contentDescription = label; selected = shell.tab == tab }
                        .clickable(remember { MutableInteractionSource() }, null, role = Role.Tab) { selectTab(shell, tab) },
                    contentAlignment = Alignment.Center,
                ) {
                    if (count > 0) Box(
                        Modifier.offset(x = 12.dp, y = (-10).dp).heightIn(min = 18.dp).widthIn(min = 18.dp).clip(CircleShape).background(UNREAD).padding(horizontal = 5.dp).zIndex(1f), contentAlignment = Alignment.Center,
                    ) { Txt(if (count > 99) "99+" else "$count", ON_UNREAD, 11.sp, weight = FontWeight.W700) }
                    when (tab) {
                        Tab.Server -> IconView(if (on) Icon.HouseLineFill else Icon.HouseLine, 21.33.dp, tint)
                        Tab.Messages -> IconView(if (on) Icon.ChatTeardropTextFill else Icon.ChatTeardropText, 21.33.dp, tint)
                        Tab.Notifications -> IconView(if (on) Icon.BellFill else Icon.Bell, 21.33.dp, tint)
                        Tab.You -> {
                            LaunchedEffect(shell.shownName) { shell.drawOwl() }
                            Avatar(25.33.dp, Modifier.border(1.33.dp, c.avatarRing, CircleShape), shell.owl, shell.picture)
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun Avatar(size: Dp, modifier: Modifier = Modifier, image: ImageBitmap? = null, picture: ImageBitmap? = null, initial: String? = null) {
    val shown = picture ?: image
    if (shown != null) Image(shown, null, modifier.size(size).clip(CircleShape), contentScale = ContentScale.Crop)
    else Box(modifier.size(size).clip(CircleShape).background(colors.surfaceHover), contentAlignment = Alignment.Center) {
        initial?.let { Txt(it, colors.text, (size.value * 0.42f).sp, weight = FontWeight.W600) }
    }
}

// The top of every tab, so nothing moves when you switch between them.
val TAB_HEADER = 60.dp

@Composable
fun HeaderButton(icon: Icon, label: String, modifier: Modifier = Modifier, filled: Boolean = false, onClick: () -> Unit) = Box(
    // Over a picture or a colour it's solid, or the icon would sink into it.
    modifier.size(44.dp).clip(CircleShape).background(if (filled) colors.surface.copy(alpha = 0.85f) else colors.text.copy(alpha = 0.07f))
        .semantics { contentDescription = label }.clickable(role = Role.Button, onClick = onClick),
    contentAlignment = Alignment.Center,
) { IconView(icon, 20.dp, colors.text) }

enum class Tone { Primary, Neutral, Ghost, Danger }

enum class ButtonSize(val minHeight: Dp, val paddingH: Dp, val font: Int) { Small(36.dp, 16.dp, 14), Medium(40.dp, 20.dp, 14), Large(48.dp, 24.dp, 16) }

@Composable
fun GrytButton(label: String, tone: Tone = Tone.Primary, modifier: Modifier = Modifier, size: ButtonSize = ButtonSize.Large, icon: (@Composable () -> Unit)? = null, onClick: () -> Unit) {
    val c = colors
    val source = remember { MutableInteractionSource() }
    val pressed by source.collectIsPressedAsState()
    val scale by animateFloatAsState(if (pressed) 0.96f else 1f, label = "press")
    val fill = when (tone) { Tone.Primary -> c.accent; Tone.Neutral -> c.surfaceRaised; Tone.Ghost, Tone.Danger -> Color.Transparent }
    val ink = when (tone) { Tone.Primary -> c.onAccent; Tone.Neutral -> c.text; Tone.Ghost -> c.muted; Tone.Danger -> c.dangerText }
    Row(
        modifier.graphicsLayer { scaleX = scale; scaleY = scale }.heightIn(min = size.minHeight)
            .clip(RoundedCornerShape(Radius.full)).background(fill)
            .clickable(source, null, role = Role.Button, onClick = onClick)
            .padding(horizontal = size.paddingH),
        horizontalArrangement = Arrangement.spacedBy(space(2), Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        icon?.invoke()
        Txt(label, ink, size.font.sp, weight = FontWeight.W600, oneLine = true)
    }
}

@Composable
fun Spinner(color: Color, size: Dp = 20.dp) {
    val turn by rememberInfiniteTransition(label = "spin").animateFloat(0f, 360f, infiniteRepeatable(tween(900, easing = LinearEasing)), label = "turn")
    Canvas(Modifier.size(size).graphicsLayer { rotationZ = turn }) {
        drawArc(color, 0f, 270f, false, style = Stroke(this.size.width / 9, cap = StrokeCap.Round))
    }
}

@Composable
fun ToastView(shell: Shell) {
    val toast = shell.toast ?: return
    val c = colors
    LaunchedEffect(toast.id) {
        delay(4000)
        if (shell.toast?.id == toast.id) shell.toast = null
    }
    val shape = RoundedCornerShape(Radius.md)
    Row(
        Modifier.padding(WindowInsets.statusBars.asPaddingValues()).padding(top = space(2), start = space(4), end = space(4))
            .fillMaxWidth().height(IntrinsicSize.Min).clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape)
            .clickable { shell.toast = null },
    ) {
        Column(Modifier.padding(space(3)), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(toast.title, c.text, 14.sp, weight = FontWeight.W600)
            toast.detail?.let { Txt(it, c.muted, 13.sp, lineHeight = 18.sp) }
        }
    }
}
