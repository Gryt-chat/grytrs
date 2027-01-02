package chat.gryt.app

import android.app.NotificationManager
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import android.content.pm.ApplicationInfo
import android.content.res.Resources
import android.graphics.BitmapFactory
import android.net.ConnectivityManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.PersistableBundle
import android.util.Base64
import android.util.Log
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.core.graphics.scale
import chat.gryt.core.AccountList
import chat.gryt.core.DeviceStorage
import chat.gryt.core.GrytSession
import chat.gryt.core.Lang
import chat.gryt.core.LanguageOffer
import chat.gryt.core.OldApp
import chat.gryt.core.languageOffers
import chat.gryt.core.trf
import com.google.firebase.messaging.FirebaseMessaging
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.compose.ui.graphics.Color
import chat.gryt.core.msg
import chat.gryt.core.tr
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.lang.ref.WeakReference

data class GrytAccount(val email: String?)

data class JoinedServer(val host: String, val name: String, val secure: Boolean?, val look: ServerLook? = null)

data class ServerLook(val banner: String?, val video: String?, val colour: String?, val ink: String?) {
    constructor(e: JSONObject) : this(e.text("banner"), e.text("video"), e.text("colour"), e.text("ink"))

    fun json() = JSONObject(mapOf("banner" to banner, "video" to video, "colour" to colour, "ink" to ink))
}

data class NotifyPrefs(
    val global: String, val servers: Map<String, String>, val dmText: Boolean,
    val messageSound: String, val ringtone: String, val messageSounds: List<Pair<String, String>>, val ringtones: List<Pair<String, String>>,
    val conversations: Map<Pair<String, String>, String> = emptyMap(),
) {
    fun level(host: String, id: String) = conversations[host to id] ?: "all"
}

data class LanServer(val name: String, val host: String, val port: Int, val addr: String)

data class Channel(val id: String, val name: String, val kind: String, val may: Set<String> = emptySet(), val forum: Boolean = false, val tags: List<ForumTag> = emptyList(), val description: String? = null, val look: ChannelLook = ChannelLook(), val readme: Boolean = false) {
    val textInVoice get() = look.textInVoice
}

data class Member(val id: String, val name: String, val presence: String, val picture: String? = null, val color: String? = null, val colorLight: String? = null, val banner: String? = null, val tag: String? = null, val bannerVideo: String? = null, val voiceChannel: String? = null)

data class ChatMessage(val id: String, val conversation: String, val sender: String, val name: String, val text: String, val sealedNote: String? = null, val links: List<String> = emptyList(), val createdAt: String? = null, val blocks: List<MdBlock>? = null, val files: List<MessageFile> = emptyList(), val replyTo: String? = null, val quote: String = "", val edited: Boolean = false, val sealed: Boolean = false, val draft: String? = null, val importedFrom: String? = null, val sharedBy: String? = null, val sharedName: String = "", val threadId: String? = null, val poll: JSONObject? = null, val reactions: List<ReactionView> = emptyList(), val placeholder: Boolean = false, val bot: Boolean = false, val senderPicture: String? = null, val cards: List<WebhookCard> = emptyList()) {
    // A webhook with no picture shows its first letter, since it's nobody with an owl.
    val initial get() = name.take(1).uppercase().takeIf { bot }
    val cardOnly get() = blocks?.isEmpty() == true
}

data class MessageFile(val id: String, val name: String, val state: String, val size: String, val width: Int, val height: Int, val url: String?, val full: String?, val sealed: Boolean = false, val voice: VoiceNote? = null, val blur: String? = null)

data class Span(val text: String, val style: String?, val href: String? = null, val channel: String? = null, val host: String? = null, val color: String? = null, val colorLight: String? = null, val bold: Boolean = false, val italic: Boolean = false, val strike: Boolean = false, val code: Boolean = false)

data class MdBlock(val kind: String, val runs: List<Span>, val top: Float, val rows: List<List<List<Span>>> = emptyList())

data class Person(val id: String, val nickname: String?, val picture: String? = null)

data class Conversation(val id: String, val kind: String, val title: String, val name: String?, val lastMessageAt: String?, val other: Person?, val members: List<Person>, val themes: Boolean = false, val theme: DmTheme? = null, val preview: String? = null, val limits: DmLimits? = null)

// Set while the other side hasn't let you write freely. No hint before the first message, which has to be text and no longer than max.
data class DmLimits(val hint: String?, val files: String, val max: Int, val tooLong: String)

// For a group the person is somebody in it, under the group's name.
class MessageRequest(val id: String, val person: Person, val group: Boolean, val text: String?)

data class DmTarget(val host: String, val id: String)

sealed interface DmState {
    data object Sending : DmState
    data object Waiting : DmState
    data class Failed(val code: String?) : DmState
}

class DmFiles(val id: String, val command: JSONObject, val paths: List<String>, val done: (String?) -> Unit)

data class DmMode(val mode: String, val reason: String?)

class NoticeAction(val label: String, val action: String)

class DmNotice(val peer: String, val text: String, val actions: List<NoticeAction>)

class DmCodes(val code: String?, val comparedAt: Long?, val note: String?)

class ApproveAsk(val host: String, val id: String, val title: String, val body: String, val approve: String, val notMe: String, val notMeTitle: String, val notMeBody: String)

data class Blocked(val memberId: String, val reason: String)

data class HeldSend(val conversation: String, val id: String, val text: String, val blocked: List<Blocked>)

data class Seat(val user: String, val name: String, val muted: Boolean, val deafened: Boolean, val camera: Boolean = false, val shares: Int = 0)

sealed interface CallPhase {
    data object Asking : CallPhase
    data object Connecting : CallPhase
    data object Connected : CallPhase
    data class Failed(val message: String) : CallPhase
}

data class Ring(val conversationId: String, val fromId: String, val fromName: String, val expiresAt: Long)

data class VoiceCall(
    val channelId: String,
    val name: String,
    val conversation: Boolean = false,
    val phase: CallPhase = CallPhase.Asking,
    val since: Long? = null,
    val muted: Boolean = false,
    val deafened: Boolean = false,
    val speaking: Set<String> = emptySet(),
    val micSpeaking: Boolean = false,
    val camera: Boolean = false,
    val front: Boolean = true,
)

sealed interface ConnectionStatus {
    data object Connecting : ConnectionStatus
    data object Ready : ConnectionStatus
    data class Error(val code: String?, val message: String) : ConnectionStatus
}

const val TERMS_URL = "https://gryt.chat/terms"
const val GUIDELINES_URL = "https://gryt.chat/community-guidelines"
private const val TERMS_VERSION = "2026-09-03"

private val UNREACHABLE = msg("It might be down, or this network can’t see it. Gryt keeps trying in the background.")

class ServerConnection(val server: JoinedServer, private val scope: CoroutineScope, private val dev: DevSettings, private val storage: DeviceStorage) {
    var status by mutableStateOf<ConnectionStatus>(ConnectionStatus.Connecting)
    var online by mutableStateOf(false)
    var channels by mutableStateOf(emptyList<Channel>())
    private var serverMay by mutableStateOf(emptySet<String>())
    var members by mutableStateOf(emptyList<Member>())
    var me by mutableStateOf<String?>(null)
    val mine: Member? get() = member(me)
    private val byId by derivedStateOf { members.associateBy { it.id } }
    fun member(id: String?) = byId[id]
    // The pictures of everybody in your conversations.
    val met by derivedStateOf { buildMap { conversations.forEach { c -> (c.members + listOfNotNull(c.other)).forEach { p -> p.picture?.let { putIfAbsent(p.id, it) } } } } }
    @Composable
    fun nameColor(id: String, dark: Boolean) = shownMember(id)?.let { if (dark) it.color else it.colorLight }?.let(::parseHex)
    var pictureSaving by mutableStateOf(false)
    val linkCards = mutableStateMapOf<String, LinkCard?>()
    var invite: String? = null
    val cards = mutableStateMapOf<String, MemberCardArt>()
    var unread by mutableStateOf(emptyMap<String, Int>())
    var mentions by mutableStateOf(emptyMap<String, Int>())
    val messages = mutableStateMapOf<String, List<ChatMessage>>()
    val pins = mutableStateMapOf<String, List<ChatMessage>>()
    val threads = mutableStateMapOf<String, ThreadSummary>()
    private var shownThread by mutableStateOf<OpenThread?>(null)
    var thread: OpenThread?
        get() = shownThread
        set(value) {
            if (value == null && shownThread != null) ask(JSONObject(mapOf("type" to "thread_close")))
            shownThread = value
        }
    var threadUnread by mutableStateOf(emptyMap<String, Int>())
    var threadUnreadIn by mutableStateOf(emptyMap<String, Int>())
    var threadMentions by mutableStateOf(emptyMap<String, Int>())
    var notifyMenu by mutableStateOf<JSONObject?>(null)
    var searchAnswer by mutableStateOf<JSONObject?>(null)
    var searched = ""
        private set
    val hasOlder = mutableStateMapOf<String, Boolean>()
    val detached = mutableStateMapOf<String, Boolean>()
    val newBelow = mutableStateMapOf<String, Int>()
    var openedAt by mutableStateOf<JSONObject?>(null)
    var scopeView by mutableStateOf<JSONObject?>(null)
    var scopeChannel by mutableStateOf<Channel?>(null)
    var pendingRoot: String? = null
    var forum by mutableStateOf<ForumView?>(null)
    var readme by mutableStateOf<ReadmeView?>(null)
    var readmeEdit by mutableStateOf<ReadmeEdit?>(null)
    var readmePage by mutableStateOf<String?>(null)
    var composingTopic by mutableStateOf(false)
    var polling by mutableStateOf(false)
    var quickReactions by mutableStateOf(listOf<String>())
    var picking by mutableStateOf<ChatMessage?>(null)
    var emojiPick by mutableStateOf<EmojiPick?>(null)
    var customEmojis by mutableStateOf(mapOf<String, String>())
    fun emojiPicture(src: String) = if (src.length > 2 && src.startsWith(":") && src.endsWith(":")) customEmojis[src.substring(1, src.length - 1)] else null
    val suggestions = mutableStateMapOf<String, JSONObject>()
    val wantedSuggestions = mutableSetOf<String>()
    var emojiResults by mutableStateOf<Pair<String, List<EmojiItem>>?>(null)
    var typingLine by mutableStateOf<Pair<String, String>?>(null)
    var threadTypingLine by mutableStateOf<Pair<String, String>?>(null)
    var pollRoles by mutableStateOf<List<PollRole>?>(null)
    var conversations by mutableStateOf(emptyList<Conversation>())
    val dms = mutableStateMapOf<String, List<ChatMessage>>()
    val dmStates = mutableStateMapOf<String, DmState>()
    var chain by mutableStateOf<ReplyChain?>(null)
    var mlsReports by mutableStateOf(false)
    val replying = mutableStateMapOf<String, ChatMessage>()
    val editing = mutableStateMapOf<String, ChatMessage>()
    private val opened = mutableStateMapOf<String, String>()
    private val opening = mutableSetOf<String>()
    val dmModes = mutableStateMapOf<String, DmMode>()
    val dmNotices = mutableStateMapOf<String, DmNotice>()
    val dmCodes = mutableStateMapOf<String, DmCodes>()
    var reachable by mutableStateOf<Set<String>?>(null)
    var mlsReady by mutableStateOf(false)
    var mlsError by mutableStateOf<String?>(null)
    var needsLink by mutableStateOf(false)
    val mlsLine: String? get() = when {
        mlsReady -> null
        needsLink -> tr("This phone doesn't have your message key yet. Link it from a device you already use.")
        else -> mlsError
    }
    var friends by mutableStateOf(emptyList<Person>())
    var blocked by mutableStateOf(emptyList<Person>())
    // What a blocked person writes in a shared chat stays out of sight, as on desktop.
    fun unblocked(list: List<ChatMessage>) = if (blocked.isEmpty()) list else list.filter { m -> blocked.none { it.id == m.sender } }
    var unconfirmed by mutableStateOf(emptyList<Person>())
    var outgoing by mutableStateOf(emptyList<Person>())
    var hideMuted by mutableStateOf(false)
    var incoming by mutableStateOf(emptyList<Person>())
    var messageRequests by mutableStateOf(emptyList<MessageRequest>())
    var held by mutableStateOf<HeldSend?>(null)
    val returned = mutableStateMapOf<String, String>()
    val composers = mutableMapOf<String, ChannelDraft>()
    val privateDrafts = mutableMapOf<String, ChannelDraft>()
    val shared = mutableStateMapOf<String, IncomingShare>()
    var voiceSeats by mutableStateOf(emptyMap<String, List<Seat>>())
    private var callState by mutableStateOf<VoiceCall?>(null)
    var call: VoiceCall?
        get() = callState
        set(value) {
            if (value?.phase != CallPhase.Connected || value.channelId != callState?.channelId || value.since != callState?.since) ScreenService.stop(this)
            callState = value
            if (value?.camera != true) cameraSender = cameraSender?.let { it.stop(); null }
        }
    var cameraSender: CameraSender? = null
        private set
    var pushToTalk = false
        set(value) { field = value; talking = false }
    var talking by mutableStateOf(false)
        private set
    var serverMuted by mutableStateOf(false)
    var serverDeafened by mutableStateOf(false)
    var ringing by mutableStateOf<Ring?>(null)
    var calling by mutableStateOf<Ring?>(null)
    val callMembers = mutableStateMapOf<String, List<Seat>>()
    var answerWhenReady: Pair<String, String>? = null
    var onCallEnded: (String, String?) -> Unit = { _, _ -> }
    var onRing: (Ring) -> Unit = {}
    var onRingEnded: (String, String?) -> Unit = { _, _ -> }
    var onCallConnected: (String) -> Unit = {}
    private val echoes = mutableSetOf<String>()
    private var dmWanted: String? = null
    var onName: (String) -> Unit = {}
    var onLook: (ServerLook) -> Unit = {}
    var onToast: (String) -> Unit = {}
    var onThemeWorn: (String?) -> Unit = {}
    var onOpenDm: (String) -> Unit = {}
    var onApproveAsk: (ApproveAsk) -> Unit = {}
    var contact = ContactPrefs()
    var mlsDevice: String? = null
    var ownDevices by mutableStateOf<List<OwnDevice>?>(null)
    var ownDevicesError by mutableStateOf<String?>(null)
    var onMlsReady: () -> Unit = {}
    var onReady: () -> Unit = {}
    var onBackupUnreachable: () -> Unit = {}
    var onChannels: () -> Unit = {}
    var onNotice: (JSONObject) -> Unit = {}
    var onInbox: (Inbox) -> Unit = {}
    // Null until the server says, and a server too old to remember never does.
    var ownerTourSeen by mutableStateOf<Boolean?>(null)
    var dmHits by mutableStateOf("" to emptyList<DmHit>())
    var onSound: (String) -> Unit = {}
    var roleDefinitions by mutableStateOf<JSONObject?>(null)
    var templateDefinitions by mutableStateOf<JSONObject?>(null)
    var canManageRoles by mutableStateOf(false)
        private set
    var sidebar by mutableStateOf(emptyList<SidebarRow>())
        private set
    var kinds by mutableStateOf(emptyList<ChannelKind>())
        private set
    val posters = mutableStateMapOf<String, ChannelPoster>()
    var rights by mutableStateOf(emptyList<SettingsTab>())
    var owner by mutableStateOf(false)
    var canViewStorage by mutableStateOf(false)
        private set
    var cloudUsage by mutableStateOf<JSONObject?>(null)
    var storageSummary by mutableStateOf<JSONObject?>(null)
    var overview by mutableStateOf<ServerOverview?>(null)
    var settingsForms by mutableStateOf(emptyList<JSONObject>())
    // The channel and page with the rules to agree to before writing anywhere.
    var agreeFirst by mutableStateOf<Pair<String, String>?>(null)
    val settingsPages = mutableStateMapOf<String, JSONObject>()
    // The page whose own button did its job, so it closes.
    var settingsDone by mutableStateOf<String?>(null)
    // A sheet the core wants opened, now that it has something in it.
    var settingsNext by mutableStateOf<String?>(null)
    var inviteList by mutableStateOf<InviteList?>(null)
    var refusals by mutableStateOf(0)
    var bans by mutableStateOf<BanList?>(null)
    var memberActions by mutableStateOf<MemberActions?>(null)
    var volumes by mutableStateOf(mapOf<String, Int>())
    var onMemberActions: (String) -> Unit = {}
    private var session: GrytSession? = null
    var joined: String? = null
        private set
    private var listener: Job? = null

    fun start() {
        val session = GrytSession(storage = storage)
        this.session = session
        dmNotices.clear()
        session.onVideo = VideoFeed::frame
        listener = scope.launch { session.events.collect(::apply) }
        val connect = JSONObject(mapOf("type" to "connect", "host" to server.host, "secure" to server.secure))
        invite?.let { connect.put("invite", it) }
        dev.nickname?.let { connect.put("nickname", it) }
        dev.seed?.let { connect.put("secret", it) }
        session.send(connect)
        setContactPrefs(contact)
    }

