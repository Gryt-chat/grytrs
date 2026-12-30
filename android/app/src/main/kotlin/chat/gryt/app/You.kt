package chat.gryt.app

import android.os.Build
import android.content.ClipboardManager
import android.content.ClipData
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.ui.draw.alpha
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.rememberScrollState
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.Image
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.Lang
import chat.gryt.core.Language
import chat.gryt.core.msg
import chat.gryt.core.tr
import chat.gryt.core.trf

enum class YouPage { Card, Owl, Privacy, Identity, Devices, LinkThis, LinkOther, Theme, ThemeEditor, Notifications, MicTest, AuthServer, Feedback, Bug, Accounts }

@Composable
fun YouScreen(shell: Shell) {
    val page = shell.youPage
    val backs = shell.tab == Tab.You && shell.bare
    Box(Modifier.fillMaxSize()) {
        YouHome(shell)
        SlidePage(if (page == YouPage.ThemeEditor) YouPage.Theme else page, { it }, { shell.youPage = null }, backs) { YouPageScreen(shell, it) }
        SlidePage(page.takeIf { it == YouPage.ThemeEditor }, { it }, { shell.youPage = YouPage.Theme }, backs) { YouPageScreen(shell, it) }
    }
}

@Composable
private fun ProfilePage(shell: Shell, value: String) {
    val back = { shell.youPage = null }
    shell.connection?.let { return SettingsFormScreen(shell, it, value, back = back) }
    AdminPageFrame(if (value == "card") tr("Edit my card") else tr("Design your owl"), back) {
        Txt(tr("Join a server first. Your card lives on the servers you’re on."), colors.muted, 15.sp)
    }
}

@Composable
private fun YouPageScreen(shell: Shell, page: YouPage) {
    when (page) {
        YouPage.Card -> ProfilePage(shell, "card")
        YouPage.Owl -> ProfilePage(shell, "owl")
        YouPage.Privacy -> PrivacyScreen(shell)
        YouPage.Identity -> IdentityScreen(shell)
        YouPage.Devices -> DevicesScreen(shell)
        YouPage.LinkThis -> LinkScreen(shell, LinkRole.NewDevice)
        YouPage.LinkOther -> LinkScreen(shell, LinkRole.Approver)
        YouPage.Theme -> ThemeScreen(shell)
        YouPage.ThemeEditor -> ThemeEditorScreen(shell)
        YouPage.Notifications -> NotificationsScreen(shell)
        YouPage.MicTest -> MicTestScreen(shell)
        YouPage.AuthServer -> AuthServerScreen(shell)
        YouPage.Feedback -> FeedbackScreen(shell, "feedback")
        YouPage.Bug -> FeedbackScreen(shell, "bug")
        YouPage.Accounts -> AccountsScreen(shell)
    }
}

