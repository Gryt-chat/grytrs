package chat.gryt.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.tr

const val DEFAULT_ISSUER = "https://auth.gryt.chat/realms/gryt"
const val DEFAULT_IDENTITY = "https://id.gryt.chat"
private const val LOCAL_ISSUER = "http://localhost:18080/realms/gryt"
private const val LOCAL_IDENTITY = "http://localhost:18081"

private fun clean(url: String) = url.trim().trimEnd('/')

// Saves when a field loses focus, and only once both halves are set or both empty. A half-set pair fails sign-in with no reason given.
@Composable
fun AuthServerScreen(shell: Shell) {
    val c = colors
    val focus = LocalFocusManager.current
    var issuer by remember { mutableStateOf(shell.authIssuer) }
    var identity by remember { mutableStateOf(shell.authIdentity) }
    var saved by remember { mutableStateOf(false) }
    val halfSet = clean(issuer).isEmpty() != clean(identity).isEmpty()

    fun save(next: String, nextIdentity: String) {
        shell.setAuthServer(next, nextIdentity)
        issuer = next
        identity = nextIdentity
        saved = true
    }

    // True when it has to ask first, so back stays on the screen.
    fun commit(): Boolean {
        val next = clean(issuer)
        val nextIdentity = clean(identity)
        if (next.isEmpty() != nextIdentity.isEmpty() || (next == shell.authIssuer && nextIdentity == shell.authIdentity)) return false
        if (shell.account == null) {
            save(next, nextIdentity)
            return false
        }
        shell.sheet = Sheet(
            tr("Change the auth server?"),
            tr("You will be signed out of your Gryt account. Your servers and your twenty-four words stay exactly as they are."),
            listOf(SheetOption(tr("Change and sign out"), destructive = true) { save(next, nextIdentity) }),
        ) {
            issuer = shell.authIssuer
            identity = shell.authIdentity
        }
        return true
    }

    fun apply(next: String, nextIdentity: String) {
        focus.clearFocus()
        issuer = next
        identity = nextIdentity
        if (next == shell.authIssuer && nextIdentity == shell.authIdentity) shell.show(if (next.isEmpty()) tr("Already using Gryt’s own") else tr("Already using these"))
        else commit()
    }

    fun back() {
        focus.clearFocus()
        if (!commit()) shell.youPage = null
    }

    Column(Modifier.fillMaxSize().background(c.bg)) {
        YouHeader(tr("Auth server")) { back() }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(5))) {
            Txt(
                tr("Where Gryt accounts on this phone come from. Leave both empty to use Gryt’s own. Changes save when you leave a field, and signing out is part of it — a session from one server means nothing to another."),
                c.muted, 15.sp, lineHeight = 21.sp,
            )
            AuthField(tr("Auth server"), tr("A Keycloak realm. This is the URL that appears in a token's issuer."), DEFAULT_ISSUER, issuer, { issuer = it; saved = false }) { commit() }
            AuthField(
                tr("Identity service"),
                tr("Signs the certificate that proves your account to a Gryt server. A separate host from the auth server, so it has to be set too."),
                DEFAULT_IDENTITY, identity, { identity = it; saved = false },
            ) { commit() }
            if (halfSet) Callout(Icon.ShieldWarningFill, c.warning8, tr("Set both, or neither — nothing is saved until you do. A token from one server posted to the other's identity service is refused with an error that does not say why."))
            if (saved) Callout(Icon.CheckCircleFill, c.success, tr("Saved, and signed out. Sign in again from the You tab."))
            Column(verticalArrangement = Arrangement.spacedBy(space(2))) {
                Txt(tr("PRESETS"), c.muted, 13.sp, weight = FontWeight.W600)
                GrytButton(tr("Local development"), Tone.Neutral, Modifier.fillMaxWidth(), ButtonSize.Medium) { apply(LOCAL_ISSUER, LOCAL_IDENTITY) }
                Txt(
                    tr("Keycloak and the identity service that ops/start_dev.sh brings up. localhost is this Mac from a simulator; on a real phone, use the computer's address on your network."),
                    c.muted, 13.sp, lineHeight = 18.sp,
                )
                GrytButton(tr("Use Gryt’s own"), Tone.Neutral, Modifier.fillMaxWidth(), ButtonSize.Medium) { apply("", "") }
            }
            Spacer(Modifier.height(Bar.space()))
        }
    }
}

@Composable
private fun AuthField(label: String, hint: String, placeholder: String, value: String, onChange: (String) -> Unit, onLeave: () -> Unit) {
    val c = colors
    val focus = LocalFocusManager.current
    val shape = RoundedCornerShape(Radius.md)
    var focused by remember { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Txt(label, c.text, 16.sp, weight = FontWeight.W600)
        BasicTextField(
            value,
            onChange,
            Modifier.fillMaxWidth().heightIn(min = 44.dp).onFocusChanged {
                if (focused && !it.isFocused) onLeave()
                focused = it.isFocused
            }.clip(shape).background(c.surfaceRaised).border(1.dp, c.border, shape).semantics { contentDescription = label },
            textStyle = TextStyle(color = c.text, fontSize = 15.sp, fontFamily = Atkinson),
            singleLine = true,
            cursorBrush = SolidColor(c.accent),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { focus.clearFocus() }),
            decorationBox = { inner ->
                Box(Modifier.padding(horizontal = space(3), vertical = 12.dp)) {
                    if (value.isEmpty()) Txt(placeholder, c.muted, 15.sp, oneLine = true)
                    inner()
                }
            },
        )
        Txt(hint, c.muted, 13.sp, lineHeight = 18.sp)
    }
}

@Composable
private fun Callout(icon: Icon, tone: Color, text: String) {
    val c = colors
    val shape = RoundedCornerShape(Radius.md)
    Row(
        Modifier.fillMaxWidth().clip(shape).background(tone.copy(alpha = 0.12f)).border(1.dp, tone.copy(alpha = 0.4f), shape).padding(space(3)),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.Top,
    ) {
        IconView(icon, 18.dp, tone)
        Txt(text, c.text, 14.sp, lineHeight = 20.sp)
    }
}
