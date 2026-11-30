package chat.gryt.core

import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow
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
    external fun receiverFree(receiver: Long)
    external fun storeNew(storage: DeviceStorage): Long
    external fun storeFree(store: Long)
}

class GrytSession(config: JSONObject = JSONObject(), storage: DeviceStorage? = null) : AutoCloseable {
    private val store = storage?.let { GrytNative.storeNew(it).also { s -> check(s != 0L) { "the storage couldn't be bound" } } } ?: 0L
    private var handle = GrytNative.sessionNew(config.toString().toByteArray(), store)
    private val received = Channel<JSONObject>(Channel.UNLIMITED)
    private val receiver: Long

    init {
        if (handle == 0L) GrytNative.storeFree(store)
        check(handle != 0L) { "gryt_session_new refused the config" }
        receiver = GrytNative.sessionSetEventReceiver(handle, this)
        check(receiver != 0L) { "the event receiver couldn't be set" }
    }

    @Suppress("unused")
    private fun onEvent(json: ByteArray) {
        received.trySend(JSONObject(String(json)))
    }

    fun send(command: JSONObject): Unit = synchronized(this) {
        check(handle != 0L) { "the session is closed" }
        check(GrytNative.sessionSendJson(handle, command.toString().toByteArray()) == 0) { "gryt_session_send_json refused $command" }
    }

    val events: Flow<JSONObject> = received.receiveAsFlow()

    override fun close(): Unit = synchronized(this) {
        if (handle != 0L) {
            GrytNative.sessionFree(handle)
            GrytNative.receiverFree(receiver)
            GrytNative.storeFree(store)
            received.close()
        }
        handle = 0L
    }
}