@Composable
private fun YouHome(shell: Shell) {
    val c = colors
    val scroll = rememberScrollState()
    LaunchedEffect(shell.touring) { if (shell.touring == TourKind.First) scroll.scrollTo(0) }
    Column(
        Modifier.fillMaxSize().background(c.bg).verticalScroll(scroll)
            .padding(WindowInsets.statusBars.asPaddingValues()).padding(space(4)),
        verticalArrangement = Arrangement.spacedBy(space(5)),
    ) {
        Box(Modifier.tourTarget("profile-card")) { CardHeader(shell) }
        YouGroup(tr("Your card")) {
            YouRow(tr("Edit my card"), tr("Colours, pattern, banner and bio"), Icon.IdentificationCardFill) { shell.youPage = YouPage.Card }
            YouRow(tr("Design your owl"), tr("Its colours, its expression, and what it is wearing"), Icon.EyesFill) { shell.youPage = YouPage.Owl }
        }
        YouGroup(tr("Account & security")) {
            Box(Modifier.tourTarget("account-row")) {
                YouRow(tr("Gryt account"), shell.account?.let { it.email ?: tr("Signed in") } ?: tr("Not signed in"), Icon.UserCircleFill) {
                    if (shell.account == null) shell.signIn()
                    else shell.sheet = Sheet(tr("Sign out of your Gryt account?"), tr("Servers that need an account will stop letting you in on this phone."), listOf(SheetOption(tr("Sign out"), destructive = true) { shell.signOut() }))
                }
            }
            YouRow(tr("Switch account"), icon = Icon.UsersThreeFill) { shell.youPage = YouPage.Accounts }
            YouRow(tr("Your identity"), icon = Icon.FingerprintFill) { shell.youPage = YouPage.Identity }
            YouRow(tr("Your devices"), icon = Icon.DevicesFill) { shell.youPage = YouPage.Devices }
            YouRow(tr("Link a device"), icon = Icon.QrCodeFill) { shell.youPage = YouPage.LinkOther }
            YouRow(tr("Link this device"), icon = Icon.QrCodeFill) { shell.youPage = YouPage.LinkThis }
        }
        YouGroup(tr("Privacy")) {
            YouRow(tr("Who can reach me"), ContactChoice.label(ContactChoice.Messages, shell.contact.messages), Icon.ShieldCheckFill) { shell.youPage = YouPage.Privacy }
            Spacer(Modifier.fillMaxWidth().height(1.dp).background(colors.border))
            LinkPicturesRow(shell)
        }
        YouGroup(tr("Messages")) {
            for ((value, label, hint) in MESSAGE_LAYOUTS) ChoiceRow(tr(label), tr(hint), shell.messageLayout == value, { MessageStylePreview(value, shell.ownSide) }) { shell.pickMessageLayout(value) }
        }
        YouGroup(tr("Your messages")) {
            for ((value, label, hint) in OWN_SIDES) ChoiceRow(tr(label), tr(hint), shell.ownSide == value, { MessageStylePreview(shell.messageLayout, value) }) { shell.pickOwnSide(value) }
        }
        YouGroup(tr("Notifications")) {
            YouRow(tr("Notifications"), icon = Icon.BellSimpleFill) { shell.youPage = YouPage.Notifications }
            SwitchRow(tr("Play sounds"), tr("A message arriving, and somebody joining or leaving a call. Silent when the phone is."), shell.playSounds) { shell.pickPlaySounds(it) }
        }
        YouGroup(tr("Voice & video")) {
            SwitchRow(tr("Push to talk"), tr("In a call, the mute button becomes one you hold down to talk. Let go and nobody hears you."), shell.pushToTalk) { shell.pickPushToTalk(it) }
            YouRow(tr("Microphone test"), tr("Check the phone hears you, without joining a call"), Icon.MicrophoneFill) { shell.youPage = YouPage.MicTest }
        }
        YouGroup(tr("Appearance")) {
            for ((value, label, hint) in APPEARANCES) ChoiceRow(tr(label), tr(hint), shell.appearance == value) { shell.pickAppearance(value) }
        }
        if (shell.languageOffers.isNotEmpty()) YouGroup(tr("Language")) {
            val coming = shell.languageOffers.firstOrNull { it.code == shell.language && it.state != "here" && it.state != "wanted" }
            val here = Lang.languages.filter { it.code != coming?.code }
            for ((code, name) in listOf(Language("system", tr("System"))) + here) ChoiceRow(name, null, shell.language == code) { shell.pickLanguage(code) }
            coming?.let {
                val hint = if (it.state == "getting") tr("Downloading…") else if (it.state == "failed") tr("Couldn't download it. Check your connection and try again.") else null
                ChoiceRow(it.name, hint, true) { shell.pickLanguage(it.code) }
            }
            Box(Modifier.fillMaxWidth().height(1.dp).background(colors.border))
            YouRow(tr("Add a language…"), icon = Icon.PlusBold) { shell.addingLanguage = true }
        }
        if (GrytEmoji.supported) YouGroup(tr("Emoji style")) {
            ChoiceRow("Gryt", tr("The same on every computer and phone."), GrytEmoji.on, { EmojiChoicePreview(true) }) { shell.pickEmojiStyle(true) }
            ChoiceRow(tr("System"), tr("The ones that come with your phone."), !GrytEmoji.on, { EmojiChoicePreview(false) }) { shell.pickEmojiStyle(false) }
            Txt(tr(EMOJI_CREDIT), colors.muted, 12.sp, Modifier.padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 12.dp), lineHeight = 16.sp)
        }
        YouGroup(tr("Theme")) {
            YouRow(tr("Theme"), shell.themeName, Icon.PaletteFill) { shell.youPage = YouPage.Theme }
            SwitchRow(tr("Show conversation themes"), tr("Turn it off to see every conversation in your own colours."), shell.showDmThemes) { shell.pickShowDmThemes(it) }
        }
        YouGroup(tr("Advanced")) {
            YouRow(tr("Auth server"), shell.authIssuer.ifEmpty { "Gryt" }, Icon.ShieldCheckFill) { shell.youPage = YouPage.AuthServer }
        }
        YouGroup(tr("Help")) {
            YouRow(tr("Give feedback"), icon = Icon.ChatTeardropDotsFill) { shell.youPage = YouPage.Feedback }
            YouRow(tr("Report a bug"), icon = Icon.BugFill) { shell.youPage = YouPage.Bug }
        }
        YouGroup(tr("About")) {
            YouRow(tr("Show the tour again"), icon = Icon.CompassFill) { shell.showTour() }
            BuildRow()
            LinkRow(Icon.GlobeFill, "Gryt.chat", tr("The site"), "https://gryt.chat")
            LinkRow(Icon.BookOpenFill, tr("Documentation"), "docs.gryt.chat", "https://docs.gryt.chat")
            LinkRow(Icon.FileTextFill, tr("Terms of use"), "gryt.chat/terms", "https://gryt.chat/terms")
            LinkRow(Icon.LockFill, tr("Privacy policy"), "gryt.chat/privacy", "https://gryt.chat/privacy")
        }
        Txt(tr("© 2022–2026 Sivert Gullberg Hansen · PolyForm Noncommercial 1.0.0"), c.muted, 12.sp, Modifier.fillMaxWidth(), align = TextAlign.Center)
        Spacer(Modifier.height(Bar.space()))
    }
}

