package chat.gryt.app

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.util.Log
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import chat.gryt.core.AccountEntry
import chat.gryt.core.AccountList
import chat.gryt.core.DeviceStorage
import chat.gryt.core.GrytSession
import chat.gryt.core.OldApp
import chat.gryt.core.tr
import chat.gryt.core.trf
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.firstOrNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject

private fun prefsName(account: String) = if (account == AccountList.FIRST) "gryt" else "gryt.$account"

// The settings of an account. The first one's are where the app always kept them.
fun accountPrefs(context: Context, account: String) = context.getSharedPreferences(prefsName(account), Context.MODE_PRIVATE)

// They belong to the phone, or say what this person has seen, so a new account starts with them.
private val COPIED = listOf("appearance", "language", "messageLayout", "ownSide", "sounds", "pushToTalk", "theme", "dmThemes", "emojiStyle", "welcome", "onboardingTour", "authIssuer", "authIdentity")

// Which account is in use. Switching starts the app again, so nothing one account had in memory reaches the next.
class Accounts(private val context: Context, private val shell: Shell, private val scope: CoroutineScope) {
    private val folder = AccountList.folder(context)
    var list by mutableStateOf<AccountList?>(null)
        private set
    var switching by mutableStateOf<String?>(null)
        private set
    private var adding: Adding? = null

    private class Adding(val id: String, val storage: DeviceStorage, val session: GrytSession, var job: Job? = null)

    // Once the app has its servers and sessions, since what the account was picked for may use them.
    fun start() {
        val started = runCatching { AccountList.ask(folder, "start") }.onFailure { shell.show(it.message.orEmpty()) }.getOrNull() ?: return
        list = started
        shell.start(started.then)
        tidy(started)
    }

    // Removed accounts, and any the relay still delivers for since the switch was made offline.
    private fun tidy(list: AccountList) {
        scope.launch {
            for (id in list.removing + list.accounts.map { it.id }.filter { it != list.active }) {
                val storage = DeviceStorage(context, id)
                once(storage, JSONObject(mapOf("type" to "push_leave", "relay" to shell.pushRelay)), "push_left")
                if (id !in list.removing) continue
                runCatching {
                    withContext(Dispatchers.IO) {
                        storage.erase()
                        context.deleteSharedPreferences(prefsName(id))
                        if (id == AccountList.FIRST) {
                            OldApp.forget(context)
                            DraftStore.folder(context, id).deleteRecursively()
                            accountPrefs(context, id).edit().putBoolean("gryt.oldAppTaken", true).commit()
                        }
                    }
                    this@Accounts.list = AccountList.ask(folder, "removed", "id" to id)
                }.onFailure { Log.w("gryt", "an account couldn't be removed", it) }
            }
        }
    }

    private suspend fun once(storage: DeviceStorage, command: JSONObject, answer: String) = GrytSession(storage = storage).use { session ->
        session.send(command)
        withTimeoutOrNull(10_000) { session.events.firstOrNull { it.optString("type") == answer } }
    }

    fun note(name: String, mail: String?) {
        runCatching { AccountList.ask(folder, "note", "name" to name, "mail" to mail) }.onSuccess { list = it }
    }

    fun use(entry: AccountEntry, then: String? = null) {
        if (entry.inUse) return shell.start(then)
        change(entry.name) { AccountList.ask(folder, "use", "id" to entry.id, "then" to then) }
    }

    private fun change(to: String, edit: () -> Unit) {
        if (switching != null) return
        if (shell.linkFinishing) return shell.showLinking()
        cancel()
        switching = to
        scope.launch {
            shell.close()
            runCatching(edit).onFailure { Log.w("gryt", "the account couldn't be changed", it) }
            context.getSystemService(android.app.NotificationManager::class.java).cancelAll()
            java.io.File(shell.sealedDir).deleteRecursively()
            context.startActivity(Intent.makeRestartActivityTask(ComponentName(context, MainActivity::class.java)))
            Runtime.getRuntime().exit(0)
        }
    }

    fun remove(entry: AccountEntry) {
        val edit = { AccountList.ask(folder, "remove", "id" to entry.id) }
        val next = list?.accounts?.firstOrNull { !it.inUse }
        if (entry.inUse && next != null) return change(next.name) { edit() }
        runCatching(edit).onSuccess {
            list = it
            tidy(it)
        }.onFailure { shell.show(it.message.orEmpty()) }
    }

    fun signOut(entry: AccountEntry) {
        if (entry.inUse) return shell.signOut()
        scope.launch {
            once(DeviceStorage(context, entry.id), JSONObject(mapOf("type" to "account_sign_out")), "account")
            runCatching { AccountList.ask(folder, "signed_out", "id" to entry.id) }.onSuccess { list = it }
        }
    }

    private fun make(): String {
        val id = AccountList.newId()
        val here = accountPrefs(context, AccountList.inUse(context)).all
        accountPrefs(context, id).edit().apply {
            for (key in COPIED.map { "gryt.$it" }) when (val value = here[key]) {
                is String -> putString(key, value)
                is Boolean -> putBoolean(key, value)
            }
        }.commit()
        DeviceStorage(context, id).copyThemes(DeviceStorage(context))
        return id
    }

    private fun add(id: String, signedOut: Boolean = false, saying: String? = null) = change(tr("your new account")) {
        AccountList.ask(folder, "add", "id" to id, "signed_out" to signedOut)
        AccountList.ask(folder, "use", "id" to id, "then" to saying)
    }

    fun addGuest() {
        runCatching { make() }.onSuccess { add(it) }.onFailure { shell.show(trf("Couldn't make the account: {why}", "why" to it.message.orEmpty())) }
    }