    fun setContactPrefs(prefs: ContactPrefs) {
        contact = prefs
        session?.send(JSONObject(mapOf("type" to "contact_prefs", "messages" to prefs.messages, "calls" to prefs.sentCalls)))
    }

    fun unregisterPush(relay: String?) {
        session?.send(JSONObject(mapOf("type" to "push_unregister")).apply { relay?.let { put("relay", it) } })
    }

    fun registerPush(token: String, relay: String?) {
        if (status != ConnectionStatus.Ready) return
        session?.send(JSONObject(mapOf("type" to "push_register", "token" to token)).apply { relay?.let { put("relay", it) } })
    }

    fun setBackground(background: Boolean) {
        session?.send(JSONObject(mapOf("type" to "push_presence", "background" to background)))
    }

    fun setNickname(name: String) {
        session?.send(JSONObject(mapOf("type" to "set_nickname", "nickname" to name)))
    }

    fun setPicture(path: String, mime: String) {
        pictureSaving = true
        session?.send(JSONObject(mapOf("type" to "set_picture", "path" to path, "mime" to mime))) ?: run { pictureSaving = false }
    }

    fun pickEmoji(m: ChatMessage) { picking = m; ask(JSONObject(mapOf("type" to "emoji_picker"))) }
    fun sendTyping(conversation: String, thread: String?, on: Boolean) = ask(JSONObject(mapOf("type" to "typing", "conversation_id" to conversation, "thread_id" to thread, "typing" to on)))
    fun emojiSearch(query: String) = ask(JSONObject(mapOf("type" to "emoji_search", "query" to query)))
    fun react(m: ChatMessage, src: String, record: Boolean = false) = ask(JSONObject(mapOf("type" to "react", "conversation_id" to m.conversation, "message_id" to m.id, "src" to src, "record" to record)))
    fun vote(m: ChatMessage, choices: List<Int>) = ask(JSONObject(mapOf("type" to "poll_vote", "conversation_id" to m.conversation, "message_id" to m.id, "choices" to JSONArray(choices))))

    fun ask(command: JSONObject) {
        session?.send(command)
    }

    // For what the core works out before it returns, like drawing a card. The session may close while it does.
    suspend fun askAside(command: JSONObject) = withContext(Dispatchers.Default) { runCatching { ask(command) } }

    fun watch(user: String, track: Int, on: Boolean) = ask(JSONObject(mapOf("type" to "video_watch", "user" to user, "track" to track, "on" to on)))

    fun listDevices() {
        session?.send(JSONObject(mapOf("type" to "dm_devices")))
    }

    fun dmAsk(conversation: String, action: String, peer: String) {
        session?.send(JSONObject(mapOf("type" to "dm_ask", "conversation_id" to conversation, "action" to action, "peer" to peer)))
    }

    fun approveDeny(askId: String) {
        session?.send(JSONObject(mapOf("type" to "approve_deny", "ask_id" to askId)))
    }

    fun removeDevice(id: String) {
        session?.send(JSONObject(mapOf("type" to "dm_device_remove", "device_id" to id)))
    }

    fun open(conversation: String) {
        if (conversation != joined) {
            thread = null
            chain = null
        }
        joined = conversation
        session?.send(JSONObject(mapOf("type" to "join", "conversation_id" to conversation)))
        fetchPins(conversation)
    }

    val waiting get() = unread.values.sum() + mentions.values.sum() + threadUnreadIn.values.sum()

    fun markRead(conversation: String? = null) {
        session?.send(JSONObject(mapOf("type" to "mark_read", "conversation_id" to conversation)))
    }

    fun close(conversation: String) {
        if (joined == conversation) joined = null
        if (chain?.conversation == conversation) chain = null
        session?.send(JSONObject(mapOf("type" to "channel_close", "conversation_id" to conversation)))
    }

    fun fetchPins(conversation: String) {
        session?.send(JSONObject(mapOf("type" to "pins", "conversation_id" to conversation)))
    }

    // TS jumpTo: a loaded message scrolls into view, anything else opens history at it.
    fun jumpTo(conversation: String, id: String, scroll: (String) -> Unit) {
        if (messages[conversation]?.any { it.id == id } == true) return scroll(id)
        ask(JSONObject(mapOf("type" to "history_around", "conversation_id" to conversation, "message_id" to id)))
    }

    fun history(conversation: String, page: String) = ask(JSONObject(mapOf("type" to "history_$page", "conversation_id" to conversation)))

    fun toPresent(conversation: String) {
        newBelow.remove(conversation)
        if (detached[conversation] == true) history(conversation, "present")
    }

    fun pin(conversation: String, message: String, pinned: Boolean) {
        session?.send(JSONObject(mapOf("type" to "pin", "conversation_id" to conversation, "message_id" to message, "pinned" to pinned)))
    }

    fun acknowledged(id: String) = id !in echoes && dmStates[id] == null
    fun openScope(channel: Channel) {
        scopeView = null
        scopeChannel = channel
        val target = if (channel.kind == "folder") "folder_id" else "channel_id"
        ask(JSONObject().put("type", "scope_open").put(target, channel.id))
    }

    fun may(conversation: String, permission: String) = permission in (channels.find { it.id == conversation }?.may ?: serverMay)

    // A 1:1 DM is MLS, with no server copy, so its changes go over MLS like the message did.
    fun edit(conversation: String, message: ChatMessage, text: String) {
        if (conversation in dms) return change(conversation, JSONObject(mapOf("type" to "edit", "id" to message.id, "text" to text, "original" to message.text)))
        session?.send(JSONObject(mapOf("type" to "edit", "conversation_id" to conversation, "message_id" to message.id, "text" to text, "original" to message.text)))
    }

    fun delete(conversation: String, message: String) {
        if (conversation in dms) return change(conversation, JSONObject(mapOf("type" to "delete", "id" to message)))
        session?.send(JSONObject(mapOf("type" to "delete", "conversation_id" to conversation, "message_id" to message)))
    }

    private fun change(conversation: String, content: JSONObject) {
        session?.send(JSONObject(mapOf("type" to "dm_send", "conversation_id" to conversation, "content" to content)))
    }

    private fun applyDmChange(conversation: String, sender: String, event: JSONObject) {
        val content = event.optJSONObject("content") ?: return
        val id = content.optString("id")
        val list = dms[conversation] ?: return
        if (list.none { it.id == id && it.sender == sender }) return
        when (content.optString("type")) {
            "edit" -> dms[conversation] = list.map { if (it.id == id) it.copy(text = content.optString("text"), links = links(event), blocks = blocks(event), quote = event.optString("quote"), edited = true, draft = event.text("draft")) else it }
            "delete" -> {
                dms[conversation] = list.filter { it.id != id }
                forget(id)
            }
        }
    }

    fun report(conversation: String, message: ChatMessage) {
        val copy = if (conversation in dms) mapOf("sender_id" to message.sender, "text" to message.text) else emptyMap()
        session?.send(JSONObject(mapOf("type" to "report_message", "conversation_id" to conversation, "message_id" to message.id) + copy))
    }

    val cardsAsked = mutableSetOf<String>()
    fun preview(url: String, conversation: String, hosts: List<String>, theme: String?, open: Boolean) {
        session?.send(JSONObject(mapOf("type" to "link_preview", "url" to url, "conversation_id" to conversation, "hosts" to JSONArray(hosts), "theme" to theme, "open" to open)))
    }

    // A sealed picture or video opens into the cache the first time it's drawn, and draws from there.
    private val linksWanted = mutableMapOf<String, MutableList<(String?) -> Unit>>()
    fun freshLink(url: String, then: (String?) -> Unit) {
        val first = url !in linksWanted
        linksWanted.getOrPut(url) { mutableListOf() } += then
        if (first) session?.send(JSONObject(mapOf("type" to "file_link", "url" to url)))
    }

    fun opened(files: List<MessageFile>, dir: String): List<MessageFile> = files.map { f ->
        if (!f.sealed || f.state !in listOf("image", "video", "voice")) return@map f
        val path = opened[f.id]
        if (path == null) {
            if (opening.add(f.id)) session?.send(JSONObject(mapOf("type" to "open_file", "id" to f.id, "dir" to dir)))
            return@map f
        }
        "file://$path".let { f.copy(url = it, full = it) }
    }

    fun send(conversation: String, text: String, files: List<JSONObject> = emptyList(), replyTo: String? = null, threadId: String? = null, requestId: String? = null): Boolean {
        if (threadId == null) toPresent(conversation)
        val command = JSONObject(mapOf("type" to "send", "conversation_id" to conversation, "text" to text))
        replyTo?.let { command.put("reply_to", it) }
        threadId?.let { command.put("thread_id", it) }
        if (files.isNotEmpty()) command.put("files", org.json.JSONArray(files))
        requestId?.let { command.put("request_id", it) }
        val active = session ?: return false
        active.send(command)
        return true
    }

    fun openDm(c: Conversation) {
        refreshDm(c.id)
        c.other?.let { session?.send(JSONObject(mapOf("type" to "dm_mode", "conversation_id" to c.id, "peer" to it.id))) }
    }

    val dmOlder = mutableStateMapOf<String, Boolean>()
    val dmParents = mutableStateMapOf<String, List<ChatMessage>>()
    val dmImporters = mutableStateMapOf<String, Set<String>>()
    val dmPictures = mutableStateMapOf<String, List<MessageFile>>()
    private val dmAsking = mutableSetOf<String>()

    // What's shown already stays, and anything newer comes with it.
    fun refreshDm(id: String, through: String? = null, older: Boolean = false) {
        session?.send(JSONObject(mapOf("type" to "dm_history", "conversation_id" to id, "older" to older)).putOpt("from", dms[id]?.firstOrNull()?.id).putOpt("through", through))
    }

    fun olderDm(id: String) { if (dmOlder[id] == true && dmAsking.add(id)) refreshDm(id, older = true) }

    fun askDmPictures(id: String) { session?.send(JSONObject(mapOf("type" to "dm_history", "conversation_id" to id, "pictures" to true))) }

    fun startDm(serverUserId: String) {
        conversations.firstOrNull { it.kind != "group" && it.other?.id == serverUserId }?.let { return onOpenDm(it.id) }
        dmWanted = serverUserId
        session?.send(JSONObject(mapOf("type" to "dm_open", "server_user_id" to serverUserId)))
    }

    fun sendDm(conversation: String, text: String, replyTo: String? = null) {
        val id = java.util.UUID.randomUUID().toString()
        dms[conversation] = dms[conversation].orEmpty() + echo(id, conversation, text, replyTo)
        dmStates[id] = DmState.Sending
        session?.send(JSONObject(mapOf("type" to "dm_send", "conversation_id" to conversation, "id" to id, "text" to text)).putOpt("reply_to", replyTo))
    }

    val dmFiles = mutableStateMapOf<String, DmFiles>()
    var onConnected: (() -> Unit)? = null

    // The composer keeps the files until the message is out, so a failure can be tried again.
    fun sendFiles(conversation: Conversation, text: String, files: List<JSONObject>, replyTo: String?, done: (String?) -> Unit) {
        val id = java.util.UUID.randomUUID().toString()
        val command = JSONObject(mapOf("type" to if (conversation.kind == "group") "group_send" else "dm_send", "conversation_id" to conversation.id, "id" to id, "text" to text, "files" to JSONArray(files))).putOpt("reply_to", replyTo)
        dmFiles[conversation.id] = DmFiles(id, command, files.map { it.getString("path") }, done)
        ask(command)
    }

    private fun dmFilesDone(conversation: String, id: String?, error: String?): Boolean {
        val sent = dmFiles[conversation]?.takeIf { id == null || it.id == id } ?: return false
        dmFiles.remove(conversation)
        if (error == null) sent.paths.forEach { java.io.File(it).delete() }
        sent.done(error)
        return true
    }

    fun discardSend(id: String, conversation: String) {
        dmStates.remove(id)
        dms[conversation]?.let { list -> dms[conversation] = list.filter { it.id != id } }
        messages[conversation]?.let { list -> messages[conversation] = list.filter { it.id != id } }
    }

    // Deleted, so no message box can edit or answer it.
    private fun forget(id: String) {
        editing.values.removeAll { it.id == id }
        replying.values.removeAll { it.id == id }
    }

    fun retrySend(m: ChatMessage) {
        discardSend(m.id, m.conversation)
        if (dms[m.conversation] == null) sendGroup(m.conversation, m.text, m.replyTo) else sendDm(m.conversation, m.text, m.replyTo)
    }

    private fun echo(id: String, conversation: String, text: String, replyTo: String?) =
        ChatMessage(id, conversation, me.orEmpty(), "", text, createdAt = java.time.Instant.now().toString(), replyTo = replyTo, quote = text.split(Regex("\\s+")).filter { it.isNotEmpty() }.joinToString(" "))

    fun sendGroup(conversation: String, text: String, replyTo: String? = null) {
        val id = java.util.UUID.randomUUID().toString()
        messages[conversation] = messages[conversation].orEmpty() + echo(id, conversation, text, replyTo)
        dmStates[id] = DmState.Sending
        echoes += id
        groupSend(conversation, id, text, false)
    }

    fun sendHeld(unencrypted: Boolean) {
        val h = held ?: return
        held = null
        dmFiles[h.conversation]?.takeIf { it.id == h.id }?.let { sent ->
            if (unencrypted) ask(sent.command.put("plaintext_ok", true)) else dmFilesDone(h.conversation, h.id, tr("Not sent."))
            return
        }
        if (unencrypted) return groupSend(h.conversation, h.id, h.text, true)
        messages[h.conversation] = messages[h.conversation].orEmpty().filter { it.id != h.id }
        dmStates.remove(h.id)
        echoes -= h.id
        returned[chain?.key ?: h.conversation] = h.text
    }

    private fun groupSend(conversation: String, id: String, text: String, plaintextOk: Boolean) {
        val replyTo = messages[conversation]?.firstOrNull { it.id == id }?.replyTo
        session?.send(JSONObject(mapOf("type" to "group_send", "conversation_id" to conversation, "id" to id, "text" to text, "plaintext_ok" to plaintextOk)).putOpt("reply_to", replyTo))
    }

    fun friend(action: String, serverUserId: String) {
        session?.send(JSONObject(mapOf("type" to "friend", "action" to action, "server_user_id" to serverUserId)))
    }

    fun confirmFriend(serverUserId: String) {
        session?.send(JSONObject(mapOf("type" to "friend_confirm", "server_user_id" to serverUserId)))
    }

    // Accepting opens the chat once the server hands it over.
    fun answer(request: MessageRequest, accept: Boolean) {
        if (accept) dmWanted = request.id
        session?.send(JSONObject(mapOf("type" to "message_request", "conversation_id" to request.id, "accept" to accept)))
    }

    fun block(serverUserId: String, on: Boolean = true) {
        session?.send(JSONObject(mapOf("type" to if (on) "block" else "unblock", "server_user_id" to serverUserId)))
    }

    fun createGroup(memberIds: List<String>) {
        session?.send(JSONObject(mapOf("type" to "group_create", "member_ids" to JSONArray(memberIds))))
    }

    fun renameGroup(conversation: String, name: String?) {
        session?.send(JSONObject(mapOf("type" to "group_update", "conversation_id" to conversation, "name" to (name ?: JSONObject.NULL))))
    }

    fun addToGroup(conversation: String, serverUserId: String) {
        session?.send(JSONObject(mapOf("type" to "group_add", "conversation_id" to conversation, "server_user_id" to serverUserId)))
    }

    var discord by mutableStateOf(DiscordImport())

    fun discordOpen(path: String) {
        discord = DiscordImport(busy = true)
        session?.send(JSONObject(mapOf("type" to "discord_open", "path" to path)))
    }

    fun discordPlan(dm: DiscordDm) {
        discord = discord.copy(picked = dm, busy = true, error = null)
        session?.send(JSONObject(mapOf("type" to "discord_plan", "channel_id" to dm.channelId)))
    }

    fun discordStart(conversation: String, everything: Boolean, dir: String) {
        discord = discord.copy(started = true, error = null)
        session?.send(JSONObject(mapOf("type" to "discord_start", "conversation_id" to conversation, "everything" to everything, "dir" to dir)))
    }

    fun discordStop() {
        if (discord.started && discord.done == null) session?.send(JSONObject(mapOf("type" to "discord_stop")))
        discord = DiscordImport()
    }

    fun leaveGroup(conversation: String) {
        session?.send(JSONObject(mapOf("type" to "group_leave", "conversation_id" to conversation)))
    }

    fun joinVoice(channelId: String, name: String, conversation: Boolean = false, muted: Boolean = false, deafened: Boolean = false) {
        call = VoiceCall(channelId, name, conversation, muted = muted, deafened = deafened)
        val join = JSONObject(mapOf("type" to "voice_join", "channel_id" to channelId))
        dev.mic?.let { join.put("mic", it) }
        session?.send(join)
        sendMute(muted, deafened)
    }

    fun talk(on: Boolean) {
        if (talking == on) return
        talking = on
        call?.let { sendMute(it.muted, it.deafened) }
    }