@Composable
private fun CardHeader(shell: Shell) {
    val c = colors
    val focus = LocalFocusManager.current
    var draft by remember { mutableStateOf(shell.shownName.orEmpty()) }
    var editing by remember { mutableStateOf(false) }
    LaunchedEffect(shell.shownName) { if (!editing) draft = shell.shownName.orEmpty() }
    LaunchedEffect(shell.tab) { if (shell.tab != Tab.You) focus.clearFocus() }
    val shape = RoundedCornerShape(Radius.lg)
    Column(
        Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape).padding(vertical = space(6)),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(space(3)),
    ) {
        val connection = shell.connection
        val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri -> uri?.let(shell::setPicture) }
        if (connection == null) Avatar(96.dp, image = shell.owl)
        else Box(
            Modifier.alpha(if (connection.pictureSaving) 0.6f else 1f)
                .clickable(enabled = connection.online && !connection.pictureSaving, role = Role.Button) { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
                .semantics { contentDescription = tr("Change your picture") },
        ) {
            Avatar(96.dp, image = shell.owl, picture = shell.picture)
            Box(Modifier.align(Alignment.BottomEnd).size(30.dp).clip(CircleShape).background(c.accent).border(2.dp, c.surface, CircleShape), contentAlignment = Alignment.Center) {
                if (connection.pictureSaving) Spinner(c.onAccent, 14.dp)
                else IconView(Icon.PencilSimpleFill, 14.dp, c.onAccent)
            }
        }
        BasicTextField(
            draft,
            { draft = it },
            Modifier.fillMaxWidth().padding(horizontal = space(4)).semantics { contentDescription = tr("Nickname") }
                .onPreviewKeyEvent { if (it.key == Key.Enter) focus.clearFocus(); it.key == Key.Enter }
                .onFocusChanged {
                    if (editing && !it.isFocused) shell.rename(draft)
                    editing = it.isFocused
                },
            textStyle = TextStyle(color = c.text, fontSize = 22.sp, fontWeight = FontWeight.W700, fontFamily = Atkinson, textAlign = TextAlign.Center),
            singleLine = true,
            cursorBrush = SolidColor(c.accent),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }),
        )
        Txt(connection?.let { trf("on {name}", "name" to shell.serverName(it.server.host)) } ?: tr("On this device"), c.muted, 14.sp)
    }
}