    // The new account signs in on its own storage and is only listed once that worked, so a sign-in you leave adds nothing.
    fun addSignedIn(register: Boolean) {
        cancel()
        runCatching {
            val id = make()
            val storage = DeviceStorage(context, id)
            val session = GrytSession(storage = storage)
            val started = Adding(id, storage, session)
            adding = started
            started.job = scope.launch(Dispatchers.Main) {
                session.events.collect { e ->
                    when (e.optString("type")) {
                        "account_sign_in" -> shell.browse(e.getString("url"))
                        "account" -> added(started, e)
                    }
                }
            }
            session.send(shell.signInCommand(register, adding = folder))
        }.onFailure { shell.show(trf("Couldn't make the account: {why}", "why" to it.message.orEmpty())) }
    }

    // True when the browser came back to a sign-in started here.
    fun signedInAt(callback: JSONObject): Boolean = adding?.session?.send(callback) != null

    private fun added(to: Adding, e: JSONObject) {
        if (adding !== to) return
        val (ok, needsApproval) = e.optBoolean("signed_in") to e.optBoolean("needs_approval")
        if (ok || needsApproval) {
            adding = null
            to.job?.cancel()
            to.session.close()
            return add(to.id, signedOut = !ok, saying = e.text("error"))
        }
        cancel()
        e.text("error")?.let { shell.show(it) }
    }

    fun cancel() {
        val left = adding ?: return
        adding = null
        left.job?.cancel()
        scope.launch(Dispatchers.IO) {
            left.session.close()
            runCatching { left.storage.erase() }
            context.deleteSharedPreferences(prefsName(left.id))
        }
    }
}

@Composable
fun Switching(name: String) {
    Column(Modifier.fillMaxSize().background(colors.bg).clickable(remember { MutableInteractionSource() }, null) {}, Arrangement.spacedBy(space(4), Alignment.CenterVertically), Alignment.CenterHorizontally) {
        Spinner(colors.accent, 28.dp)
        Txt(trf("Switching to {name}…", "name" to name), colors.text, 16.sp)
    }
}

@Composable
fun AccountsScreen(shell: Shell) {
    val accounts = shell.accounts
    fun ask(label: String, go: () -> Unit) {
        if (shell.inCall == null) go()
        else shell.sheet = Sheet(tr("Leave the call?"), tr("You leave the call when you switch to another account."), listOf(SheetOption(label, run = go)))
    }
    fun pick(entry: AccountEntry, then: String?) {
        if (entry.inUse) accounts.use(entry, then) else ask(tr("Leave and switch")) { accounts.use(entry, then) }
    }
    fun more(entry: AccountEntry) {
        val sign = if (entry.signedIn) SheetOption(tr("Sign out")) { accounts.signOut(entry) } else SheetOption(tr("Sign in")) { pick(entry, "sign-in") }
        shell.sheet = Sheet(entry.name, null, listOf(sign, SheetOption(tr("Remove from this phone"), destructive = true) {
            shell.sheet = Sheet(trf("Remove {name}?", "name" to entry.name), entry.beforeRemoving, listOf(
                SheetOption(tr("Show the words")) { pick(entry, "words") },
                SheetOption(tr("Remove"), destructive = true) { accounts.remove(entry) },
            ))
        }))
    }
    Column(Modifier.fillMaxSize().background(colors.bg)) {
        YouHeader(tr("Switch account")) { shell.youPage = null }
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(space(4)), verticalArrangement = Arrangement.spacedBy(space(4))) {
            YouGroup(tr("On this phone")) {
                accounts.list?.accounts?.forEach { entry -> AccountRow(shell, entry, { pick(entry, if (entry.signedOut) "sign-in" else null) }, { more(entry) }) }
            }
            GrytButton(tr("Add account"), Tone.Neutral, Modifier.fillMaxWidth(), ButtonSize.Medium, { IconView(Icon.PlusBold, 17.dp, colors.text) }) {
                ask(tr("Continue")) {
                    shell.sheet = Sheet(tr("Add account"), null, listOf(
                        SheetOption(tr("Sign in")) { accounts.addSignedIn(false) },
                        SheetOption(tr("Create account")) { accounts.addSignedIn(true) },
                        SheetOption(tr("Use without an account")) { accounts.addGuest() },
                    ))
                }
            }
            Spacer(Modifier.height(Bar.space()))
        }
    }
}

@Composable
private fun AccountRow(shell: Shell, entry: AccountEntry, pick: () -> Unit, more: () -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val face = remember(entry.id) { if (entry.inUse) null else DeviceStorage(context, entry.id).face?.let { BitmapFactory.decodeByteArray(it, 0, it.size) }?.asImageBitmap() }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier.weight(1f).clickable(role = Role.Button, onClick = pick).semantics(mergeDescendants = true) { contentDescription = if (entry.inUse) trf("{name}, in use", "name" to entry.name) else entry.name }
                .padding(start = space(4), top = space(3), bottom = space(3)),
            horizontalArrangement = Arrangement.spacedBy(space(3)),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (entry.inUse) Avatar(40.dp, image = shell.owl, picture = shell.picture) else Avatar(40.dp, image = shell.owl(entry.name), picture = face)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Txt(entry.name, colors.text, 16.sp, weight = FontWeight.W500, oneLine = true)
                Txt(tr(entry.line), colors.muted, 13.sp, oneLine = true)
            }
            if (entry.inUse) IconView(Icon.CheckBold, 18.dp, colors.accent)
        }
        Box(Modifier.size(48.dp).clickable(role = Role.Button, onClick = more).semantics { contentDescription = trf("More for {name}", "name" to entry.name) }, contentAlignment = Alignment.Center) {
            IconView(Icon.DotsThreeVerticalBold, 20.dp, colors.muted)
        }
    }
}