    fun leaveVoice() {
        talking = false
        call?.channelId?.takeIf { it == calling?.conversationId }?.let(::cancel)
        call = null
        session?.send(JSONObject(mapOf("type" to "voice_leave")))
    }

    var sharing by mutableStateOf(false)
        internal set

    fun canShareScreen() = call?.let { it.phase == CallPhase.Connected && (it.conversation || may(it.channelId, "share_screen")) } == true

    fun shareScreen(context: Context, consent: android.content.Intent, failed: (String) -> Unit) {
        if (!canShareScreen()) return
        ScreenService.start(context, this, session ?: return, consent, failed)
    }

    fun announceScreen(on: Boolean) {
        session?.send(JSONObject(mapOf("type" to "screen", "on" to on)))
    }

    fun setCamera(context: Context, on: Boolean, front: Boolean = true, failed: (String) -> Unit = {}) {
        val session = session ?: return
        val me = me ?: return
        call = call?.copy(camera = on, front = front) ?: return
        ask(JSONObject(mapOf("type" to "camera", "on" to on)))
        if (!on) return
        cameraSender?.stop()
        cameraSender = CameraSender(context, session, me).also { it.start(front) { problem -> setCamera(context, false); failed(problem) } }
    }

    // How loud somebody is for you, 0 to 200. Nobody given only reads them back, and no percent sets them back to 100.
    fun askCodes(peer: String, name: String? = null, match: String? = null) = ask(JSONObject().put("type", "dm_codes").put("peer", peer).put("name", name).put("match", match))

    fun askVolumes(user: String? = null, percent: Int? = null) = ask(JSONObject().put("type", "user_volumes").put("server_user_id", user).put("percent", percent))

    fun setVoice(muted: Boolean, deafened: Boolean) {
        call = call?.copy(muted = muted, deafened = deafened) ?: return
        sendMute(muted, deafened)
    }

    private fun sendMute(muted: Boolean, deafened: Boolean) {
        session?.send(JSONObject(mapOf("type" to "voice_mute", "muted" to (muted || (pushToTalk && !talking)), "deafened" to deafened)))
    }

    private fun callFailed(message: String) {
        val failed = call ?: return
        session?.send(JSONObject(mapOf("type" to "voice_leave")))
        if (!failed.conversation) return run { call = failed.copy(phase = CallPhase.Failed(message)) }
        if (calling?.conversationId == failed.channelId) cancel(failed.channelId)
        call = null
        onCallEnded(failed.channelId, message)
    }

    fun ring(conversation: String) = callCommand("call_ring", conversation)

    fun decline(conversation: String) {
        if (ringing?.conversationId == conversation) ringing = null
        callCommand("call_decline", conversation)
    }

    fun cancel(conversation: String) {
        if (calling?.conversationId == conversation) calling = null
        callCommand("call_cancel", conversation)
    }

    fun answer(conversation: String, name: String, muted: Boolean, deafened: Boolean) {
        if (ringing?.conversationId == conversation) ringing = null
        if (status != ConnectionStatus.Ready || !online) answerWhenReady = conversation to name else joinVoice(conversation, name, true, muted, deafened)
    }

    fun title(conversation: String, or: String): String = conversations.firstOrNull { it.id == conversation }?.title ?: or

    private fun callCommand(type: String, conversation: String) {
        session?.send(JSONObject(mapOf("type" to type, "conversation_id" to conversation)))
    }

    fun findDms(query: String) {
        if (query.isEmpty()) dmHits = "" to emptyList() else session?.send(JSONObject(mapOf("type" to "dm_find", "query" to query)))
    }

    // Only the newest search is answered, so an answer always belongs to `searched`.
    fun search(query: String, channel: String? = null) {
        searchAnswer = null
        searched = query
        if (query.isNotEmpty()) session?.send(JSONObject(mapOf("type" to "search", "query" to query)).putOpt("conversation_id", channel))
    }

    fun askReachable() {
        session?.send(JSONObject(mapOf("type" to "reachable", "ids" to JSONArray(members.map { it.id }))))
    }

    fun reconnect() {
        stop()
        status = ConnectionStatus.Connecting
        start()
    }

    fun stop() {
        composers.values.forEach { it.interrupt() }
        listener?.cancel()
        session?.close()
        session = null
        online = false
        mlsReady = false
        mlsDevice = null
        mlsError = null
        needsLink = false
        ringing?.let { onRingEnded(it.conversationId, null) }
        ringing = null
        calling = null
        call?.let {
            call = null
            onCallEnded(it.channelId, null)
        }
    }

    private fun lost(gaveUp: Boolean) {
        online = false
        if (gaveUp) callFailed(tr("Lost the connection to the server.")) else if (call?.phase == CallPhase.Connected) call = call?.copy(phase = CallPhase.Connecting)
        if (gaveUp) ringing?.let {
            ringing = null
            onRingEnded(it.conversationId, null)
        }
        if (status != ConnectionStatus.Ready || gaveUp) status = ConnectionStatus.Error(null, tr(UNREACHABLE))
    }

    private fun apply(event: JSONObject) {
        when (event.optString("type")) {
            "event_overflow" -> {
                onToast(tr("Updates fell behind. Reconnecting to refresh messages. Check pending sends."))
                reconnect()
            }
            "connecting" -> if (status != ConnectionStatus.Ready) status = ConnectionStatus.Connecting
            "ready" -> {
                status = ConnectionStatus.Ready
                online = true
                val identity = event.text("me")
                if (me != identity) {
                    composers.values.forEach { it.flush() }
                    composers.clear()
                    privateDrafts.clear()
                    returned.clear()
                    editing.clear()
                    replying.clear()
                }
                me = identity
                onName(event.optString("server"))
                onReady()
                session?.send(JSONObject(mapOf("type" to "unread")))
                session?.send(JSONObject(mapOf("type" to "quick_reactions")))
                session?.send(JSONObject(mapOf("type" to "friends")))
                joined?.let(::open)
                thread?.let { openThread(it.summary) }
                answerWhenReady?.let { (id, name) ->
                    answerWhenReady = null
                    joinVoice(id, name, true)
                }
            }
            "history" -> {
                val page = event.getJSONArray("messages").objects().map(::chatMessage)
                (page.firstOrNull()?.conversation ?: joined)?.let { id ->
                    messages[id] = page
                    hasOlder[id] = event.optBoolean("has_older")
                    if (event.optBoolean("detached")) detached[id] = true else { detached.remove(id); newBelow.remove(id) }
                }
                event.optJSONObject("open_at")?.let { openedAt = it }
            }
            "open_at" -> openedAt = event
            "message" -> {
                val m = chatMessage(event)
                val below = event.optBoolean("below")
                if (below) newBelow[m.conversation] = (newBelow[m.conversation] ?: 0) + 1
                val list = messages[m.conversation].takeIf { m.threadId == null && !below }
                thread?.takeIf { it.summary.threadId == m.threadId }?.let { t ->
                    val at = t.replies.indexOfFirst { it.id == m.id }
                    thread = t.copy(replies = if (at < 0) t.replies + m else t.replies.toMutableList().also { it[at] = m })
                }
                val known = list?.indexOfFirst { it.id == m.id } ?: -1
                if (list != null && known >= 0) messages[m.conversation] = list.toMutableList().also { it[known] = m }
                else if (list != null) {
                    val echo = if (m.sender == me) list.indexOfFirst { it.id in echoes } else -1
                    messages[m.conversation] = if (echo < 0) list + m else list.toMutableList().also { echoes -= it[echo].id; it[echo] = m }
                }
                event.optJSONObject("notice")?.let(onNotice)
            }
            "message_edited" -> {
                val m = chatMessage(event)
                for (map in listOf(messages, pins)) map[m.conversation]?.let { list -> map[m.conversation] = list.map { if (it.id == m.id) m else it } }
                thread?.let { t -> thread = t.copy(root = if (t.root?.id == m.id) m else t.root, replies = t.replies.map { if (it.id == m.id) m else it }) }
            }
            "message_deleted" -> {
                val (conversation, id) = event.getString("conversation_id") to event.getString("message_id")
                for (map in listOf(messages, pins)) map[conversation]?.let { list -> map[conversation] = list.filter { it.id != id } }
                thread?.let { t -> thread = t.copy(root = t.root?.takeIf { it.id != id }, replies = t.replies.filter { it.id != id }) }
                forget(id)
            }
            "message_reported" -> event.text("message")?.let(onToast)
            "mls_reports" -> mlsReports = event.optBoolean("taken")
            "threads" -> threadsChanged(event.optString("kind"), event.optJSONArray("threads")?.objects()?.map(::threadSummary).orEmpty())
            "thread_history" -> thread?.takeIf { it.summary.threadId == event.getJSONObject("thread").getString("thread_id") }?.let { t ->
                val page = event.getJSONArray("messages").objects().map(::chatMessage)
                val more = event.optBoolean("has_more")
                thread = if (event.optBoolean("older")) t.copy(replies = page + t.replies, loading = false, hasOlder = more, error = null)
                else t.copy(root = event.optJSONObject("root")?.let(::chatMessage), replies = page, loading = false, hasOlder = more, error = null)
            }
            "thread_error" -> threadError(event.optString("message"))
            "custom_emojis" -> customEmojis = event.getJSONArray("items").objects().associate { it.getString("name") to it.getString("url") }
            "emoji_picker" -> emojiPick = EmojiPick(emojiItems(event.getJSONArray("custom")), emojiItems(event.getJSONArray("recent")), event.getJSONArray("groups").objects().map { it.getString("label") to emojiItems(it.getJSONArray("items")) })
            "mention_candidates" -> event.text("request_id")?.let { if (it in wantedSuggestions) suggestions[it] = event }
            "emoji_results" -> emojiResults = event.getString("query") to emojiItems(event.getJSONArray("items"))
            "quick_reactions" -> quickReactions = event.getJSONArray("list").let { a -> (0 until a.length()).map(a::getString) }
            "forum" -> {
                if (event.optBoolean("created")) composingTopic = false
                forum = forumView(event)
            }
            "readme" -> readme = readmeView(event)
            "readme_editor", "readme_others", "readme_refused", "readme_saved", "readme_closed", "readme_note", "readme_mark" -> readmeNews(event)
            "pins" -> pins[event.getString("conversation_id")] = event.getJSONArray("messages").objects().map(::chatMessage)
            "sound" -> onSound(event.optString("sound"))
            "link_preview" -> linkCards[event.getString("url")] = linkCard(event.optJSONObject("card"))
            "channel_poster" -> scope.launch(Dispatchers.Main) { posters[event.getString("channel_id")] = withContext(Dispatchers.Default) { channelPoster(event) } }
            "member_card" -> scope.launch(Dispatchers.Main) { cards[event.getString("member_id")] = withContext(Dispatchers.Default) { memberCardArt(event) } }
            "pinned" -> fetchPins(event.getString("conversation_id"))
            "poll" -> {
                val (conversation, id, poll) = Triple(event.getString("conversation_id"), event.getString("message_id"), event.getJSONObject("poll"))
                messages[conversation]?.let { list -> messages[conversation] = list.map { if (it.id == id) it.copy(poll = poll) else it } }
                thread?.let { t -> thread = t.copy(root = t.root?.let { if (it.id == id) it.copy(poll = poll) else it }, replies = t.replies.map { if (it.id == id) it.copy(poll = poll) else it }) }
            }
            "files_sent" -> {
                val conversation = event.getString("conversation_id")
                if (dmFilesDone(conversation, null, event.text("error"))) return
                val id = event.text("request_id") ?: return
                composers.entries.firstOrNull { (key, box) -> box.finish(id, event.text("error"), replying[key]?.id) }?.let { replying.remove(it.key) }
            }
            "theme_worn" -> onThemeWorn(event.text("error"))
            "chat_error" -> event.text("message")?.let(onToast)
            "rights" -> {
                settingsForms = event.optJSONArray("forms")?.objects().orEmpty()
                agreeFirst = event.optJSONObject("agree_first")?.let { it.getString("channel_id") to it.getString("page_id") }
                canManageRoles = event.optBoolean("owner") || "manage_roles" in event.strings("permissions")
                if (!canManageRoles) {
                    roleDefinitions = null
                    templateDefinitions = null
                }
                canViewStorage = event.optBoolean("owner") || "manage_server" in event.strings("permissions")
                if (!canViewStorage) storageSummary = null
                rights = rightsTabs(event).filter { it.value != "hosting" || canViewStorage }
                owner = event.optBoolean("owner")
                if (!owner) cloudUsage = null
            }
            "roles" -> if (canManageRoles) {
                roleDefinitions = event
                settingsPages["roles"] = event.getJSONObject("page")
            }
            "templates" -> if (canManageRoles) templateDefinitions = event
            "definition_error" -> onToast(event.optString("message"))
            "cloud_usage" -> if (owner && server.host == event.optString("host")) cloudUsage = event
            "storage_overview", "storage_error" -> if (canViewStorage) storageSummary = event
            "settings_page" -> {
                val page = event.getJSONObject("page")
                settingsPages[page.getString("value")] = page
                event.text("done")?.let { settingsDone = it }
                event.text("open")?.let { settingsNext = it }
                event.text("toast")?.let(onToast)
            }
            "server_settings" -> {
                overview = serverOverview(event)
                event.optJSONObject("look")?.let { onLook(ServerLook(it)) }
                event.text("name")?.takeIf { it.isNotEmpty() }?.let(onName)
            }
            "invites" -> inviteList = inviteListOf(event)
            "bans" -> bans = banListOf(event)
            "member_actions" -> memberActionsOf(event).let {
                memberActions = it
                onMemberActions(it.id)
            }
            "moderation_done", "report_user" -> event.text("message")?.let(onToast)
            "picture_saved" -> {
                pictureSaving = false
                event.text("error")?.let(onToast)
            }
            "notify_menu" -> notifyMenu = event
            "search" -> searchAnswer = event.optJSONObject("messages")
            "scope" -> scopeView = event
            "unread" -> {
                unread = event.optJSONObject("unread").counts()
                mentions = event.optJSONObject("mentions").counts()
                threadUnread = event.optJSONObject("threads").counts()
                threadUnreadIn = event.optJSONObject("thread_unread").counts()
                threadMentions = event.optJSONObject("thread_mentions").counts()
            }
            "channels" -> {
                val list = event.getJSONArray("channels").objects().map { Channel(it.getString("id"), it.getString("name"), it.getString("kind"), it.strings("may"), it.optBoolean("forum"), it.optJSONArray("tags")?.objects()?.map(::forumTag).orEmpty(), it.optString("description").takeIf { d -> d.isNotBlank() }, channelLook(it), it.optBoolean("readme")) }
                serverMay = event.strings("may")
                kinds = event.optJSONArray("kinds")?.objects()?.map { ChannelKind(it.getString("id"), it.getString("label"), it.getString("hint"), it.getString("glyph")) }.orEmpty()
                pollRoles = if (event.optBoolean("polls")) event.optJSONArray("poll_roles")?.objects()?.map { PollRole(it.getString("id"), it.getString("name"), it.text("color")) }.orEmpty() else null
                val changed = list.map { it.id } != channels.map { it.id }
                channels = list
                if (changed) onChannels()
            }
            "members" -> members = event.getJSONArray("members").objects().map { Member(it.getString("id"), it.getString("name"), it.optString("presence"), it.text("picture"), it.text("color"), it.text("color_light"), it.text("banner"), it.text("tag"), it.text("banner_video"), it.text("voice_channel")) }
            "dropped" -> lost(event.optBoolean("gave_up"))
            "crashed" -> lost(true)
            "refused" -> if (!event.optBoolean("fatal") && status == ConnectionStatus.Ready) {
                dmWanted = null
                refusals++
                val asking = call?.phase.let { it == CallPhase.Asking || it == CallPhase.Connecting }
                if (event.optBoolean("voice") && asking) callFailed(event.optString("message")) else onToast(event.optString("message"))
            } else status = ConnectionStatus.Error(event.optString("error").ifEmpty { "refused" }, event.optString("message"))
            "identity_refused" -> status = ConnectionStatus.Error("identity_tier_refused", event.optString("message"))
            "backup_unreachable" -> onBackupUnreachable()
            "error" -> status = ConnectionStatus.Error(null, event.optString("message"))
            "dms" -> {
                conversations = event.getJSONArray("conversations").objects().map(::conversation)
                dmWanted?.let { wanted ->
                    conversations.firstOrNull { it.id == wanted || it.kind != "group" && it.other?.id == wanted }?.let {
                        dmWanted = null
                        onOpenDm(it.id)
                    }
                }
            }
            "dm_found" -> dmHits = event.optString("query") to event.getJSONArray("hits").objects().map { DmHit(it.getString("conversation_id"), it.getString("message_id"), it.optString("sender_id"), it.optString("text"), it.optString("created_at")) }
            "notices" -> onInbox(inboxOf(event))
            "owner_tour" -> ownerTourSeen = event.optBoolean("seen")
            "dm_pictures" -> dmPictures[event.getString("conversation_id")] = event.getJSONArray("messages").objects().flatMap(::files)
            "dm_history" -> {
                val id = event.getString("conversation_id")
                val row = { it: JSONObject -> ChatMessage(it.getString("id"), id, it.optString("sender_id"), "", it.optString("text"), links = links(it), createdAt = it.text("created_at"), blocks = blocks(it), files = files(it), replyTo = it.text("reply_to"), quote = it.optString("quote"), edited = it.optBoolean("edited"), draft = it.text("draft"), importedFrom = it.text("imported_from"), sharedBy = it.text("shared_by"), reactions = reactions(it)) }
                dmAsking.remove(id)
                dmOlder[id] = event.optBoolean("has_older")
                dmParents[id] = event.getJSONArray("parents").objects().map(row)
                dmImporters[id] = event.getJSONArray("importers").let { a -> List(a.length()) { a.getString(it) } }.toSet()
                val failed = dms[id].orEmpty().filter { dmStates[it.id] is DmState.Failed }
                val pending = event.getJSONArray("pending").objects().map { ChatMessage(it.getString("id"), id, me.orEmpty(), "", it.optString("text"), links = links(it), createdAt = it.text("created_at"), blocks = blocks(it), replyTo = it.text("reply_to"), quote = it.optString("quote")) }
                dms[id] = event.getJSONArray("messages").objects().map(row) + pending
                pending.forEach { dmStates[it.id] = DmState.Waiting }
                val fresh = dms[id].orEmpty().map { it.id }.toSet()
                dms[id] = dms[id].orEmpty() + failed.filter { it.id !in fresh }
            }
            "dm_message" -> {
                val id = event.getString("conversation_id")
                val list = dms[id].orEmpty()
                if (list.none { it.id == event.getString("id") }) dms[id] = list + ChatMessage(event.getString("id"), id, event.optString("sender_id"), "", event.optString("text"), links = links(event), createdAt = event.text("created_at"), blocks = blocks(event), files = files(event), replyTo = event.text("reply_to"), quote = event.optString("quote"), draft = event.text("draft"), importedFrom = event.text("imported_from"))
                val sender = event.optString("sender_id")
                event.optJSONObject("notice")?.takeIf { sender != me }?.let { onNotice(it.put("sender", member(sender)?.name ?: "")) }
            }
            "discord_dms" -> discord = discord.copy(busy = false, error = event.text("error"), dms = event.optJSONArray("dms")?.objects().orEmpty().map { DiscordDm(it.getString("channel_id"), it.optString("name"), it.text("avatar_url"), it.optInt("messages"), it.optInt("files")) })
            "discord_plan" -> discord = event.text("error")?.let { discord.copy(busy = false, error = it) } ?: discord.copy(busy = false, error = null, plan = event.optInt("messages") to event.optInt("with_files"))
            "discord_progress" -> discord = discord.copy(progress = event)
            "discord_done" -> discord = event.text("error")?.let { discord.copy(error = it, started = false, progress = null) } ?: discord.copy(done = event)
            "dm_imported" -> refreshDm(event.getString("conversation_id"))
            "typing" -> {
                typingLine = event.text("conversation_id")?.let { c -> event.text("label")?.let { c to it } }
                threadTypingLine = event.text("thread_id")?.let { t -> event.text("thread_label")?.let { t to it } }
            }
            "dm_reactions" -> {
                val id = event.getString("conversation_id")
                val mid = event.getString("id")
                dms[id]?.let { list -> dms[id] = list.map { if (it.id == mid) it.copy(reactions = reactions(event)) else it } }
            }
            "dm_change" -> applyDmChange(event.getString("conversation_id"), event.optString("sender_id"), event)
            "dm_sent" -> {
                val id = event.getString("conversation_id")
                val mid = event.getString("id")
                dmStates.remove(mid)
                if (dmFilesDone(id, mid, null)) refreshDm(id)
                if (event.optJSONObject("content")?.optString("type") != "message") return applyDmChange(id, me.orEmpty(), event)
                val text = event.optJSONObject("content")?.text("text")
                val list = dms[id].orEmpty()
                val draft = event.text("draft")
                if (list.any { it.id == mid }) dms[id] = list.map { if (it.id == mid) it.copy(draft = draft, links = links(event), blocks = blocks(event)) else it }
                else if (text != null) dms[id] = list + ChatMessage(mid, id, me.orEmpty(), "", text, links = links(event), createdAt = event.text("created_at"), blocks = blocks(event), replyTo = event.optJSONObject("content")?.text("replyTo"), quote = event.optString("quote"), draft = draft)
            }
            "dm_waiting" -> dmStates[event.getString("id")] = DmState.Waiting
            "file_link" -> linksWanted.remove(event.getString("url"))?.forEach { it(event.text("fresh")) }
            "file_opened" -> event.text("path")?.let { opened[event.getString("id")] = it } ?: opening.remove(event.getString("id"))
            "dm_failed" -> {
                if (dmFilesDone(event.getString("conversation_id"), event.getString("id"), sendFailure(event.text("error")))) return
                dmStates[event.getString("id")] = DmState.Failed(event.text("error"))
                echoes -= event.getString("id")
            }
            "group_sent" -> {
                dmStates.remove(event.getString("id"))
                dmFilesDone(event.getString("conversation_id"), event.getString("id"), null)
            }
            "group_plaintext" -> {
                val (conversation, id) = event.getString("conversation_id") to event.getString("id")
                val blocked = event.getJSONArray("blocked").objects().map { Blocked(it.getString("member_id"), it.getString("reason")) }
                held = HeldSend(conversation, id, messages[conversation]?.firstOrNull { it.id == id }?.text.orEmpty(), blocked)
            }
            "dm_mode" -> dmModes[event.getString("conversation_id")] = DmMode(event.optString("mode"), event.text("reason"))
            "dm_notice" -> {
                val id = event.getString("conversation_id")
                val text = event.text("text")
                if (text == null) dmNotices.remove(id)
                else dmNotices[id] = DmNotice(event.getString("peer"), text, event.getJSONArray("actions").objects().map { NoticeAction(it.getString("label"), it.getString("action")) })
            }
            "dm_codes" -> dmCodes[event.getString("peer")] = DmCodes(event.text("code"), event.optLong("compared_at").takeIf { it > 0 }, event.text("note"))
            "dm_told" -> event.text("text")?.let(onToast)
            "approve_ask" -> onApproveAsk(
                ApproveAsk(server.host, event.getString("ask_id"), event.getString("title"), event.getString("body"), event.getString("approve"), event.getString("not_me"), event.getString("not_me_title"), event.getString("not_me_body")),
            )
            "mls_ready" -> {
                mlsReady = true
                mlsDevice = event.text("device_id")
                mlsError = null
                needsLink = false
                onMlsReady()
            }
            "mls_error" -> mlsError = event.text("message")
            "mls_other_identity" -> needsLink = !event.optBoolean("registered")
            "dm_devices" -> {
                ownDevices = event.optJSONArray("devices")?.objects()?.map { OwnDevice(it.getString("device_id"), it.text("name"), it.optBoolean("this_device")) }
                ownDevicesError = event.text("message")
            }
            "dm_device_removed" -> {
                onToast(event.text("message") ?: tr("Device removed"))
                listDevices()
            }
            "message_requests" -> messageRequests = event.getJSONArray("requests").objects().mapNotNull { r -> person(r.optJSONObject("person"))?.let { MessageRequest(r.getString("id"), it, r.optBoolean("group"), r.text("text")) } }
            "dm_devices_changed" -> if (ownDevices != null) listDevices()
            "blocks" -> blocked = event.getJSONArray("blocked").objects().mapNotNull(::person)
            "friends" -> {
                fun people(key: String) = event.optJSONArray(key)?.objects()?.mapNotNull(::person).orEmpty()
                friends = people("confirmed")
                unconfirmed = people("unconfirmed")
                incoming = people("incoming")
                outgoing = people("outgoing")
            }
            "sidebar" -> {
                val rows = event.getJSONArray("rows").objects()
                sidebar = rows.map(::sidebarRow)
                hideMuted = event.optBoolean("hide_muted")
                voiceSeats = rows.mapNotNull { it.optJSONObject("channel") }.associate { ch ->
                ch.getString("id") to ch.getJSONArray("voice").objects().map { Seat(it.getString("user"), it.optString("name"), it.optBoolean("muted"), it.optBoolean("deafened"), it.optBoolean("camera"), it.optInt("shares")) }
            }
            }
            "voice_granted" -> if (call?.phase == CallPhase.Asking) call = call?.copy(phase = CallPhase.Connecting)
            "voice_started" -> if (event.optBoolean("ok")) {
                call = call?.let { it.copy(phase = CallPhase.Connected, since = it.since ?: System.currentTimeMillis()) }
                onConnected?.let { onConnected = null; it() }
            } else callFailed(tr("The voice engine didn’t start."))
            "user_volumes" -> volumes = event.getJSONObject("volumes").let { v -> v.keys().asSequence().associateWith(v::getInt) }
            "voice_report" -> call?.let { c ->
                val speaking = event.getJSONArray("speaking").let { a -> (0 until a.length()).map(a::getString).toSet() }
                val mic = event.optBoolean("mic_speaking")
                if (speaking != c.speaking || mic != c.micSpeaking) call = c.copy(speaking = speaking, micSpeaking = mic)
            }
            "voice_reconnecting" -> call = call?.copy(phase = CallPhase.Connecting)
            "voice_resumed" -> if (call?.phase == CallPhase.Connecting) call = call?.copy(phase = CallPhase.Connected)
            "voice_failed" -> callFailed(event.optString("message"))
            "voice_dropped" -> call?.let {
                call = null
                onCallEnded(it.channelId, event.text("message"))
            }
            "server_mute" -> {
                serverMuted = event.optBoolean("muted")
                serverDeafened = event.optBoolean("deafened")
            }
            "call_incoming" -> ring(event).let {
                ringing = it
                onRing(it)
            }
            "call_ringing" -> calling = ring(event)
            "call_withdrawn" -> event.text("conversation_id")?.let { id ->
                if (ringing?.conversationId == id) ringing = null
                if (calling?.conversationId == id) calling = null
                onRingEnded(id, event.text("message"))
            }
            "call_error" -> event.text("message")?.let(onToast)
            "call_members" -> {
                val id = event.getString("conversation_id")
                val people = event.optJSONArray("people")?.objects()?.map { Seat(it.getString("id"), "", it.optBoolean("muted"), it.optBoolean("deafened")) }.orEmpty()
                if (people.isEmpty()) callMembers.remove(id) else callMembers[id] = people
                if (call?.let { it.conversation && it.channelId == id } == true && people.any { it.user != me }) onCallConnected(id)
            }
            "reachable" -> reachable = event.optJSONArray("ids")?.let { ids -> (0 until ids.length()).map(ids::getString).toSet() } ?: emptySet()
        }
    }
}

