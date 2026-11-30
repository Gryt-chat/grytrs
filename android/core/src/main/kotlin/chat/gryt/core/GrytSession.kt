package chat.gryt.core

import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow
import org.json.JSONObject

internal object GrytNative {
    init {
        System.loadLibrary("gryt")
    }

    external fun sessionNew(config: ByteArray): Long
    external fun sessionSendJson(session: Long, command: ByteArray): Int
    external fun sessionPollEventJson(session: Long): ByteArray?
    external fun sessionFree(session: Long)
    external fun sessionSetEventReceiver(session: Long, receiver: Any): Long
    external fun receiverFree(receiver: Long)
}

class GrytSession(config: JSONObject = JSONObject()) : AutoCloseable {
    private var handle = GrytNative.sessionNew(config.toString().toByteArray())
    private val received = Channel<JSONObject>(Channel.UNLIMITED)
    private val receiver: Long

    init {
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
            received.close()
        }
        handle = 0L
    }
}
