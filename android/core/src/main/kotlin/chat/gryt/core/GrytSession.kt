package chat.gryt.core

import kotlinx.coroutines.flow.Flow
import org.json.JSONObject

internal object GrytNative {
    init {
        System.loadLibrary("gryt")
    }

    external fun sessionNew(config: ByteArray, store: Long): Long
    external fun sessionSendJson(session: Long, command: ByteArray): Int
    external fun sessionPollEventJson(session: Long): ByteArray?
    external fun sessionFree(session: Long)
    external fun sessionSetEventReceiver(session: Long, receiver: Any): Long
    external fun sessionSetVideoReceiver(session: Long, receiver: Any): Long
    external fun sessionSendVideo(session: Long, track: Int, keyframe: Boolean, data: ByteArray): Int
    external fun receiverFree(receiver: Long)
    external fun lang(request: ByteArray): ByteArray?
    external fun accounts(request: ByteArray): ByteArray?
    external fun langForm(n: Long): Int
    external fun storeNew(storage: DeviceStorage): Long
    external fun storeFree(store: Long)
}

class GrytSession(config: JSONObject = JSONObject(), storage: DeviceStorage? = null) : AutoCloseable {
    private val store = storage?.let { GrytNative.storeNew(it).also { s -> check(s != 0L) { "the storage couldn't be bound" } } } ?: 0L
    private var handle = GrytNative.sessionNew(config.toString().toByteArray(), store)
    private val received = EventInbox(512, JSONObject().put("type", "event_overflow"))
    private val receiver: Long
    private val videoReceiver: Long

    // Called on the call's thread with whole frames of the video asked for with video_watch.
    @Volatile var onVideo: ((user: String, track: Int, codec: Int, data: ByteArray) -> Unit)? = null

    init {
        if (handle == 0L) GrytNative.storeFree(store)
        check(handle != 0L) { "gryt_session_new refused the config" }
        receiver = GrytNative.sessionSetEventReceiver(handle, this)
        check(receiver != 0L) { "the event receiver couldn't be set" }
        videoReceiver = GrytNative.sessionSetVideoReceiver(handle, this)
        check(videoReceiver != 0L) { "the video receiver couldn't be set" }
    }

    @Suppress("unused")
    private fun onFrame(user: String, track: Int, codec: Int, data: ByteArray) {
        onVideo?.invoke(user, track, codec, data)
    }

    @Suppress("unused")
    private fun onEvent(json: ByteArray) {
        val event = JSONObject(String(json))
        val key = event.optString("type").takeIf { it == "voice_report" || it == "sidebar" || it == "reachable" }
        received.offer(event, key)
    }

    fun send(command: JSONObject): Unit = synchronized(this) {
        check(handle != 0L) { "the session is closed" }
        check(GrytNative.sessionSendJson(handle, command.toString().toByteArray()) == 0) { "gryt_session_send_json refused $command" }
    }

    // Your own encoded frame, H.264 Annex B; null outside a call, true when the next one should be a keyframe.
    fun sendVideo(track: Int, keyframe: Boolean, data: ByteArray): Boolean? = synchronized(this) {
        if (handle == 0L) return null
        when (GrytNative.sessionSendVideo(handle, track, keyframe, data)) { -1 -> null; 1 -> true; else -> false }
    }

    val events: Flow<JSONObject> = received.events

    companion object {
        private val bare by lazy { GrytNative.sessionNew("{}".toByteArray(), 0L) }

        // Commands a session answers on the spot with no server, like the tour's.
        fun ask(command: JSONObject): JSONObject? = synchronized(this) {
            bare.takeIf { it != 0L && GrytNative.sessionSendJson(it, command.toString().toByteArray()) == 0 }
                ?.let { GrytNative.sessionPollEventJson(it) }?.let { JSONObject(String(it)) }
        }

        fun openPush(storage: DeviceStorage, tag: String, blob: String): JSONObject? =
            once(storage, JSONObject(mapOf("type" to "push_open", "tag" to tag, "blob" to blob)))?.takeIf { it.optString("type") == "push_preview" }

        // One command that needs the phone's storage and no server, answered on the spot.
        internal fun once(storage: DeviceStorage, command: JSONObject): JSONObject? = each(storage, sequenceOf(command))

        // Several in one session, and the answer after the last.
        internal fun each(storage: DeviceStorage, commands: Sequence<JSONObject>): JSONObject? {
            val store = GrytNative.storeNew(storage).takeIf { it != 0L } ?: return null
            val handle = GrytNative.sessionNew("{}".toByteArray(), store)
            if (handle == 0L) return null.also { GrytNative.storeFree(store) }
            try {
                if (commands.any { GrytNative.sessionSendJson(handle, it.toString().toByteArray()) != 0 }) return null
                return GrytNative.sessionPollEventJson(handle)?.let { JSONObject(String(it)) }
            } finally {
                GrytNative.sessionFree(handle)
                GrytNative.storeFree(store)
            }
        }
    }

    override fun close(): Unit = synchronized(this) {
        if (handle != 0L) {
            GrytNative.sessionFree(handle)
            GrytNative.receiverFree(receiver)
            GrytNative.receiverFree(videoReceiver)
            GrytNative.storeFree(store)
            received.close()
        }
        handle = 0L
    }
}