@Composable
fun YouGroup(title: String, content: @Composable ColumnScope.() -> Unit) {
    val c = colors
    val shape = RoundedCornerShape(Radius.lg)
    Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
        Txt(title.uppercase(), c.muted, 13.sp, Modifier.padding(horizontal = space(1)), weight = FontWeight.W600, letterSpacing = 0.6.sp)
        Column(Modifier.fillMaxWidth().clip(shape).background(c.surface).border(1.dp, c.border, shape), content = content)
    }
}

@Composable
fun YouRow(label: String, detail: String? = null, icon: Icon? = null, onClick: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).padding(horizontal = space(4), vertical = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(space(3)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        icon?.let { IconView(it, 22.dp, c.text) }
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(label, c.text, 16.sp, weight = FontWeight.W500)
            detail?.let { Txt(it, c.muted, 13.sp) }
        }
        IconView(Icon.CaretRightBold, 14.dp, c.muted)
    }
}

@Composable
private fun LinkRow(icon: Icon, label: String, hint: String, url: String) {
    val context = LocalContext.current
    YouRow(label, hint, icon) { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) }
}

private val APPEARANCES = listOf(
    Triple("system", msg("System"), msg("Follows the phone, and changes with it.")),
    Triple("light", msg("Light"), msg("Always light, even when the phone is dark.")),
    Triple("dark", msg("Dark"), msg("Always dark, even when the phone is light.")),
)

@Composable
private fun BuildRow() {
    val c = colors
    val context = LocalContext.current
    var copied by remember { mutableStateOf(false) }
    val details = remember {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        "Gryt ${info.versionName.orEmpty()} (${info.longVersionCode}) · Android ${Build.VERSION.RELEASE}"
    }
    Row(
        Modifier.fillMaxWidth().semantics(mergeDescendants = true) { contentDescription = trf("Copy build details: {details}", "details" to details) }
            .clickable(role = Role.Button) {
                context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(tr("Build"), details))
                copied = true
            }.padding(horizontal = space(4), vertical = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(space(3)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        IconView(if (copied) Icon.CheckBold else Icon.Copy, 22.dp, if (copied) c.success else c.text)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(if (copied) tr("Copied") else tr("Version"), c.text, 16.sp, weight = FontWeight.W500)
            Txt(details, c.muted, 13.sp)
        }
    }
}

@Composable
fun YouHeader(title: String, trailing: (@Composable () -> Unit)? = null, onBack: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().background(c.surface).drawBehind { drawLine(c.border, Offset(0f, size.height), Offset(size.width, size.height), 1.dp.toPx()) }
            .padding(WindowInsets.statusBars.asPaddingValues()).padding(top = space(1), bottom = space(2), start = space(2), end = space(4)),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(space(2)),
    ) {
        Box(
            Modifier.size(40.dp).clip(CircleShape).background(c.surfaceRaised).border(1.dp, c.border, CircleShape)
                .semantics { contentDescription = tr("Back") }.clickable(role = Role.Button, onClick = onBack),
            contentAlignment = Alignment.Center,
        ) { IconView(Icon.CaretLeftBold, 20.dp, c.text) }
        Txt(title, c.text, 18.sp, Modifier.weight(1f).semantics { heading() }, weight = FontWeight.W700)
        trailing?.invoke()
    }
}

