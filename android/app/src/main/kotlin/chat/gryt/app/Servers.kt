package chat.gryt.app

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import chat.gryt.core.DeviceStorage
import chat.gryt.core.GrytSession
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject

data class JoinedServer(val host: String, val name: String, val secure: Boolean)

data class Channel(val id: String, val name: String, val kind: String)

data class Member(val id: String, val name: String, val presence: String)

sealed interface ConnectionStatus {
    data object Connecting : ConnectionStatus
    data object Ready : ConnectionStatus
    data class Error(val code: String?, val message: String) : ConnectionStatus
}

private const val UNREACHABLE = "It might be down, or this network can’t see it. Gryt keeps trying in the background."

class ServerConnection(val server: JoinedServer, private val scope: CoroutineScope, private val dev: DevSettings, private val storage: DeviceStorage) {
    var status by mutableStateOf<ConnectionStatus>(ConnectionStatus.Connecting)
    var online by mutableStateOf(false)
    var channels by mutableStateOf(emptyList<Channel>())
    var members by mutableStateOf(emptyList<Member>())
    var me by mutableStateOf<String?>(null)
    var unread by mutableStateOf(emptyMap<String, Int>())
    var mentions by mutableStateOf(emptyMap<String, Int>())
    var onName: (String) -> Unit = {}
    private var session: GrytSession? = null
    private var listener: Job? = null

    fun start() {
        val session = GrytSession(storage = storage)
        this.session = session
        listener = scope.launch { session.events.collect(::apply) }
        val connect = JSONObject(mapOf("type" to "connect", "host" to server.host, "secure" to server.secure))
        dev.nickname?.let { connect.put("nickname", it) }
        dev.seed?.let { connect.put("secret", it) }
        session.send(connect)
    }

    fun reconnect() {
        stop()
        status = ConnectionStatus.Connecting
        start()
    }

    fun stop() {
        listener?.cancel()
        session?.close()
        session = null
        online = false
    }

    private fun apply(event: JSONObject) {
        when (event.optString("type")) {
            "connecting" -> if (status != ConnectionStatus.Ready) status = ConnectionStatus.Connecting
            "ready" -> {
                status = ConnectionStatus.Ready
                online = true
                me = event.text("me")
                onName(event.optString("server"))
                session?.send(JSONObject(mapOf("type" to "unread")))
            }
            "unread" -> {
                unread = event.optJSONObject("unread").counts()
                mentions = event.optJSONObject("mentions").counts()
            }
            "channels" -> channels = event.getJSONArray("channels").objects().map { Channel(it.getString("id"), it.getString("name"), it.getString("kind")) }
            "members" -> members = event.getJSONArray("members").objects().map { Member(it.getString("id"), it.getString("name"), it.optString("presence")) }
            "dropped" -> {
                online = false
                if (status != ConnectionStatus.Ready || event.optBoolean("gave_up")) status = ConnectionStatus.Error(null, UNREACHABLE)
            }
            "refused" -> status = ConnectionStatus.Error(event.optString("error").ifEmpty { "refused" }, event.optString("message"))
            "identity_refused" -> status = ConnectionStatus.Error("identity_tier_refused", event.optString("message"))
            "error" -> status = ConnectionStatus.Error(null, event.optString("message"))
        }
    }
}

private fun JSONArray.objects() = (0 until length()).map(::getJSONObject)

fun JSONObject.text(key: String): String? = if (isNull(key)) null else optString(key).ifEmpty { null }

private fun JSONObject?.counts(): Map<String, Int> = this?.keys()?.asSequence()?.associateWith { optInt(it) }.orEmpty()

enum class Tab { Server, Messages, Search, You }

data class Toast(val title: String, val detail: String? = null, val id: Long = System.nanoTime())

class SheetOption(val label: String, val destructive: Boolean = false, val run: () -> Unit)

class Sheet(val title: String, val message: String?, val options: List<SheetOption>)

class DevSettings(val seed: String?, val nickname: String?, val open: String?)