fun JSONArray.objects() = (0 until length()).map(::getJSONObject)
fun JSONObject.strings(key: String) = optJSONArray(key)?.let { a -> (0 until a.length()).map(a::getString).toSet() }.orEmpty()

fun chatMessage(m: JSONObject) =
    ChatMessage(m.getString("message_id"), m.getString("conversation_id"), m.optString("sender_id"), m.optString("nickname"), m.optString("text"), m.text("sealed_note"),
        links(m), m.text("created_at"),
        blocks(m), files(m), m.text("reply_to"), m.optString("quote"), m.optBoolean("edited"), m.has("sealed"), m.text("draft"), threadId = m.text("thread_id"), poll = m.optJSONObject("poll"), reactions = reactions(m), placeholder = m.optBoolean("placeholder"),
        bot = m.optBoolean("bot"), senderPicture = m.text("sender_picture"), cards = webhookCards(m))

private fun links(m: JSONObject) = m.optJSONArray("links")?.let { a -> (0 until a.length()).map(a::getString) }.orEmpty()

private fun emojiItems(a: org.json.JSONArray) = a.objects().map { EmojiItem(it.getString("e"), it.getString("n"), it.optString("u").ifEmpty { null }) }

private fun reactions(m: JSONObject) = m.optJSONArray("reactions")?.objects()?.map { r ->
    ReactionView(r.getString("src"), r.optInt("count"), r.optBoolean("mine"), r.optJSONArray("people")?.objects()?.map { Person(it.getString("id"), it.text("name")) }.orEmpty(), r.optString("label"))
}.orEmpty()

fun messageFile(it: JSONObject) =
    MessageFile(it.getString("id"), it.optString("name"), it.optString("state"), it.optString("size"), it.optInt("width"), it.optInt("height"), it.text("url"), it.text("full"), it.optBoolean("sealed"), voiceNote(it.optJSONObject("voice")), it.text("blur"))

private fun files(m: JSONObject) = m.optJSONArray("files")?.objects()?.map(::messageFile).orEmpty()

private fun ring(e: JSONObject) = e.getJSONObject("from").let {
    Ring(e.getString("conversation_id"), it.getString("id"), it.optString("nickname").ifEmpty { tr("Somebody") }, e.optLong("expires_at"))
}

private fun person(p: JSONObject?) = p?.let { Person(it.getString("id"), it.text("nickname"), it.text("picture")) }

private fun conversation(c: JSONObject) = Conversation(
    c.getString("id"), c.optString("kind"), c.optString("title"), c.text("name"), c.text("last_message_at"), person(c.optJSONObject("other")),
    c.optJSONArray("members")?.objects()?.mapNotNull(::person).orEmpty(), c.optBoolean("themes"), dmTheme(c.optJSONObject("theme")), c.text("preview"),
    c.optJSONObject("request")?.let { DmLimits(it.text("hint"), it.getString("files"), it.getInt("max"), it.getString("too_long")) },
)

fun JSONObject.text(key: String): String? = if (isNull(key)) null else optString(key).ifEmpty { null }

private fun JSONObject?.counts(): Map<String, Int> = this?.keys()?.asSequence()?.associateWith { optInt(it) }.orEmpty()

private fun themesDir(context: Context) = File(context.cacheDir, "themes").path

fun setLanguage(context: Context, code: String = accountPrefs(context, AccountList.inUse(context)).getString("gryt.language", null) ?: "system"): Boolean {
    val phone = android.content.res.Resources.getSystem().configuration.locales
    return Lang.set(code, List(phone.size()) { phone[it] }, themesDir(context), context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0)
}

enum class Tab { Server, Messages, Notifications, You }

data class OwnDevice(val id: String, val name: String?, val thisDevice: Boolean)

enum class LinkRole { NewDevice, Approver }

// One line of the list both devices show while they link; state is done, now or next.
data class LinkStep(val title: String, val detail: String?, val state: String, val share: Float?)

data class PairingState(val phase: String, val code: String?, val emoji: List<Pair<String, String>>, val from: String?, val device: String?, val text: String?, val near: String?, val url: String? = null)

data class ContactPrefs(val messages: String = "friends", val calls: String = "friends") {
    val sentCalls get() = if (messages == "nobody") "nobody" else calls
}

data class Toast(val title: String, val detail: String? = null, val id: Long = System.nanoTime())

class SheetOption(val label: String, val destructive: Boolean = false, val run: () -> Unit)

class Sheet(val title: String, val message: String?, val options: List<SheetOption>, val onCancel: () -> Unit = {})

class DevSettings(val seed: String?, val nickname: String?, val open: String?, val mic: String?, val relay: String?, val pushToken: String?, val pushRelay: String?, val issuer: String?, val identityService: String?, val reports: String?)

val FACE = (72 * Resources.getSystem().displayMetrics.density).toInt()
val PICTURE = (300 * Resources.getSystem().displayMetrics.density).toInt()
private const val IMAGES_KEPT = 96L shl 20
private val FIRST_PICTURE_HOSTS = listOf("youtube-nocookie.com", "twitch.tv")

class Shell(private val context: Context, intent: Intent, internal val scope: CoroutineScope) {
    private val prefs = accountPrefs(context, AccountList.inUse(context))
    init { GrytEmoji.load(context, prefs.getString("gryt.emojiStyle", null)) }
    private val storage = DeviceStorage(context)
    private var oldAppFailed = false
    init { if (AccountList.inUse(context) == AccountList.FIRST) {
        takeOldApp()
        takeOldMessages()
    } }
    val sealedDir: String = java.io.File(context.cacheDir, "sealed").path
    private val debuggable = context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
    var languageOffers by mutableStateOf(emptyList<LanguageOffer>())
        private set
    var addingLanguage by mutableStateOf(false)
    // The first launch only, while the phone's own language is on its way.
    var awaitingLanguage by mutableStateOf(false)
    var languageCame by mutableIntStateOf(0)
        private set
    init {
        speak(prefs.getString("gryt.language", null) ?: "system")
        awaitingLanguage = !prefs.getBoolean("gryt.welcome", false) && Lang.settling
    }
    private val dev = DevSettings(
        intent.getStringExtra("GRYT_DEV_SEED"),
        intent.dev("GRYT_DEV_NICKNAME"),
        intent.getStringExtra("devOpen"),
        intent.getStringExtra("GRYT_DEV_MIC"),
        intent.getStringExtra("GRYT_DEV_RELAY"),
        if (debuggable) intent.dev("GRYT_DEV_PUSH_TOKEN") else null,
        if (debuggable) intent.dev("GRYT_DEV_PUSH_RELAY") else null,
        if (debuggable) intent.dev("GRYT_DEV_ISSUER") else null,
        if (debuggable) intent.dev("GRYT_DEV_IDENTITY_SERVICE") else null,
        if (debuggable) intent.dev("GRYT_DEV_REPORTS") else null,
    )
    val servers = mutableStateListOf<JoinedServer>()
    var activeHost by mutableStateOf<String?>(null)
        private set
    var welcomeSeen by mutableStateOf(prefs.getBoolean("gryt.welcome", false))
        private set
    var tourSeen by mutableStateOf(prefs.getBoolean("gryt.onboardingTour", false))
        private set
    var touring by mutableStateOf<TourKind?>(null)
        private set
    var tourAsks = false
        private set

