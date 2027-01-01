package chat.gryt.app

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import chat.gryt.core.tr
import chat.gryt.core.trf

@Composable
private fun Page(shell: Shell, title: String, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxSize().background(colors.bg).imePadding()) {
        YouHeader(title) { shell.youPage = null }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(4))) {
            content()
            Spacer(Modifier.height(Bar.space()))
        }
    }
}

@Composable
private fun Line(text: String) = Txt(text, colors.muted, 15.sp, lineHeight = 21.sp)

@Composable
fun IdentityScreen(shell: Shell) {
    val c = colors
    val context = LocalContext.current
    val shown = shell.tab == Tab.You
    val words = shell.words.takeIf { shown }
    var entry by remember { mutableStateOf("") }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle) {
        val hide = LifecycleEventObserver { _, e -> if (e == Lifecycle.Event.ON_PAUSE) shell.hideWords() }
        lifecycle.addObserver(hide)
        onDispose {
            lifecycle.removeObserver(hide)
            shell.hideWords()
            shell.stopScan()
        }
    }
    LaunchedEffect(shown) {
        if (!shown) {
            shell.hideWords()
            shell.stopScan()
        }
    }
    LaunchedEffect(shell.scannedWords) {
        shell.scannedWords?.let {
            entry = it
            shell.scannedWords = null
        }
    }
    LaunchedEffect(shell.restores) { entry = "" }
    Page(shell, tr("Your identity")) {
        Txt(tr("Twenty-four words"), c.text, 17.sp, weight = FontWeight.W600)
        Line(tr("These words are your identity, not a password for it. Anyone who reads them is you on every server you've joined, and if you lose them you lose those memberships. The key is worked out from the words and isn't stored anywhere else."))
        val shape = RoundedCornerShape(Radius.lg)
        Column(Modifier.fillMaxWidth().clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape).padding(space(3)), verticalArrangement = Arrangement.spacedBy(space(2))) {
            (0 until 12).forEach { row ->
                Row {
                    listOf(row, row + 12).forEach { i ->
                        val word = words?.getOrNull(i)
                        Row(Modifier.weight(1f).semantics { contentDescription = word ?: trf("Hidden word {number}", "number" to i + 1) }, horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                            Txt("${i + 1}.", c.muted, 13.sp)
                            Txt(word ?: "••••••", c.text, 16.sp, weight = FontWeight.W600)
                        }
                    }
                }
            }
        }
        if (words != null) {
            GrytButton(tr("Hide my words"), Tone.Neutral, Modifier.fillMaxWidth()) { shell.hideWords() }
            GrytButton(tr("Copy to clipboard"), Tone.Neutral, Modifier.fillMaxWidth()) { shell.copyWords() }
        } else {
            GrytButton(tr("Show my words"), modifier = Modifier.fillMaxWidth()) { shell.revealWords() }
        }
        Spacer(Modifier.height(space(4)))
        Txt(tr("Restore from words"), c.text, 17.sp, weight = FontWeight.W600)
        Row(horizontalArrangement = Arrangement.spacedBy(space(2))) {
            IconView(Icon.ShieldWarningFill, 20.dp, c.warning8)
            Txt(tr("This replaces the identity on this phone. Every server you joined with the current one stops recognising you. Those memberships aren't deleted, they just can't be reached from here."), c.text, 14.sp, lineHeight = 20.sp)
        }
        if (shell.scanning == "words") ScanBox(shell, tr("Point the camera at the code in Settings on a device that has your key."))
        else GrytButton(tr("Scan a code instead"), Tone.Neutral, Modifier.fillMaxWidth()) { shell.startScan("words") }
        WordsEntry(shell, entry) { entry = it }
        GrytButton(tr("Restore"), Tone.Neutral, Modifier.fillMaxWidth()) { shell.restore(entry) }
    }
}

@Composable
private fun WordsEntry(shell: Shell, entry: String, onChange: (String) -> Unit) {
    val c = colors
    val field = RoundedCornerShape(Radius.md)
    BasicTextField(
        entry,
        {
            onChange(it)
            shell.restoreError = null
        },
        Modifier.fillMaxWidth().heightIn(min = 96.dp).clip(field).background(c.surface)
            .border(1.dp, if (shell.restoreError == null) c.border else c.danger, field)
            .semantics { contentDescription = tr("Your twenty-four words") }.padding(space(3)),
        textStyle = TextStyle(color = c.text, fontSize = 15.sp, fontFamily = Atkinson),
        cursorBrush = SolidColor(c.accent),
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false),
    )
    shell.restoreError?.let { Txt(it, c.dangerText, 14.sp) }
}