enum class ContactChoice(val title: String) {
    Messages(msg("Who can send me messages")),
    Calls(msg("Who can call me"));

    val choices: List<Triple<String, String, String>>
        get() {
            val friends = tr("People you've added on that server. Until you add one, anybody you've written to counts.")
            return if (this == Messages) listOf(
                Triple("everyone", tr("Anyone on the server"), tr("Anybody who shares the server with you.")),
                Triple("friends", tr("Friends"), friends),
                Triple("nobody", tr("Nobody"), tr("Conversations you already have stop taking messages too, and nobody can send you a friend request.")),
            ) else listOf(
                Triple("everyone", tr("Anyone who can message me"), tr("Whoever your message setting lets through.")),
                Triple("friends", tr("Friends"), friends),
                Triple("nobody", tr("Nobody"), tr("Nothing rings.")),
            )
        }

    companion object {
        fun label(kind: ContactChoice, value: String) = kind.choices.firstOrNull { it.first == value }?.second ?: value
    }
}

@Composable
private fun PrivacyScreen(shell: Shell) {
    val c = colors
    Column(Modifier.fillMaxSize().background(c.bg)) {
        YouHeader(tr("Privacy")) { shell.youPage = null }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(5))) {
            ContactChoice.entries.forEach { kind ->
                YouGroup(tr(kind.title)) {
                    val current = if (kind == ContactChoice.Messages) shell.contact.messages else shell.contact.sentCalls
                    kind.choices.forEach { (value, label, hint) ->
                        ChoiceRow(label, hint, current == value) {
                            when {
                                kind == ContactChoice.Messages -> shell.changeContact(shell.contact.copy(messages = value))
                                shell.contact.messages == "nobody" && value != "nobody" ->
                                    shell.show(tr("Nobody can message you, so nobody can call"), tr("A call rings inside a conversation. Let somebody message you first."))
                                else -> shell.changeContact(shell.contact.copy(calls = value))
                            }
                        }
                    }
                }
            }
            Txt(tr("Every server you're on gets these."), c.muted, 13.sp, Modifier.padding(horizontal = space(1)))
            BlockedPeople(shell)
            Spacer(Modifier.height(Bar.space()))
        }
    }
}

@Composable
fun ChoiceRow(label: String, hint: String?, chosen: Boolean, preview: (@Composable () -> Unit)? = null, onClick: () -> Unit) {
    val c = colors
    Row(
        Modifier.fillMaxWidth().semantics { selected = chosen }.clickable(role = Role.RadioButton, onClick = onClick).padding(horizontal = space(4), vertical = space(3)),
        horizontalArrangement = Arrangement.spacedBy(space(3)),
        verticalAlignment = if (preview == null) Alignment.Top else Alignment.CenterVertically,
    ) {
        preview?.invoke()
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Txt(label, c.text, 16.sp, weight = FontWeight.W500)
            hint?.let { Txt(it, c.muted, 13.sp, lineHeight = 18.sp) }
        }
        Box(Modifier.size(22.dp).clip(CircleShape).border(if (chosen) 7.dp else 2.dp, if (chosen) c.accent else c.border, CircleShape))
    }
}

@Composable
private fun EmojiChoicePreview(gryt: Boolean) = Row(Modifier.width(62.dp).clearAndSetSemantics {}, horizontalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterHorizontally)) {
    for (emoji in listOf("😂", "🔥")) {
        val picture = if (gryt) remember { GrytEmoji.image(emoji) } else null
        if (picture != null) Image(picture, null, Modifier.size(28.dp)) else BasicText(emoji, style = TextStyle(fontSize = 22.sp))
    }
}