    val linking get() = linkRole != null && link?.phase !in listOf("done", "ended")

    // A tour takes the whole screen, so it waits for the server's own page with nothing else going on.
    val tourDue: TourKind? get() {
        val conn = connection ?: return null
        if (!welcomeSeen || tab != Tab.Server || touring != null || linking || pushAsking != null || channelId != null || settingsOpen || conn.status != ConnectionStatus.Ready) return null
        return if (!tourSeen) TourKind.First else if (conn.owner && conn.ownerTourSeen == false) TourKind.Owner else null
    }

    fun startTour(kind: TourKind, asks: Boolean) {
        tourAsks = asks
        touring = kind
    }

    fun showTour() = startTour(TourKind.First, false)

    fun skipTour() {
        tourSeen = true
        prefs.edit().putBoolean("gryt.onboardingTour", true).apply()
    }

    fun finishTour() {
        if (touring == TourKind.Owner) {
            connection?.ownerTourSeen = true
            connection?.ask(JSONObject(mapOf("type" to "owner_tour_seen")))
        } else skipTour()
        touring = null
    }
    var appearance by mutableStateOf(prefs.getString("gryt.appearance", null) ?: "system")
        private set

    val micCheck = MicCheck()

    var reportForm by mutableStateOf<ReportForm?>(null)
    var reportSent: (String?) -> Unit = {}

    fun report(kind: String, message: String? = null) {
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        val screen = context.resources.displayMetrics
        you.send(
            JSONObject(
                mapOf(
                    "type" to if (message == null) "report_form" else "report_send", "kind" to kind, "message" to message, "version" to info.versionName, "build" to info.longVersionCode.toString(),
                    "os_version" to android.os.Build.VERSION.RELEASE, "emulator" to (android.os.Build.HARDWARE in listOf("ranchu", "goldfish")), "width" to (screen.widthPixels / screen.density).toInt(),
                    "height" to (screen.heightPixels / screen.density).toInt(), "scale" to screen.density.toDouble(), "locale" to java.util.Locale.getDefault().toLanguageTag(),
                    "timezone" to java.util.TimeZone.getDefault().id, "connected" to connection?.online, "voice" to (inCall != null), "url" to dev.reports,
                )
            )
        )
    }

    fun micTest(on: Boolean) {
        micCheck.reset(on)
        val send = { mic: Boolean -> you.send(JSONObject(mapOf("type" to "mic_test", "on" to mic) + (dev.mic?.let { mapOf("mic" to it) } ?: emptyMap()))) }
        if (!on) return send(false)
        if (dev.mic != null) return send(true)
        askMic { allowed ->
            if (micCheck.running) { if (allowed) send(true) else micCheck.blocked = true }
        }
    }

    var pushToTalk by mutableStateOf(prefs.getBoolean("gryt.pushToTalk", false))
        private set
    var messageLayout by mutableStateOf(prefs.getString("gryt.messageLayout", null) ?: "bubbles")
        private set
    var ownSide by mutableStateOf(prefs.getString("gryt.ownSide", null) ?: "right")
        private set
    var authIssuer by mutableStateOf(prefs.getString("gryt.authIssuer", null) ?: "")
        private set
    var authIdentity by mutableStateOf(prefs.getString("gryt.authIdentity", null) ?: "")
        private set

    fun setAuthServer(issuer: String, identity: String) {
        authIssuer = issuer
        authIdentity = identity
        prefs.edit().putString("gryt.authIssuer", issuer).putString("gryt.authIdentity", identity).apply()
        if (account != null) signOut()
    }

    var trustedPictureHosts by mutableStateOf(prefs.getStringSet("gryt.trustedPictureHosts", null)?.sorted() ?: FIRST_PICTURE_HOSTS)
        private set

    fun trustPictureHost(host: String) = savePictureHosts(trustedPictureHosts + host)

    fun forgetPictureHost(host: String) = savePictureHosts(trustedPictureHosts - host)

    private fun savePictureHosts(hosts: List<String>) {
        trustedPictureHosts = hosts.distinct()
        prefs.edit().putStringSet("gryt.trustedPictureHosts", hosts.toSet()).apply()
    }

    fun pickMessageLayout(value: String) {
        messageLayout = value
        prefs.edit().putString("gryt.messageLayout", value).apply()
    }

    fun pickOwnSide(value: String) {
        ownSide = value
        prefs.edit().putString("gryt.ownSide", value).apply()
    }

    var playSounds by mutableStateOf(prefs.getBoolean("gryt.sounds", true))
        private set

    fun pickPlaySounds(on: Boolean) {
        playSounds = on
        prefs.edit().putBoolean("gryt.sounds", on).apply()
    }

    fun pickPushToTalk(on: Boolean) {
        pushToTalk = on
        prefs.edit().putBoolean("gryt.pushToTalk", on).apply()
        connections.values.forEach { it.pushToTalk = on }
    }

    var language by mutableStateOf(prefs.getString("gryt.language", null) ?: "system")
        private set

    fun pickLanguage(code: String) {
        prefs.edit().putString("gryt.language", code).apply()
        speak(code)
        language = code
    }

    // Android puts its own default locale back when the phone's settings change, so every start of the screen says it again.
    fun speak(code: String = language) {
        if (setLanguage(context, code)) languageCame++
        languageOffers = Lang.offers
        if (!Lang.settling) awaitingLanguage = false
    }

    // The one in use goes back to English, even when the phone's own language would pick it again.
    fun removeLanguage(code: String) {
        if (language == code || Lang.code == code) pickLanguage("en")
        Lang.remove(code, themesDir(context))
        speak()
    }

    fun pickAppearance(value: String) {
        appearance = value
        prefs.edit().putString("gryt.appearance", value).apply()
    }
    var themeId by mutableStateOf(prefs.getString("gryt.theme", null))
        private set
    var palette by mutableStateOf<Palette?>(null)
        private set
    // What the app's own theme puts behind every chat without a theme of its own.
    var appChat by mutableStateOf<DmTheme?>(null)
        private set
    var themePresets by mutableStateOf<List<ThemeCollection>>(emptyList())
        private set
    var yourThemes by mutableStateOf<List<ThemeEntry>>(emptyList())
        private set
    var themeReading by mutableStateOf<ThemeReading?>(null)
    var importingTheme by mutableStateOf(false)
    var themeEditor by mutableStateOf<ThemeEditorView?>(null)
    var notify by mutableStateOf<NotifyPrefs?>(null)
    var editingColour by mutableStateOf<ColourRow?>(null)
    val themeName get() = appChat?.name ?: (themePresets.flatMap { it.themes } + yourThemes).firstOrNull { it.id == (themeId ?: "preset:gryt") }?.name ?: "Gryt"

    fun readTheme(input: String) = you.send(JSONObject(mapOf("type" to "theme_read", "input" to input)))

    fun saveTheme(input: String, name: String) = you.send(JSONObject(mapOf("type" to "theme_save", "input" to input, "name" to name)))

    fun deleteTheme(id: String) {
        if (themeId == id) pickTheme(null)
        you.send(JSONObject(mapOf("type" to "theme_delete", "id" to id)))
    }

    fun openNotify() = you.send(JSONObject(mapOf("type" to "notify_prefs")))

    fun setSound(key: String, id: String?) = you.send(JSONObject(mapOf("type" to "notify_set", key to (id ?: JSONObject.NULL))))

    fun setNotify(change: Map<String, Any>) {
        you.send(JSONObject(mapOf("type" to "notify_set") + change))
        connections.values.filter { it.status == ConnectionStatus.Ready }.forEach { it.ask(JSONObject(mapOf("type" to "unread"))) }
        connections.values.filter { pushChoice(it.server.host) == true }.forEach(::pushReady)
    }

    fun openThemeEditor(appearance: String) = you.send(JSONObject(mapOf("type" to "theme_editor", "id" to themeId, "appearance" to appearance)))

    fun editColour(row: ColourRow, value: String, appearance: String) =
        you.send(JSONObject(mapOf("type" to "theme_edit", "id" to themeId, "appearance" to appearance, "kind" to row.kind, "key" to row.key, "value" to value)))