@Composable
fun BackupUnreachable(shell: Shell) {
    val c = colors
    var restoring by remember { mutableStateOf(false) }
    var entry by remember { mutableStateOf("") }
    Box(Modifier.fillMaxSize().background(c.bg).clickable(remember { MutableInteractionSource() }, null) {}.systemBarsPadding().imePadding().padding(space(5)), contentAlignment = Alignment.Center) {
        Column(Modifier.widthIn(max = 480.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(space(4))) {
            Txt(if (restoring) tr("Restore with 24 words") else tr("We couldn’t reach your backup"), c.text, 22.sp, weight = FontWeight.W700)
            if (restoring) {
                WordsEntry(shell, entry) { entry = it }
                GrytButton(tr("Restore"), modifier = Modifier.fillMaxWidth()) { shell.restore(entry) }
                GrytButton(tr("Back"), Tone.Ghost, Modifier.fillMaxWidth()) { restoring = false; shell.restoreError = null }
            } else {
                shell.restoreError?.let { Txt(it, c.dangerText, 14.sp) }
                GrytButton(tr("Try again"), modifier = Modifier.fillMaxWidth()) { shell.retryBackup() }
                GrytButton(tr("Restore with 24 words"), Tone.Neutral, Modifier.fillMaxWidth()) { restoring = true; shell.restoreError = null }
                GrytButton(tr("Start as someone new"), Tone.Ghost, Modifier.fillMaxWidth()) {
                    shell.sheet = Sheet(
                        tr("Start as someone new?"),
                        tr("Your servers and DMs will see a new person. You can only get back to who you were with your 24 words or your backup."),
                        listOf(SheetOption(tr("Start as someone new"), destructive = true) { shell.startNew() }),
                    )
                }
            }
        }
    }
}

@Composable
fun DevicesScreen(shell: Shell) {
    val c = colors
    Page(shell, tr("Your devices")) {
        Line(tr("Each app or browser you use for encrypted DMs is a device. Every server has its own list."))
        if (shell.servers.isEmpty()) Line(tr("No servers yet. Join one and it will show up here."))
        shell.servers.forEach { server ->
            val conn = shell.connections[server.host] ?: return@forEach
            LaunchedEffect(conn.mlsReady) { if (conn.mlsReady) conn.listDevices() }
            YouGroup(server.name) {
                val note: String? = when {
                    !conn.online -> tr("Connect to this server to see your devices there.")
                    !conn.mlsReady -> conn.mlsLine ?: tr("This server doesn't have encrypted DMs.")
                    conn.ownDevicesError != null -> conn.ownDevicesError
                    conn.ownDevices == null -> tr("Loading…")
                    else -> null
                }
                if (note != null) Txt(note, c.muted, 14.sp, Modifier.padding(space(4)))
                if (conn.online && conn.needsLink && !conn.mlsReady) GrytButton(tr("Link this device"), Tone.Neutral, Modifier.padding(start = space(4), bottom = space(4)), ButtonSize.Small) { shell.youPage = YouPage.LinkThis }
                conn.ownDevices.orEmpty().sortedBy { !it.thisDevice }.takeIf { note == null }?.forEach { d ->
                    Row(Modifier.fillMaxWidth().padding(horizontal = space(4), vertical = space(3)), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Txt(d.name ?: tr("Another device"), c.text, 16.sp, weight = FontWeight.W500)
                            if (d.thisDevice) Txt(tr("This device"), c.accentText, 13.sp)
                        }
                        if (!d.thisDevice) GrytButton(tr("Remove"), Tone.Ghost, size = ButtonSize.Small) {
                            shell.sheet = Sheet(
                                tr("Remove this device?"),
                                trf("{device} won't get new encrypted DMs on {server} anymore. The next time it connects, it deletes the encrypted DMs it has from there. To use it again, approve it like a new device.", "device" to (d.name?.let { "“$it”" } ?: tr("That device")), "server" to server.name),
                                listOf(SheetOption(tr("Remove"), destructive = true) { conn.removeDevice(d.id) }),
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun LinkScreen(shell: Shell, role: LinkRole) {
    val c = colors
    var code by remember { mutableStateOf("") }
    val shown = shell.tab == Tab.You
    LaunchedEffect(shown) {
        if (shown && role == LinkRole.NewDevice && shell.linkRole != LinkRole.NewDevice) shell.linkThisDevice()
        if (!shown) {
            shell.stopScan()
            shell.leaveLink()
        }
    }
    DisposableEffect(Unit) {
        onDispose {
            shell.stopScan()
            shell.leaveLink()
        }
    }
    val state = shell.link.takeIf { shell.linkRole == role }
    // A phone that locks itself drops the connection halfway.
    val view = androidx.compose.ui.platform.LocalView.current
    val awake = shell.linking && shell.linkSteps.isNotEmpty()
    DisposableEffect(awake) {
        view.keepScreenOn = awake
        onDispose { view.keepScreenOn = false }
    }
    val device = state?.device ?: tr("The other device")
    Page(shell, if (role == LinkRole.NewDevice) tr("Link this device") else tr("Link a device")) {
        when (role to state?.phase) {
            LinkRole.Approver to null -> {
                if (shell.scanning == "link") ScanBox(shell, tr("Point the camera at the code on the new device."))
                else GrytButton(tr("Scan the code"), modifier = Modifier.fillMaxWidth()) { shell.startScan("link") }
                Line(tr("Or type the code the new device shows. It's on the new device under Link this device."))
                val field = RoundedCornerShape(Radius.md)
                BasicTextField(
                    code,
                    { code = it },
                    Modifier.fillMaxWidth().clip(field).background(c.surface).border(1.dp, c.border, field).semantics { contentDescription = tr("Code") }.padding(space(3)),
                    textStyle = TextStyle(color = c.text, fontSize = 22.sp, fontWeight = FontWeight.W700, fontFamily = Atkinson),
                    singleLine = true,
                    cursorBrush = SolidColor(c.accent),
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Characters, autoCorrectEnabled = false, imeAction = ImeAction.Go),
                    keyboardActions = KeyboardActions(onGo = { shell.approveDevice(code) }),
                )
                GrytButton(tr("Link"), modifier = Modifier.fillMaxWidth()) { shell.approveDevice(code) }
            }
            LinkRole.NewDevice to null, LinkRole.NewDevice to "opening" -> Line(tr("Asking for a code…"))
            LinkRole.NewDevice to "warn" -> {
                Line(state?.text.orEmpty())
                GrytButton(tr("Link anyway"), modifier = Modifier.fillMaxWidth()) { shell.linkThisDevice(anyway = true) }
                GrytButton(tr("Cancel"), Tone.Neutral, Modifier.fillMaxWidth()) { shell.youPage = null }
            }
            LinkRole.NewDevice to "showing" -> {
                shell.linkQr?.let {
                    Image(it, tr("Linking code as a QR code"), Modifier.size(220.dp).align(Alignment.CenterHorizontally), filterQuality = FilterQuality.None)
                }
                Txt(state?.code.orEmpty(), c.text, 32.sp, Modifier.fillMaxWidth().semantics { contentDescription = trf("Linking code {code}", "code" to state?.code.orEmpty()) }, weight = FontWeight.W800, align = TextAlign.Center, letterSpacing = 4.sp)
                Line(tr("On a device that already has your Gryt, open You, then Link a device, and type this code."))
            }
            role to "comparing", role to "confirming" -> {
                Line(if (role == LinkRole.Approver) trf("{device} wants to link. Check it shows these four, in this order.", "device" to device) else tr("Check your other device shows these four, in this order. If it does, tap They match here and approve it there."))
                if (role == LinkRole.Approver) state?.near?.let { Line(it) }
                Row(Modifier.fillMaxWidth().padding(vertical = space(3))) {
                    state?.emoji.orEmpty().forEach { (glyph, name) ->
                        Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                            Txt(glyph, c.text, 44.sp)
                            Txt(name, c.muted, 13.sp)
                        }
                    }
                }
                if (role == LinkRole.Approver) {
                    GrytButton(tr("They match"), modifier = Modifier.fillMaxWidth()) { shell.answerMatch(true) }
                    GrytButton(tr("They don't match"), Tone.Neutral, Modifier.fillMaxWidth()) { shell.answerMatch(false) }
                } else {
                    if (shell.linkMatched) Line(tr("Waiting for your other device…")) else GrytButton(tr("They match"), modifier = Modifier.fillMaxWidth()) { shell.linkMatch() }
                    GrytButton(tr("They don't match"), Tone.Neutral, Modifier.fillMaxWidth()) { shell.mismatch() }
                }
            }
            LinkRole.Approver to "claiming", LinkRole.Approver to "waiting" -> Line(tr("Waiting for the new device…"))
            role to "signing_in", LinkRole.Approver to "browser", LinkRole.Approver to "waiting_ready", LinkRole.Approver to "adding", LinkRole.Approver to "sending",
            LinkRole.NewDevice to "joining", LinkRole.NewDevice to "linked", role to "done" -> {
                val done = state?.phase == "done"
                Txt(if (role == LinkRole.Approver) (if (done) trf("{device} is linked", "device" to device) else trf("Linking {device}", "device" to device)) else if (done) tr("This phone is linked") else tr("Linking this phone"), c.text, 24.sp, weight = FontWeight.W700)
                if (!done) LinkWarning()
                if (state?.phase == "browser") Line(tr("Your sign-in server can’t approve this from inside Gryt, so it opened in your browser. Choose Yes there, then come back here."))
                LinkSteps(shell.linkSteps)
                if (done) GrytButton(tr("Done"), modifier = Modifier.fillMaxWidth()) { shell.youPage = null }
            }
            role to "ended" -> {
                Line(state?.text ?: tr("Linking stopped before it finished."))
                GrytButton(tr("Try again"), modifier = Modifier.fillMaxWidth()) { if (role == LinkRole.NewDevice) shell.linkThisDevice(anyway = true) else shell.cancelPairing() }
            }
            else -> Line(tr("Linking…"))
        }
    }
}

@Composable
private fun LinkWarning() {
    val c = colors
    Row(Modifier.fillMaxWidth().background(c.warning8.copy(alpha = 0.14f), RoundedCornerShape(Radius.lg)).padding(14.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        IconView(Icon.WarningFill, 24.dp, c.warning8)
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(tr("Don’t close Gryt"), c.text, 17.sp, weight = FontWeight.W700)
            Txt(tr("Keep it open on both devices until every step is done."), c.text, 15.sp, lineHeight = 21.sp)
        }
    }
}

@Composable
private fun LinkSteps(steps: List<LinkStep>) {
    val c = colors
    Column(Modifier.fillMaxWidth().background(c.surface, RoundedCornerShape(Radius.lg)).padding(horizontal = 14.dp, vertical = 5.dp)) {
        for (step in steps) Row(Modifier.fillMaxWidth().padding(vertical = 11.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Box(Modifier.size(24.dp).semantics { contentDescription = when (step.state) { "done" -> tr("Done"); "now" -> tr("In progress"); else -> tr("Coming up") } }, contentAlignment = Alignment.Center) {
                when (step.state) {
                    "done" -> IconView(Icon.CheckCircleFill, 24.dp, c.success)
                    "now" -> Spinner(c.text)
                    else -> Box(Modifier.size(20.dp).border(2.dp, c.border, CircleShape))
                }
            }
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(Modifier.fillMaxWidth().heightIn(min = 24.dp), verticalAlignment = Alignment.CenterVertically) {
                    Txt(step.title, if (step.state == "next") c.muted else c.text, 16.sp, Modifier.weight(1f), weight = if (step.state == "now") FontWeight.W700 else FontWeight.W500)
                    step.detail?.let { Txt(it, c.muted, 14.sp, oneLine = true) }
                }
                step.share?.let { share ->
                    val grown by animateFloatAsState(share, label = "step")
                    Box(Modifier.fillMaxWidth().height(6.dp).background(c.surfaceHover, CircleShape)) { Box(Modifier.fillMaxWidth(grown.coerceIn(0.02f, 1f)).height(6.dp).background(c.accent, CircleShape)) }
                }
            }
        }
    }
}