class Shell(private val context: Context, intent: Intent, private val scope: CoroutineScope) {
    private val prefs = context.getSharedPreferences("gryt", Context.MODE_PRIVATE)
    private val storage = DeviceStorage(context)
    private val dev = DevSettings(
        intent.getStringExtra("GRYT_DEV_SEED"),
        intent.dev("GRYT_DEV_NICKNAME"),
        intent.getStringExtra("devOpen"),
    )
    val servers = mutableStateListOf<JoinedServer>()
    var activeHost by mutableStateOf<String?>(null)
        private set
    var welcomeSeen by mutableStateOf(prefs.getBoolean("gryt.welcome", false))
        private set
    var tab by mutableStateOf(Tab.Server)
    var switcherOpen by mutableStateOf(false)
    var addServerOpen by mutableStateOf(false)
    var membersOpen by mutableStateOf(false)
    var toast by mutableStateOf<Toast?>(null)
    var sheet by mutableStateOf<Sheet?>(null)
    val connections = mutableStateMapOf<String, ServerConnection>()

    init {
        JSONArray(prefs.getString("gryt.servers", "[]")).objects().forEach {
            servers.add(JoinedServer(it.getString("host"), it.getString("name"), it.getBoolean("secure")))
        }
        activeHost = prefs.getString("gryt.activeServer", null)?.takeIf { h -> servers.any { it.host == h } } ?: servers.firstOrNull()?.host
        when (dev.open) {
            "switcher" -> switcherOpen = true
            "add" -> addServerOpen = true
            null -> {}
            else -> tab = Tab.entries.firstOrNull { it.name.equals(dev.open, ignoreCase = true) } ?: Tab.Server
        }
        servers.forEach(::connect)
    }

    val nickname: String? get() = dev.nickname
    val server: JoinedServer? get() = servers.firstOrNull { it.host == activeHost }
    val connection: ServerConnection? get() = activeHost?.let { connections[it] }

    fun show(title: String, detail: String? = null) {
        toast = Toast(title, detail)
    }

    fun completeWelcome() {
        welcomeSeen = true
        prefs.edit().putBoolean("gryt.welcome", true).apply()
    }

    fun add(input: String) {
        var host = input.trim()
        var secure: Boolean? = null
        for ((scheme, isSecure) in listOf("https://" to true, "http://" to false)) {
            if (host.lowercase().startsWith(scheme)) {
                host = host.drop(scheme.length)
                secure = isSecure
            }
        }
        host = host.trimEnd('/')
        if (host.isEmpty()) return show("Type an address first")
        if (servers.none { it.host == host }) {
            val server = JoinedServer(host, host, secure ?: !plainHttp(host))
            servers.add(server)
            connect(server)
        }
        select(host)
        addServerOpen = false
        tab = Tab.Server
    }

    fun select(host: String) {
        activeHost = host
        save()
    }

    fun leave(host: String) {
        connections.remove(host)?.stop()
        servers.removeAll { it.host == host }
        if (activeHost == host) activeHost = servers.firstOrNull()?.host
        save()
    }

    fun copyAddress(host: String) {
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Address", host))
    }

    private fun connect(server: JoinedServer) {
        val connection = ServerConnection(server, scope, dev, storage)
        connection.onName = { name ->
            val i = servers.indexOfFirst { it.host == server.host }
            if (name.isNotEmpty() && i >= 0 && servers[i].name != name) {
                servers[i] = servers[i].copy(name = name)
                save()
            }
        }
        connections[server.host] = connection
        connection.start()
    }

    private fun save() {
        val list = JSONArray(servers.map { JSONObject(mapOf("host" to it.host, "name" to it.name, "secure" to it.secure)) })
        prefs.edit().putString("gryt.servers", list.toString()).putString("gryt.activeServer", activeHost).apply()
    }

    private fun Intent.dev(key: String): String? {
        getStringExtra(key)?.let { prefs.edit().putString(key, it).apply() }
        return prefs.getString(key, null)
    }

    private fun plainHttp(host: String): Boolean {
        val name = host.substringBeforeLast(':').trim('[', ']')
        return name == "localhost" || name.all { it.isDigit() || it == '.' } || ':' in name
    }
}