    fun copyThemeLink(link: String) {
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(tr("Theme link"), link))
        show(tr("Link copied"), tr("It opens the theme in the generator."))
    }

    fun pickEmojiStyle(gryt: Boolean) {
        GrytEmoji.on = gryt
        prefs.edit().putString("gryt.emojiStyle", if (gryt) "gryt" else "system").apply()
    }

    var showDmThemes by mutableStateOf(prefs.getBoolean("gryt.dmThemes", true))
        private set
    val recordings = mutableStateMapOf<String, VoiceRecorder>()
    val voicePlayer = VoicePlayer(context, scope)

    fun record(conversation: String) {
        if (inCall != null) return show(tr("You’re in a call"), tr("Hang up to record a voice message."))
        voicePlayer.stop()
        val begin = {
            val made = VoiceRecorder(context, scope, dev.mic != null)
            if (made.start()) recordings[conversation] = made else show(tr("The microphone didn’t start"), tr("Another app may be using it."))
        }
        if (dev.mic != null) begin() else askMic { allowed -> if (allowed) begin() else show(tr("Gryt can’t use the microphone"), tr("Turn it on for Gryt in Settings.")) }
    }

    var dmDraft by mutableStateOf<DmDraft?>(null)
        private set
    var dmThemes by mutableStateOf<List<DmThemeSection>>(emptyList())
        private set
    private val dmPictures = mutableStateMapOf<DmArtId, ImageBitmap>()
    private val dmAsked = mutableSetOf<DmArtId>()
    private val dmLarge = ArrayDeque<DmArtId>()
    private val network = context.getSystemService(ConnectivityManager::class.java)

    val worn: DmTheme? get() {
        val target = openDm?.takeIf { tab == Tab.Messages } ?: return null
        dmDraft?.takeIf { it.target == target }?.let { return it.theme }
        return if (showDmThemes) connections[target.host]?.conversations?.firstOrNull { it.id == target.id }?.theme else null
    }

    fun pickShowDmThemes(on: Boolean) {
        showDmThemes = on
        prefs.edit().putBoolean("gryt.dmThemes", on).apply()
    }

    fun loadDmThemes() { if (dmThemes.isEmpty()) scope.launch(Dispatchers.Default) { runCatching { you.send(JSONObject(mapOf("type" to "dm_themes"))) } } }

    fun openDmThemes(target: DmTarget, theme: DmTheme?) {
        dmDraft = DmDraft(target, theme, theme)
        loadDmThemes()
    }

    // The sheet steps aside and the chat wears the pick until you say yes or no.
    fun tryDmTheme(theme: DmTheme?) { dmDraft = dmDraft?.takeIf { it.before?.id != theme?.id }?.with(theme, true) }

    fun closeDmThemes() {
        dmDraft = null
        making = null
    }

    // Making a theme from pictures: the chat behind the sheet wears it while the pictures are still only on this phone.
    var making by mutableStateOf<ThemeMaking?>(null)
    var themePrompt = ""

    fun addThemePicture(uri: android.net.Uri, dark: Boolean) {
        if (making?.busy != false) return
        making = making?.copy(busy = true)
        scope.launch(Dispatchers.Main) {
            val new = withContext(Dispatchers.Default) { themeHalf(context, uri) }
            val now = making ?: return@launch
            if (new == null) {
                making = now.copy(busy = false)
                return@launch show(tr("That picture couldn\u2019t be read."))
            }
            val next = now.with(dark, new).copy(pick = 0)
            making = next
            if (next.side(!dark)?.made == false) return@launch lookAtTheme()
            val raw = withContext(Dispatchers.Default) { themeRaw(context, new.shown, !dark) }
            if (raw == null) making = next.copy(busy = false)
            else you.send(JSONObject(mapOf("type" to "theme_turn", "path" to raw.path, "to" to if (dark) "light" else "dark")))
        }
    }

    private fun themeTurned(path: String, ok: Boolean) {
        val file = java.io.File(path)
        scope.launch(Dispatchers.Main) {
            val new = withContext(Dispatchers.Default) { (if (ok) themeUnraw(context, file) else null).also { file.delete() } }
            making = making?.with(file.name.startsWith("dark"), new)
            lookAtTheme()
        }
    }

    fun pickThemeLead(at: Int) {
        making = making?.copy(pick = at)
        lookAtTheme()
    }

    private fun lookAtTheme() {
        val now = making?.copy(busy = false) ?: return
        making = now
        now.command("theme_make")?.let(you::send)
    }

    fun wearTheme() {
        val (now, target) = (making?.takeIf { !it.busy } ?: return) to (dmDraft?.target ?: return)
        val command = now.command("theme_wear") ?: return show(tr("Add a picture first"))
        making = now.copy(busy = true)
        connections[target.host]?.ask(command.put("conversation_id", target.id))
    }

    fun themeWorn(error: String?) {
        making = making?.copy(busy = false)
        if (error != null) show(error) else closeDmThemes()
    }

    fun stopMaking() {
        making = null
        dmDraft = dmDraft?.let { it.copy(theme = it.before) }
    }

    // Only a yes is sent, since each change is a line in the chat for everybody. A no goes back to the sheet.
    fun settleDmTheme(yes: Boolean) {
        val draft = dmDraft ?: return
        dmDraft = if (yes) null else draft.with(draft.before, false)
        if (yes) connections[draft.target.host]?.ask(JSONObject(mapOf("type" to "dm_theme_set", "conversation_id" to draft.target.id, "id" to draft.theme?.id)))
    }

    fun dmArt(key: String, width: Int, height: Int): ImageBitmap? {
        val id = DmArtId(key, width, height)
        if (width > 0 && height > 0 && id !in dmPictures && dmAsked.add(id)) {
            // Somebody else's theme comes from the server it was met on, and not at all with Data Saver on.
            val host = worn?.takeIf { t -> listOf(t.light, t.dark).any { it.backdrop == key || it.tile == key } }?.let { openDm?.host }
            val saving = host != null && dmDraft == null && network.isActiveNetworkMetered && network.restrictBackgroundStatus == ConnectivityManager.RESTRICT_BACKGROUND_STATUS_ENABLED
            you.send(JSONObject(mapOf("type" to "dm_art", "key" to key, "width" to width, "height" to height, "host" to host, "saving" to saving)))
        }
        return dmPictures[id]
    }

    // A screen-sized picture is about 10 MB unpacked, so only the latest few stay.
    private fun gotDmArt(e: JSONObject) {
        val id = DmArtId(e.getString("key"), e.getInt("width"), e.getInt("height"))
        scope.launch(Dispatchers.Main) {
            val image = withContext(Dispatchers.Default) {
                e.text("png")?.let { Base64.decode(it, Base64.DEFAULT) }?.let { BitmapFactory.decodeByteArray(it, 0, it.size) } ?: e.text("path")?.let(BitmapFactory::decodeFile)
            }
            if (image == null) {
                dmAsked.remove(id)
                return@launch
            }
            dmPictures[id] = image.asImageBitmap()
            if (id.height > 1000) dmLarge.addLast(id)
            if (dmLarge.size > 3) dmLarge.removeFirst().let { dmPictures.remove(it); dmAsked.remove(it) }
        }
    }

    fun pickTheme(id: String?) {
        themeId = id?.takeIf { it != "preset:gryt" }
        prefs.edit().putString("gryt.theme", themeId).apply()
        if (themeId == null) {
            palette = null
            appChat = null
        }
        you.send(JSONObject(mapOf("type" to "theme", "id" to themeId)))
    }
    var tab by mutableStateOf(Tab.Server)
    var switcherOpen by mutableStateOf(false)
    var switcherPull by mutableFloatStateOf(0f)
    var addServerOpen by mutableStateOf(false)
    var lanServers by mutableStateOf<List<LanServer>>(emptyList())
        private set
    var looking by mutableStateOf(false)
        private set
    var lanError by mutableStateOf<String?>(null)
        private set
    var lanNothing by mutableStateOf(false)
        private set
    private var lanTimeout: Job? = null
    private var lanSession: GrytSession? = null
    private var lanJob: Job? = null
    private var multicast: WifiManager.MulticastLock? = null
    var membersOpen by mutableStateOf(false)
    private val lastChannels = prefs.getString("gryt.lastChannels", null)?.let(::JSONObject) ?: JSONObject()
    private var openId by mutableStateOf<String?>(null)
    var channelId: String?
        get() = openId
        set(id) {
            openId = id
            val host = activeHost ?: return
            if (id != null) readInbox(host, id)
            if (id != null && lastChannels.optString(host) != id) prefs.edit().putString("gryt.lastChannels", lastChannels.put(host, id).toString()).apply()
        }

    var channelEditing by mutableStateOf<ChannelEditing?>(null)
    var closedFolders by mutableStateOf(prefs.getStringSet("gryt.closedFolders", null).orEmpty().toSet())
        private set

    fun toggleFolder(host: String, id: String) {
        val key = "$host $id"
        closedFolders = if (key in closedFolders) closedFolders - key else closedFolders + key
        prefs.edit().putStringSet("gryt.closedFolders", closedFolders).apply()
    }

    fun openVoiceChat(connection: ServerConnection, channel: Channel) {
        callOpen = false
        goToChannel(connection.server.host, channel.id)
    }

    // Before anything connects or asks for a name, which would make new ones.
    private fun takeOldApp() {
        if (prefs.getBoolean("gryt.oldAppTaken", false)) return
        runCatching { OldApp.carryOver(context, storage) }.onSuccess { old ->
            prefs.edit().apply {
                if (old != null && !prefs.contains("gryt.servers")) {
                    putString("gryt.servers", old.getJSONArray("servers").toString())
                    putString("gryt.activeServer", old.text("active"))
                    putString("gryt.lastChannels", old.getJSONObject("last_channels").toString())
                    putBoolean("gryt.welcome", old.getBoolean("welcome"))
                    putBoolean("gryt.onboardingTour", old.getBoolean("tour"))
                    putBoolean("gryt.pushToTalk", old.getBoolean("push_to_talk"))
                    old.optJSONObject("auth_server")?.let { putString("gryt.authIssuer", it.getString("issuer")).putString("gryt.authIdentity", it.getString("identity")) }
                }
                if (old != null) takeOldSettings(old)
                putBoolean("gryt.oldAppTaken", true)
            }.apply()
        }.onFailure {
            oldAppFailed = true
            Log.w("gryt", "the old app's data couldn't be read", it)
        }
    }

    // Before contact is read, so the servers are only ever told the old answer.
    private fun SharedPreferences.Editor.takeOldSettings(old: JSONObject) {
        val absent = { key: String -> !prefs.contains(key) }
        old.optJSONObject("terms")?.takeIf { absent("gryt.terms") }?.let { putString("gryt.terms", it.toString()) }
        old.optJSONObject("contact_prefs")?.takeIf { absent("gryt.contactPrefs") }?.let { putString("gryt.contactPrefs", it.toString()) }
        old.optJSONObject("appearance")?.let { a ->
            for ((from, to) in listOf("appearance" to "gryt.appearance", "message_layout" to "gryt.messageLayout", "own_side" to "gryt.ownSide")) {
                a.text(from)?.takeIf { absent(to) }?.let { putString(to, it) }
            }
            for ((from, to) in listOf("sounds" to "gryt.sounds", "dm_themes" to "gryt.dmThemes")) {
                (a.opt(from) as? Boolean)?.takeIf { absent(to) }?.let { putBoolean(to, it) }
            }
        }
        val strings = { key: String -> old.optJSONArray(key)?.let { list -> (0 until list.length()).map { list.getString(it) } } }
        strings("pinned_dms")?.takeIf { absent("gryt.pinnedDms") }?.let { putString("gryt.pinnedDms", it.joinToString("\n")) }
        strings("trusted_picture_hosts")?.takeIf { absent("gryt.trustedPictureHosts") }?.let { putStringSet("gryt.trustedPictureHosts", (FIRST_PICTURE_HOSTS + it).toSet()) }
        old.optJSONObject("push_choices")?.let { taken ->
            val mine = JSONObject(prefs.getString("gryt.pushChoice", null) ?: "{}")
            mine.keys().forEach { taken.put(it, mine.getBoolean(it)) }
            putString("gryt.pushChoice", taken.toString())
        }
    }

    // Apart from the rest, so a failure here only leaves the messages for the next start.
    private fun takeOldMessages() {
        if (!prefs.getBoolean("gryt.oldAppTaken", false) || prefs.getBoolean("gryt.oldMessagesTaken", false)) return
        runCatching { OldApp.takeMessages(context, storage) }.onSuccess { skipped ->
            if (skipped > 0) Log.w("gryt", "$skipped of the old app's messages couldn't be opened")
            prefs.edit().putBoolean("gryt.oldMessagesTaken", true).apply()
        }.onFailure { Log.w("gryt", "the old app's messages couldn't be read", it) }
    }

    fun lastChannel(): String? = activeHost?.let { lastChannels.optString(it).ifEmpty { null } }
    var held by mutableStateOf<Held?>(null)
    var pinsOpen by mutableStateOf(false)
    var searchingChannel by mutableStateOf(false)
    var dmInfoOpen by mutableStateOf(false)
    var discordOpen by mutableStateOf(false)
    var comparing by mutableStateOf(false)
    var card by mutableStateOf<CardOpen?>(null)
    var jumpTo by mutableStateOf<String?>(null)
    // In a channel that may still be loading.
    var spot by mutableStateOf<Spot?>(null)
    var termsWaiting by mutableStateOf<(() -> Unit)?>(null)
        private set
    var toast by mutableStateOf<Toast?>(null)
    var sheet by mutableStateOf<Sheet?>(null)
    private var openedDm by mutableStateOf<DmTarget?>(null)
    var openDm: DmTarget?
        get() = openedDm
        set(target) {
            openedDm = target
            target?.let(::readDm)
        }
    var requestsOpen by mutableStateOf(false)
    var messageRequestsOpen by mutableStateOf(false)
    var heldDm by mutableStateOf<HeldRow?>(null)
    var heldServer by mutableStateOf<HeldServer?>(null)
    var inbox by mutableStateOf(Inbox())
    var pinnedDms by mutableStateOf(prefs.getString("gryt.pinnedDms", null)?.split("\n").orEmpty().filter { it.isNotEmpty() })
        private set
    var unreadDms by mutableStateOf(prefs.getStringSet("gryt.unreadDms", null)?.toSet().orEmpty())
        private set
    // Hidden until somebody writes: the key, and when the last message was.
    var hiddenDms by mutableStateOf(prefs.getString("gryt.hiddenDms", null)?.let(::JSONObject)?.let { o -> o.keys().asSequence().associateWith { o.optString(it) } }.orEmpty())
        private set

    fun pinDm(key: String, on: Boolean) {
        pinnedDms = pinnedDms - key + if (on) listOf(key) else emptyList()
        prefs.edit().putString("gryt.pinnedDms", pinnedDms.joinToString("\n")).apply()
    }

    fun markDmUnread(key: String, on: Boolean) {
        unreadDms = if (on) unreadDms + key else unreadDms - key
        prefs.edit().putStringSet("gryt.unreadDms", unreadDms).apply()
    }

    fun hideDm(key: String, lastMessageAt: String?) {
        hiddenDms = hiddenDms + (key to lastMessageAt.orEmpty())
        prefs.edit().putString("gryt.hiddenDms", JSONObject(hiddenDms).toString()).apply()
    }

    fun tellInbox(type: String, vararg about: Pair<String, Any>) = you.send(JSONObject(mapOf("type" to type) + about))
    var newMessageOpen by mutableStateOf(false)
    var share by mutableStateOf<IncomingShare?>(null)
    var groupSettings by mutableStateOf<DmTarget?>(null)
    var callOpen by mutableStateOf(false)
    var foreground = true
        set(value) {
            field = value
            if (value && tab == Tab.Notifications) openedInbox()
            connections.values.forEach { it.setBackground(!value) }
            if (!value) recordings.values.forEach { it.stop() }
        }
    var askNotify: (then: (Boolean) -> Unit) -> Unit = { it(true) }
    val pushAsks = mutableStateListOf<String>()
    val approveAsks = mutableStateListOf<ApproveAsk>()
    // Only about the server on screen, and never over linking a device, which a prompt would stop.
    val pushAsking: JoinedServer? get() {
        return server?.takeIf { welcomeSeen && tab == Tab.Server && !linking && it.host in pushAsks }
    }
    var pushToken: String? = null
        set(value) {
            field = value
            if (value != null && notificationsOn) connections.values.filter { pushChoice(it.server.host) == true }.forEach { it.registerPush(value, dev.pushRelay) }
        }
    val calls = SystemCalls(context)
    var askMic: (then: (Boolean) -> Unit) -> Unit = { it(true) }
    var askCamera: (then: (Boolean) -> Unit) -> Unit = { it(false) }
    var askOwner: (title: String, then: (Boolean) -> Unit) -> Unit = { _, then -> then(false) }
    val audio = CallAudio(context)
    val connections = mutableStateMapOf<String, ServerConnection>()
    var nickname by mutableStateOf(dev.nickname)
    var account by mutableStateOf<GrytAccount?>(null)
    private var accountKnown = false
        private set
    val accounts = Accounts(context, this, scope)
    private var pushLeft = false
    var owl by mutableStateOf<ImageBitmap?>(null)
        private set
    // Not saved: the next start tries the old app's rule again.
    var contact by mutableStateOf(prefs.getString("gryt.contactPrefs", null)?.let { JSONObject(it) }.let { if (it == null && oldAppFailed) ContactPrefs("nobody", "nobody") else ContactPrefs(it?.optString("messages")?.ifEmpty { null } ?: "friends", it?.optString("calls")?.ifEmpty { null } ?: "friends") })
        private set
    var youPage by mutableStateOf<YouPage?>(null)
    var settingsOpen by mutableStateOf(false)
    var settingsPage by mutableStateOf<AdminPage?>(null)
    var settingsForm by mutableStateOf<String?>(null)
    var channelSettings by mutableStateOf<String?>(null)
    var moderating by mutableStateOf<Moderating?>(null)
    private var sheetMember: Member? = null
    private var you = GrytSession(storage = storage)
    var words by mutableStateOf<List<String>?>(null)
        private set
    private var revealing = false
    private var clipClear: Job? = null
    var restoreError by mutableStateOf<String?>(null)
    var restores by mutableStateOf(0)
        private set
    var backupUnreachable by mutableStateOf(false)
        private set
    private var startingNew = false
    var scanning by mutableStateOf<String?>(null)
        private set
    var scanHint by mutableStateOf<String?>(null)
        private set
    var cameraBlocked by mutableStateOf(false)
        private set
    var scannedWords by mutableStateOf<String?>(null)
    private var scanPending: String? = null
    private var scanRefused: String? = null
    private var linkCommitted = false
    private var scanTurn = 0
    private var approving = false
    var link by mutableStateOf<PairingState?>(null)
        private set
    var linkMatched by mutableStateOf(false)
        private set
    var linkSteps by mutableStateOf(emptyList<LinkStep>())
        private set
    var linkRole by mutableStateOf<LinkRole?>(null)
        private set
    var linkQr by mutableStateOf<ImageBitmap?>(null)
        private set
    private var linkHosts = emptyList<String>()
    private var pairing: GrytSession? = null
    private var pairingJob: Job? = null

    init {
        JSONArray(prefs.getString("gryt.servers", "[]")).objects().forEach {
            servers.add(JoinedServer(it.getString("host"), it.getString("name"), it.opt("secure") as? Boolean, it.optJSONObject("look")?.let(::ServerLook)))
        }
        activeHost = prefs.getString("gryt.activeServer", null)?.takeIf { h -> servers.any { it.host == h } } ?: servers.firstOrNull()?.host
        when (dev.open) {
            "switcher" -> switcherOpen = true
            "requests" -> {
                tab = Tab.Notifications
                messageRequestsOpen = true
            }
            "add" -> addServerOpen = true
            null -> {}
            else -> tab = Tab.entries.firstOrNull { it.name.equals(dev.open, ignoreCase = true) } ?: Tab.Server
        }
        servers.forEach { connect(it) }
        GrytConnectionService.shell = this
        // Not Main.immediate: a reply comes back inside send, and sending again from there deadlocks the session.
        startAccountEvents()
        accounts.start()
    }

    val pushRelay get() = dev.pushRelay

    // What the account was picked for, once it's the one in use: a page, or something to say.
    fun start(then: String?) {
        when (then) {
            "words" -> {
                tab = Tab.You
                youPage = YouPage.Identity
                revealWords()
            }
            "sign-in" -> {
                tab = Tab.You
                signIn()
            }
            else -> then?.let(::show)
        }
    }

    private fun startAccountEvents() {
        val current = you
        scope.launch(Dispatchers.Main) { current.events.collect(::applyYou) }
        dev.nickname?.let(::named) ?: you.send(JSONObject(mapOf("type" to "profile")))
        val store = { you.send(JSONObject(mapOf("type" to "theme_store", "dir" to themesDir(context)))) }
        // Only a theme you wear has to be there for the first frame.
        themeId?.let { store(); you.send(JSONObject(mapOf("type" to "theme", "id" to it))) }
        scope.launch(Dispatchers.Default) { runCatching {
            you.send(JSONObject(mapOf("type" to "account")))
            if (themeId == null) store()
            // It may have come before there was anybody to tell.
            if (awaitingLanguage) scope.launch(Dispatchers.Main) { speak() }
            you.send(JSONObject(mapOf("type" to "theme_presets")))
            openNotify()
            askInbox()
        } }
    }

    private fun applyYou(e: JSONObject) {
        when (e.optString("type")) {
            "language" -> speak()
            "languages" -> {
                languageOffers = languageOffers(e.getJSONArray("offers"))
                if (!e.getBoolean("settling")) awaitingLanguage = false
            }
            "event_overflow" -> {
                show(tr("Refreshing account settings"), tr("Check pending changes."))
                you.close()
                you = GrytSession(storage = storage)
                startAccountEvents()
            }
            "profile" -> named(e.getString("nickname"))
            "report_form" -> reportForm = ReportForm(e)
            "report_sent" -> reportSent(e.text("error"))
            "account" -> {
                val signedIn = e.optBoolean("signed_in")
                val changed = accountKnown && signedIn != (account != null)
                account = if (signedIn) GrytAccount(e.text("email")) else null
                accountKnown = true
                e.text("error")?.let { show(it) }
                if (changed) connections.values.forEach { it.reconnect() }
                noteAccount()
            }
            "push_left" -> pushLeft = true
            "image" -> gotImage(e.getString("url")) { e.text("data")?.let { Base64.decode(it, Base64.DEFAULT) } }
            "account_sign_in" -> browse(e.getString("url"))
            "art" -> if (e.optString("kind") == "owl" && e.optString("key") == owlName) {
                owl = e.optString("png").ifEmpty { null }?.let { Base64.decode(it, Base64.DEFAULT) }?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }
            }
            "seed_words" -> if (revealing) {
                revealing = false
                words = e.getString("words").split(" ")
            }
            "seed_restored" -> {
                val ok = e.optBoolean("ok")
                restoreError = if (ok) null else e.text("message")
                if (ok) backupUnreachable = false
                connections.values.forEach { it.reconnect() }
                if (ok && !startingNew) {
                    skipTour()
                    restores++
                    show(tr("Restored"), tr("Gryt is joining your servers with it now."))
                }
                startingNew = false
            }
            "backup_unreachable" -> backupUnreachable = true
            "scanned" -> {
                val pending = scanPending ?: return
                val want = e.optString("want")
                if (want != scanning) return
                scanPending = null
                if (!e.optBoolean("ok")) {
                    scanRefused = pending
                    scanHint = e.text("text")
                    return
                }
                scanning = null
                scanHint = null
                if (want == "words") scannedWords = pending
                else openPairing(LinkRole.Approver)?.send(JSONObject(mapOf("type" to "approve_start", "relay" to relay, "qr" to pending)))
            }
            "theme" -> if (e.text("id") == themeId) {
                e.text("error")?.let {
                    show(it)
                    pickTheme(null)
                } ?: run {
                    palette = Palette(e.getJSONObject("dark").colours(), e.getJSONObject("light").colours())
                    appChat = dmTheme(e.optJSONObject("chat"))
                }
            }
            "dm_themes" -> {
                dmThemes = dmThemeSections(e)
                themePrompt = e.getString("prompt")
            }
            "theme_turned" -> themeTurned(e.getString("path"), e.getBoolean("ok"))
            "theme_made" -> e.text("error")?.let(::show) ?: making?.let {
                making = it.copy(leads = e.getJSONArray("leads").let { all -> (0 until all.length()).map { i -> all.getJSONArray(i).let { l -> listOf(l.getString(0), l.getString(1)) } } })
                dmDraft = dmDraft?.copy(theme = dmTheme(e.getJSONObject("theme")))
            }
            "dm_art" -> gotDmArt(e)
            "theme_presets" -> {
                themePresets = e.getJSONArray("collections").objects().map { g -> ThemeCollection(g.getString("name"), g.optString("note"), g.getJSONArray("themes").objects().map(::themeEntry)) }
                yourThemes = e.optJSONArray("yours")?.objects()?.map(::themeEntry).orEmpty()
            }
            "notices" -> gotInbox(inboxOf(e))
            "mic_level" -> micCheck.push(e.getDouble("db"))
            "notify_prefs" -> {
                val presets = { key: String -> e.getJSONArray(key).objects().map { it.getString("id") to it.getString("label") } }
                notify = NotifyPrefs(
                    e.getString("global"), e.getJSONObject("servers").let { s -> s.keys().asSequence().associateWith { s.getString(it) } }, e.getBoolean("dm_text"),
                    e.getString("message_sound"), e.getString("ringtone"), presets("message_sounds"), presets("ringtones"),
                    e.getJSONArray("conversations").objects().associate { (it.getString("host") to it.getString("id")) to it.getString("level") },
                )
            }
            "theme_editor" -> themeEditor = themeEditorView(e)
            "theme_edited" -> {
                val view = themeEditorView(e.getJSONObject("editor"))
                themeEditor = view
                if (view.id != null && view.id != themeId) pickTheme(view.id) else you.send(JSONObject(mapOf("type" to "theme", "id" to themeId)))
                you.send(JSONObject(mapOf("type" to "theme_presets")))
            }
            "theme_read" -> themeReading = ThemeReading(e.text("name"), e.optJSONArray("swatches")?.let { a -> (0 until a.length()).map { a.optString(it).let(::parseHex) } }.orEmpty(), e.text("error"))
            "theme_saved" -> e.text("error")?.let { show(it) } ?: run {
                importingTheme = false
                themeReading = null
                pickTheme(e.text("id"))
                you.send(JSONObject(mapOf("type" to "theme_presets")))
            }
            "error" -> show(e.getString("message"))
        }
    }

    fun signIn(register: Boolean = false) {
        accounts.cancel()
        you.send(signInCommand(register))
    }

    fun signInCommand(register: Boolean, adding: File? = null) =
        JSONObject(mapOf("type" to "account_sign_in", "device" to Build.MODEL, "platform" to "android", "register" to register, "issuer" to (dev.issuer ?: authIssuer), "identity_service" to (dev.identityService ?: authIdentity), "accounts" to adding?.path))

    fun browse(url: String) = context.startActivity(Intent(Intent.ACTION_VIEW, android.net.Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))

    fun signOut() {
        you.send(JSONObject(mapOf("type" to "account_sign_out")))
    }

    fun signedInAt(url: String) {
        val back = JSONObject(mapOf("type" to "account_callback", "url" to url))
        if (!accounts.signedInAt(back)) you.send(back)
    }

    fun revealWords() {
        revealing = true
        you.send(JSONObject(mapOf("type" to "seed_words")))
    }

    fun hideWords() {
        revealing = false
        words = null
    }

    fun copyWords() {
        val text = words?.joinToString(" ") ?: return
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        val clip = ClipData.newPlainText(tr("Gryt recovery words"), text)
        clip.description.extras = PersistableBundle().apply { putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true) }
        clipboard.setPrimaryClip(clip)
        show(tr("Copied"), tr("It clears from the clipboard in a minute."))
        clipClear?.cancel()
        clipClear = scope.launch {
            delay(60_000)
            // Android 10+ can't read the clipboard from the background, so an unreadable clip is cleared too.
            val now = clipboard.primaryClip
            if (now != null && now.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString() != text) return@launch
            if (Build.VERSION.SDK_INT >= 28) clipboard.clearPrimaryClip() else clipboard.setPrimaryClip(ClipData.newPlainText("", ""))
        }
    }

    fun startScan(want: String) {
        val turn = ++scanTurn
        askCamera { allowed ->
            if (turn != scanTurn) return@askCamera
            scanning = want
            cameraBlocked = !allowed
            scanHint = null
            scanPending = null
            scanRefused = null
            if (!allowed) show(tr("Gryt can’t use the camera"), tr("Allow it for Gryt in Settings, or type it instead."))
        }
    }

    fun scanned(text: String) {
        val want = scanning ?: return
        if (scanPending != null || text == scanRefused) return
        scanPending = text
        you.send(JSONObject(mapOf("type" to "scan", "text" to text, "want" to want)))
    }

    fun stopScan() {
        scanTurn++
        scanning = null
        scanHint = null
        scanPending = null
        scanRefused = null
    }

    fun restore(entry: String) {
        if (inCall != null) return show(tr("Leave the call first"), tr("Restoring reconnects to every server."))
        connections.values.forEach { it.stop() }
        you.send(JSONObject(mapOf("type" to "seed_restore", "words" to entry, "hosts" to JSONArray(servers.map { it.host }))))
    }

    fun retryBackup() {
        backupUnreachable = false
        restoreError = null
        // Asks for the key again, also with no server to join.
        askInbox()
        connections.values.forEach { it.reconnect() }
    }

    fun startNew() {
        startingNew = true
        connections.values.forEach { it.stop() }
        you.send(JSONObject(mapOf("type" to "seed_new", "hosts" to JSONArray(servers.map { it.host }))))
    }

    private val relay get() = dev.relay ?: "https://id.gryt.chat"

    // The other device has said yes and this one is still keeping what it got.
    val linkFinishing get() = pairing != null && linkCommitted && link?.phase !in listOf("done", "ended")

    fun showLinking() = show(tr("Linking is still finishing"), tr("Try again once it’s done."))

    private fun openPairing(role: LinkRole): GrytSession? {
        if (linkFinishing) {
            showLinking()
            return null
        }
        cancelPairing()
        val session = GrytSession(storage = storage)
        pairing = session
        linkRole = role
        linkCommitted = false
        approving = false
        pairingJob = scope.launch(Dispatchers.Main) { session.events.collect(::applyPairing) }
        return session
    }

    fun linkThisDevice(anyway: Boolean = false) {
        openPairing(LinkRole.NewDevice)?.send(JSONObject(mapOf("type" to "link_start", "relay" to relay, "name" to android.os.Build.MODEL, "app" to "Gryt", "platform" to "android", "hosts" to JSONArray(servers.map { it.host }), "anyway" to anyway)))
    }

    fun approveDevice(code: String) {
        if (code.isBlank()) return show(tr("Type the code from the other device first"))
        openPairing(LinkRole.Approver)?.send(JSONObject(mapOf("type" to "approve_start", "relay" to relay, "code" to code.trim())))
    }

    fun answerMatch(match: Boolean) {
        if (link?.phase != "confirming" || approving) return
        if (!match) {
            pairing?.send(JSONObject(mapOf("type" to "approve_stop", "reason" to "mismatch")))
            return
        }
        approving = true
        val session = pairing
        askOwner(link?.device?.let { trf("Link {device}", "device" to it) } ?: tr("Link this device")) { ok ->
            if (session !== pairing || link?.phase != "confirming") return@askOwner
            approving = false
            if (!ok) return@askOwner show(tr("Not linked yet"), tr("Unlock to approve it, or tap They don't match."))
            linkCommitted = true
            val list = JSONArray(servers.map { JSONObject(mapOf("host" to it.host, "name" to it.name, "secure" to it.secure, "nickname" to connections[it.host]?.mine?.name)) })
            pairing?.send(JSONObject(mapOf("type" to "approve", "servers" to list, "name" to Build.MODEL)))
        }
    }

    fun linkMatch() {
        if (link?.phase != "comparing" || linkRole != LinkRole.NewDevice) return
        pairing?.send(JSONObject(mapOf("type" to "link_match")))
        linkMatched = true
    }

    fun mismatch() {
        if (link?.phase == "comparing") pairing?.send(JSONObject(mapOf("type" to "link_stop", "reason" to "mismatch")))
    }

    fun leaveLink() {
        if (!linkCommitted || link?.phase in listOf("done", "ended")) cancelPairing()
    }

    fun cancelPairing() {
        if (link?.phase !in listOf("done", "ended")) {
            pairing?.send(JSONObject(mapOf("type" to if (linkRole == LinkRole.Approver) "approve_stop" else "link_stop", "reason" to "cancelled")))
        }
        pairingJob?.cancel()
        pairing?.close()
        pairing = null
        linkRole = null
        link = null
        linkQr = null
        linkHosts = emptyList()
        linkSteps = emptyList()
    }

    private fun applyPairing(e: JSONObject) {
        when (e.optString("type")) {
            "event_overflow" -> {
                cancelPairing()
                show(tr("Linking was interrupted"), tr("Check linked devices before trying again."))
            }
            "link", "approve" -> {
                val emoji = e.optJSONArray("emoji")?.objects()?.map { it.getString("emoji") to it.getString("name") }.orEmpty()
                val state = PairingState(e.getString("phase"), e.text("code"), emoji, e.text("from"), e.optJSONObject("device")?.text("name"), e.text("text"), e.text("near"), e.text("url"))
                link = state
                if (state.phase == "comparing") linkMatched = false
                if (state.phase == "browser") state.url?.let { context.startActivity(Intent(Intent.ACTION_VIEW, android.net.Uri.parse(it)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                if (state.phase == "showing") e.text("qr")?.let { pairing?.send(JSONObject(mapOf("type" to "qr", "text" to it, "px" to 512))) }
                if (state.phase == "joining") {
                    sendReady(false)
                    scope.launch {
                        delay(30_000)
                        sendReady(true)
                    }
                }
            }
            "art" -> if (e.optString("kind") == "qr") linkQr = e.text("png")?.let { Base64.decode(it, Base64.DEFAULT) }?.let { BitmapFactory.decodeByteArray(it, 0, it.size)?.asImageBitmap() }
            "link_steps" -> linkSteps = e.getJSONArray("rows").objects().map { LinkStep(it.getString("title"), it.text("detail"), it.getString("state"), it.optDouble("share").takeUnless(Double::isNaN)?.toFloat()) }
            "link_committing" -> linkCommitted = true
            "link_commit" -> {
                // Somebody with another device has been shown around already.
                skipTour()
                linkCommitted = true
                val linked = e.optJSONArray("servers")?.objects().orEmpty()
                linkHosts = linked.map { it.getString("host") }
                you.send(JSONObject(mapOf("type" to "account")))
                you.send(JSONObject(mapOf("type" to "profile")))
                connections.values.forEach { it.reconnect() }
                linked.filter { s -> servers.none { it.host == s.getString("host") } }.forEach {
                    val server = JoinedServer(it.getString("host"), it.optString("name"), it.text("scheme")?.let { s -> s != "http" })
                    servers.add(server)
                    connect(server)
                }
                if (activeHost == null) servers.firstOrNull()?.let { select(it.host) }
                save()
                pairing?.send(JSONObject(mapOf("type" to "link_committed", "ok" to true)))
            }
            "link_history" -> pairing?.send(JSONObject(mapOf("type" to "link_history_kept", "ok" to true)))
            "error" -> show(e.getString("message"))
        }
    }

    private fun sendReady(force: Boolean) {
        if (link?.phase != "joining" || linkHosts.isEmpty()) return
        val devices = linkHosts.mapNotNull { host -> connections[host]?.mlsDevice?.let { JSONObject(mapOf("host" to host, "device_id" to it)) } }
        pairing?.send(JSONObject(mapOf("type" to "link_joined", "count" to devices.size)))
        if (!force && devices.size < linkHosts.size) return
        linkHosts = emptyList()
        pairing?.send(JSONObject(mapOf("type" to "link_ready", "devices" to JSONArray(devices))))
    }

    private fun named(name: String) {
        nickname = name
        drawOwl()
    }

    fun noteAccount() {
        val name = shownName
        if (accountKnown && name != null) accounts.note(name, account?.let { it.email ?: msg("Signed in") })
    }

    // Everything this account has going, before the app starts again. Its servers go first, so nothing registers for notifications after push_leave.
    suspend fun close() {
        connection?.mine?.picture?.let(::wholeImage)?.let { face ->
            storage.face = java.io.ByteArrayOutputStream().also { face.asAndroidBitmap().scale(FACE, FACE).compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        }
        leaveCall()
        cancelPairing()
        connections.values.forEach { it.stop() }
        you.send(JSONObject(mapOf("type" to "push_leave", "relay" to dev.pushRelay)))
        repeat(30) { if (!pushLeft) delay(100) }
        // Drafts are written 350 ms after the last key.
        delay(400)
        prefs.edit().commit()
    }

    val shownName: String? get() = connection?.mine?.name ?: nickname
    val picture: ImageBitmap? get() = image(connection?.mine?.picture)

    private class Loaded(val still: ImageBitmap, val moving: MovingPicture?) { val bytes = still.width * still.height * 4L + (moving?.bytes ?: 0) }

    // One state per picture, so one arriving redraws only what shows it. The one read longest ago comes first.
    private val images = LinkedHashMap<String, MutableState<Loaded?>>(64, 0.75f, true)
    private var imageBytes = 0L
    // Dropped from here but maybe still on screen.
    private val dropped = mutableMapOf<String, WeakReference<ImageBitmap>>()
    private val tried = mutableMapOf<String, String>()
    private val waiting = mutableMapOf<String, MutableSet<String>>()

    private fun fetch(url: String, key: String) {
        val keys = waiting.getOrPut(url) { mutableSetOf() }
        if (!keys.add(key) || keys.size > 1) return
        if (url.startsWith("file://")) gotImage(url) { runCatching { File(url.removePrefix("file://")).readBytes() }.getOrNull() }
        else you.send(JSONObject(mapOf("type" to "fetch_image", "url" to url)))
    }

    private fun gotImage(url: String, read: () -> ByteArray?) = scope.launch(Dispatchers.Main) {
        val data = withContext(Dispatchers.Default) { read() }
        val keys = waiting.remove(url).orEmpty()
        // A list of faces unpacked here would hold up the screen.
        val got = withContext(Dispatchers.Default) {
            keys.mapNotNull { key ->
                val side = key.substringAfterLast('@').toInt()
                data?.let { decodeUpright(it, side) }?.let { key to Loaded(it.asImageBitmap(), if (side == FACE) null else MovingPicture.from(data)) }
            }
        }
        for ((key, loaded) in got) images.getOrPut(key) { mutableStateOf(null) }.let {
            imageBytes += loaded.bytes - (it.value?.bytes ?: 0)
            it.value = loaded
        }
        // The link may have lapsed: one new one per link, so a file that's gone isn't asked for again and again.
        if (got.isEmpty() && keys.isNotEmpty() && relinked.add(url)) freshLink(url) { if (it != null && relinked.add(it)) keys.forEach { key -> fetch(it, key) } }
        dropOldImages()
    }

    private fun dropOldImages() {
        dropped.values.removeAll { it.get() == null }
        val oldest = images.entries.iterator()
        while (imageBytes > IMAGES_KEPT && oldest.hasNext()) {
            val (key, state) = oldest.next()
            val old = state.value ?: continue
            imageBytes -= old.bytes
            oldest.remove()
            if (old.moving == null) dropped[key] = WeakReference(old.still)
            tried.remove(key)?.let(relinked::remove)
        }
    }

    // Somebody who left the server is still in their conversations.
    fun picture(conn: ServerConnection?, id: String?) = image(conn?.member(id)?.picture ?: conn?.met?.get(id), FACE)

    fun owl(name: String) = image("gryt-owl:/${android.net.Uri.encode(name)}")

    var playingLink by mutableStateOf<Any?>(null)
    val loadedLinks = mutableStateMapOf<String, Boolean>()
    // The link whose Load was just tapped. With no picture to show first, it opens at once.
    var openedLink: String? = null

    // The picture now: a moving one's current frame, and reading it here keeps it going.
    fun movingImage(url: String?, side: Int = 0): ImageBitmap? = loaded(url, side)?.let { it.moving?.current() ?: it.still }

    private val relinked = mutableSetOf<String>()
    // Without what signs a link, which changes, but with the version of a picture that keeps its address.
    private fun imageKey(url: String, side: Int) = "${url.substringBefore('?')}${url.substringAfter('?', "").split('&').firstOrNull { it.startsWith("v=") }.orEmpty()}${if ("thumb=1" in url) "#t" else ""}@$side"

    // Links from a server lapse after a few minutes. Null when it isn't a server's file or the server isn't there.
    fun freshLink(url: String, then: (String?) -> Unit) {
        val conn = connections[url.substringAfter("://").substringBefore('/')]?.takeIf { url.startsWith("http") && it.status == ConnectionStatus.Ready } ?: return then(null)
        conn.freshLink(url, then)
    }

    // Side is about how big it's drawn, in pixels. Zero is the whole picture.
    fun image(url: String?, side: Int = 0): ImageBitmap? = loaded(url, side)?.still

    fun wholeImage(url: String?): ImageBitmap? = own(url, 0)?.still

    // One of another size stands in while its own is on the way.
    private fun loaded(url: String?, side: Int): Loaded? =
        own(url, side) ?: url?.let { listOf(0, PICTURE, FACE).firstNotNullOfOrNull { other -> images[imageKey(url, other)]?.value } }

    private fun own(url: String?, side: Int): Loaded? {
        val key = imageKey(url ?: return null, side)
        val state = images.getOrPut(key) { mutableStateOf(dropped.remove(key)?.get()?.let { Loaded(it, null) }?.also { imageBytes += it.bytes }) }
        if (state.value == null && tried.put(key, url) != url) fetch(url, key)
        return state.value
    }
    private var owlName: String? = null

    fun drawOwl() {
        val name = shownName ?: return
        if (name == owlName) return
        owlName = name
        noteAccount()
        you.send(JSONObject(mapOf("type" to "owl", "nickname" to name, "px" to 192)))
    }

    fun setPicture(uri: android.net.Uri) {
        val connection = connection ?: return
        val mime = context.contentResolver.getType(uri)?.takeIf { it.startsWith("image/") } ?: "image/jpeg"
        val file = java.io.File(context.cacheDir, java.util.UUID.randomUUID().toString())
        scope.launch {
            val copied = withContext(Dispatchers.IO) { runCatching { context.contentResolver.openInputStream(uri)!!.use { input -> file.outputStream().use { input.copyTo(it) } } }.isSuccess }
            if (copied) connection.setPicture(file.path, mime) else show(tr("Couldn't read that picture"))
        }
    }

    fun rename(typed: String) {
        val name = typed.trim()
        if (name.isEmpty() || name == shownName) return
        connection?.setNickname(name) ?: you.send(JSONObject(mapOf("type" to "set_nickname", "nickname" to name)))
    }

    fun changeContact(next: ContactPrefs) {
        contact = next
        prefs.edit().putString("gryt.contactPrefs", JSONObject(mapOf("messages" to next.messages, "calls" to next.calls)).toString()).apply()
        connections.values.forEach { it.setContactPrefs(next) }
    }
    val server: JoinedServer? get() = servers.firstOrNull { it.host == activeHost }
    val connection: ServerConnection? get() = activeHost?.let { connections[it] }

    fun serverName(host: String): String = servers.firstOrNull { it.host == host }?.name?.ifEmpty { null } ?: host

    fun show(title: String, detail: String? = null) {
        toast = Toast(title, detail)
    }

    fun dismissSheet() {
        sheet?.onCancel?.invoke()
        sheet = null
    }

    fun completeWelcome() {
        welcomeSeen = true
        prefs.edit().putBoolean("gryt.welcome", true).apply()
    }

    fun lookOnNetwork() {
        stopLooking()
        val session = GrytSession()
        lanSession = session
        looking = true
        lanTimeout = scope.launch {
            delay(8000)
            if (lanServers.isEmpty()) {
                looking = false
                lanNothing = true
            }
        }
        multicast = context.applicationContext.getSystemService(WifiManager::class.java).createMulticastLock("gryt-lan").apply {
            setReferenceCounted(false)
            acquire()
        }
        session.send(JSONObject(mapOf("type" to "lan_scan", "action" to "start")))
        lanJob = scope.launch {
            session.events.collect { e ->
                when (e.optString("type")) {
                    "event_overflow" -> {
                        stopLooking()
                        lanError = tr("Discovery fell behind. Try scanning again.")
                    }
                    "lan_server" -> {
                        val found = LanServer(e.getString("name"), e.getString("host"), e.getInt("port"), e.getString("addr"))
                        if (found !in lanServers) lanServers += found
                    }
                    "lan_server_gone" -> lanServers = lanServers.filterNot { it.host == e.getString("host") && it.port == e.getInt("port") }
                    "error" -> if (e.getString("message").startsWith("lan_scan")) {
                        stopLooking()
                        lanError = e.getString("message").removePrefix("lan_scan couldn't start: ")
                    } else {
                        show(e.getString("message"))
                    }
                }
            }
        }
    }

    fun stopLooking() {
        lanJob?.cancel()
        lanTimeout?.cancel()
        lanError = null
        lanNothing = false
        lanSession?.close()
        lanSession = null
        multicast?.release()
        multicast = null
        looking = false
        lanServers = emptyList()
    }

    fun add(input: String) {
        val typed = GrytSession.ask(JSONObject(mapOf("type" to "server_input", "input" to input)))
        val host = typed?.optString("host").orEmpty()
        if (typed == null || host.isEmpty()) return show(tr("Type an address first"))
        join(host, host, typed.optString("code"), if (typed.isNull("secure")) null else typed.getBoolean("secure"))
        select(host)
        addServerOpen = false
        tab = Tab.Server
    }

    fun whenTermsAgreed(then: () -> Unit) {
        val held = prefs.getString("gryt.terms", null)?.let { runCatching { JSONObject(it).optString("version") }.getOrNull() }
        if (held != null && held >= TERMS_VERSION) then() else termsWaiting = then
    }

    fun agreeToTerms() {
        val agreed = JSONObject(mapOf("version" to TERMS_VERSION, "agreedAt" to java.time.Instant.now().toString()))
        prefs.edit().putString("gryt.terms", agreed.toString()).apply()
        termsWaiting?.invoke()
        termsWaiting = null
    }

    fun declineTerms() {
        termsWaiting = null
    }

    fun select(host: String) {
        openId = null
        activeHost = host
        save()
    }

    fun goToChannel(host: String, channelId: String) {
        if (connections[host] == null) return
        select(host)
        this.channelId = channelId
        tab = Tab.Server
    }

    fun shareTo(host: String, channelId: String) {
        share?.let { connections[host]?.shared?.set(channelId, it) }
        share = null
        select(host)
        this.channelId = channelId
        tab = Tab.Server
    }

    fun leave(host: String) {
        if (inCall?.server?.host == host) leaveCall()
        calls.endCalls(host)
        connections.remove(host)?.stop()
        servers.removeAll { it.host == host }
        if (activeHost == host) activeHost = servers.firstOrNull()?.host
        save()
    }

    val inCall: ServerConnection? get() = connections.values.firstOrNull { it.call != null }

    fun startCall(connection: ServerConnection, conversation: Conversation, video: Boolean = false) {
        if (connection.calling?.conversationId == conversation.id) return leaveCall()
        callOpen = true
        if (connection.call?.channelId == conversation.id) return
        withMic {
            val was = inCall?.call
            inCall?.leaveVoice()
            connection.onConnected = null
            if (video) askCamera { ok -> if (ok) connection.onConnected = { connection.setCamera(context, true) { show(it) } } }
            connection.ring(conversation.id)
            connection.joinVoice(conversation.id, conversation.title, true, was?.muted == true, was?.deafened == true)
            calls.startOutgoing(connection.server.host, conversation.id, conversation.title)
            audio.start(telecom = true)
        }
    }

    fun answer(host: String, conversation: String) {
        val connection = connections[host] ?: return
        callOpen = true
        if (connection.call?.channelId == conversation) return
        calls.answered(host, conversation)
        withMic {
            val was = inCall?.call
            inCall?.leaveVoice()
            connection.answer(conversation, connection.title(conversation, connection.ringing?.fromName ?: tr("Call")), was?.muted == true, was?.deafened == true)
            audio.start(telecom = true)
        }
    }

    fun hangUp(host: String, conversation: String, ringing: Boolean) {
        val connection = connections[host] ?: return
        if (ringing) connection.decline(conversation) else if (connection.call?.channelId == conversation) leaveCall()
    }

    fun setMuted(host: String, conversation: String, muted: Boolean) {
        val connection = connections[host] ?: return
        val call = connection.call?.takeIf { it.channelId == conversation } ?: return
        if (call.muted != muted) connection.setVoice(muted, call.deafened)
    }

    fun joinVoice(channel: Channel) {
        val connection = connection ?: return
        if (channel.look.locked) return show(tr("You can’t join this voice channel."))
        callOpen = true
        if (connection.call?.channelId == channel.id) return
        withMic {
            val was = inCall?.call
            inCall?.leaveVoice()
            connection.joinVoice(channel.id, channel.name, muted = was?.muted == true, deafened = was?.deafened == true)
            audio.start()
        }
    }

    private fun withMic(then: () -> Unit) {
        if (dev.mic != null) return then()
        askMic { allowed ->
            if (allowed) then() else {
                callOpen = false
                show(tr("Gryt needs the microphone for voice."))
            }
        }
    }

    fun leaveCall() {
        inCall?.let { c -> c.call?.let { calls.ended(c.server.host, it.channelId) } }
        inCall?.leaveVoice()
        callOpen = false
        audio.stop()
    }

    fun openMember(member: Member, on: ServerConnection? = connection) {
        sheetMember = member
        sheet = on?.let { memberSheet(this, member, it) }
        on?.ask(JSONObject(mapOf("type" to "member_actions", "server_user_id" to member.id)))
    }

    fun openSettings(page: AdminPage? = null) {
        settingsPage = page
        settingsForm = null
        settingsOpen = true
        switcherOpen = false
    }

    fun moveServer(at: Int, to: Int) {
        if (at !in servers.indices || to !in servers.indices) return
        servers.add(to, servers.removeAt(at))
        save()
    }

    fun copyInvite(link: String) = copy(link, tr("Copied invite link"))

    fun pasted() = context.getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString().orEmpty()

    fun copy(text: String, toast: String) {
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Gryt", text))
        show(toast)
    }

    fun copyAddress(host: String) {
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(tr("Address"), host))
    }

    private fun join(host: String, name: String, code: String, secure: Boolean?) {
        val had = connections[host]
        if (servers.none { it.host == host }) {
            val server = JoinedServer(host, name, secure)
            servers.add(server)
            connect(server, code.ifEmpty { null })
        } else if (code.isNotEmpty() && had != null && had.status != ConnectionStatus.Ready) {
            had.invite = code
            had.reconnect()
        }
    }

    fun accept(invite: InviteLink) {
        join(invite.host, invite.name, invite.code, invite.secure)
        select(invite.host)
        tab = Tab.Server
    }

    private fun connect(server: JoinedServer, invite: String? = null) {
        val connection = ServerConnection(server, scope, dev, storage)
        connection.invite = invite
        connection.pushToTalk = pushToTalk
        connection.onToast = { show(it) }
        connection.onThemeWorn = ::themeWorn
        connection.onApproveAsk = { approveAsks.add(it) }
        connection.onMemberActions = { id -> sheetMember?.takeIf { it.id == id && sheet != null }?.let { sheet = memberSheet(this, it, connection) } }
        connection.onMlsReady = {
            sendReady(false)
            pushReady(connection)
        }
        connection.onChannels = { pushReady(connection) }
        // The leave and failure sounds wait until the call has let go of the audio.
        connection.onSound = { if (playSounds) playSound(context, it, if (it == "disconnect" || it == "voice-failed") 400 else 0) }
        connection.onNotice = { n ->
            if (foreground && activeHost != server.host) {
                if (playSounds) playSound(context, "message-${n.optString("sound")}")
                show(n.text("channel")?.let { "${server.name} · #$it" } ?: server.name, n.optString("sender").ifEmpty { null }?.let { "$it: ${n.optString("text")}" } ?: n.optString("text"))
            }
        }
        connection.onInbox = ::gotInbox
        connection.onBackupUnreachable = { backupUnreachable = true }
        connection.onReady = {
            connection.setBackground(!foreground)
            pushReady(connection)
        }
        connection.onRing = { ring ->
            if (!foreground) calls.reportIncoming(server.host, ring.conversationId, connection.title(ring.conversationId, ring.fromName), ring.expiresAt)
        }
        connection.onRingEnded = { id, message ->
            if (connection.call?.channelId != id) calls.ended(server.host, id)
            message?.let { show(it) }
        }
        connection.onCallConnected = { calls.connected(server.host, it) }
        connection.onCallEnded = { id, message ->
            calls.ended(server.host, id)
            callOpen = false
            audio.stop()
            message?.let { show(it) }
        }
        connection.onOpenDm = { id ->
            openDm = DmTarget(server.host, id)
            tab = Tab.Messages
        }
        connection.onLook = { look ->
            val i = servers.indexOfFirst { it.host == server.host }
            if (i >= 0 && servers[i].look != look) {
                servers[i] = servers[i].copy(look = look)
                save()
            }
        }
        connection.onName = { name ->
            val i = servers.indexOfFirst { it.host == server.host }
            if (name.isNotEmpty() && i >= 0 && servers[i].name != name) {
                servers[i] = servers[i].copy(name = name)
                save()
            }
        }
        connections[server.host] = connection
        connection.contact = contact
        connection.start()
    }

    private val notificationsOn get() = context.getSystemService(NotificationManager::class.java).areNotificationsEnabled()

    var pushChoices by mutableStateOf(JSONObject(prefs.getString("gryt.pushChoice", null) ?: "{}").let { j -> j.keys().asSequence().associateWith { j.getBoolean(it) } })
        private set

    private fun pushChoice(host: String): Boolean? = pushChoices[host]

    private fun pushReady(connection: ServerConnection) {
        val host = connection.server.host
        when (pushChoice(host)) {
            true -> pushToken?.takeIf { notificationsOn }?.let { connection.registerPush(it, dev.pushRelay) } ?: askForPushToken()
            false -> {}
            null -> if (foreground && host !in pushAsks) pushAsks.add(host)
        }
    }

    fun answerApprove(yes: Boolean) {
        val ask = approveAsks.removeFirstOrNull() ?: return
        if (yes) {
            tab = Tab.You
            youPage = YouPage.LinkOther
        } else {
            connections[ask.host]?.approveDeny(ask.id)
            show(ask.notMeTitle, ask.notMeBody)
        }
    }

    fun answerPush(host: String, yes: Boolean) {
        pushAsks.remove(host)
        pushChoices = pushChoices + (host to yes)
        prefs.edit().putString("gryt.pushChoice", JSONObject(pushChoices).toString()).apply()
        connections[host]?.let { if (yes) pushReady(it) else it.unregisterPush(dev.pushRelay) }
    }

    private fun askForPushToken() {
        messagesChannel(context)
        askNotify { allowed ->
            when {
                !allowed -> {}
                dev.pushToken != null -> pushToken = dev.pushToken
                // No Firebase config in the build means no default app, and getInstance throws.
                else -> runCatching { FirebaseMessaging.getInstance().token.addOnSuccessListener { pushToken = it } }
            }
        }
    }

    fun openPushed(tag: String, blob: String) {
        val opened = GrytSession.openPush(storage, tag, blob) ?: return
        val host = opened.text("host")?.takeIf { h -> servers.any { it.host == h } } ?: return
        select(host)
        val open = opened.optJSONObject("open")
        val to = open?.text("to")
        val id = open?.text("id")
        when {
            to == "friends" -> {
                tab = Tab.Notifications
                requestsOpen = true
            }
            to == "you" -> tab = Tab.You
            to == "conversation" && id != null -> {
                openDm = DmTarget(host, id)
                jumpTo = open.text("at")
                tab = Tab.Messages
            }
            to == "channel" && id != null -> {
                channelId = id
                spot = open.text("at")?.let { Spot(id, it, null) }
                tab = Tab.Server
            }
            else -> tab = Tab.Server
        }
    }

    private fun save() {
        val list = JSONArray(servers.map { JSONObject(mapOf("host" to it.host, "name" to it.name, "secure" to it.secure, "look" to it.look?.json())) })
        prefs.edit().putString("gryt.servers", list.toString()).putString("gryt.activeServer", activeHost).apply()
    }

    private fun Intent.dev(key: String): String? {
        getStringExtra(key)?.let { prefs.edit().putString(key, it).apply() }
        return prefs.getString(key, null)
    }
}

data class ThemeEntry(val id: String, val name: String, val note: String, val source: String?, val accent: Color?, val link: String? = null)
data class ThemeReading(val name: String?, val swatches: List<Color?>, val error: String?)

private fun themeEntry(it: JSONObject) = ThemeEntry(it.getString("id"), it.getString("name"), it.optString("note"), it.text("source"), it.text("accent")?.let(::parseHex), it.text("link"))
data class ColourRow(val kind: String, val key: String, val label: String, val value: String?)
data class ColourGroup(val title: String, val rows: List<ColourRow>)
data class ThemeEditorView(val id: String?, val name: String, val appearance: String, val groups: List<ColourGroup>)

private fun themeEditorView(e: JSONObject) = ThemeEditorView(
    e.text("id"), e.getString("name"), e.getString("appearance"),
    e.getJSONArray("groups").objects().map { g -> ColourGroup(g.getString("title"), g.getJSONArray("rows").objects().map { ColourRow(it.getString("kind"), it.getString("key"), it.getString("label"), it.text("value")) }) },
)
data class ThemeCollection(val name: String, val note: String, val themes: List<ThemeEntry>)

fun parseHex(v: String) = runCatching { Color(android.graphics.Color.parseColor(v)) }.getOrNull()
fun JSONObject.colours() = keys().asSequence().mapNotNull { k -> parseHex(getString(k))?.let { k to it } }.toMap()

fun blocks(m: JSONObject) = m.optJSONArray("blocks")?.objects()?.map { b ->
    val rows = b.optJSONArray("rows")?.let { a -> (0 until a.length()).map { r -> a.getJSONArray(r).let { row -> (0 until row.length()).map { spans(row.getJSONArray(it)) } } } }.orEmpty()
    MdBlock(b.optString("kind"), spans(b.getJSONArray("runs")), b.optDouble("top", 0.0).toFloat(), rows)
}

private fun spans(a: JSONArray) = a.objects().map {
    Span(it.optString("text"), it.text("style"), it.text("href"), it.text("channel"), it.text("host"), it.text("color"), it.text("color_light"), it.optBoolean("bold"), it.optBoolean("italic"), it.optBoolean("strike"), it.optBoolean("code"))
}
