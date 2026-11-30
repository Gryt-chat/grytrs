package chat.gryt.core

import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import org.json.JSONObject

internal object GrytNative {
    init {
        System.loadLibrary("gryt")
    }

    external fun sessionNew(config: ByteArray): Long
    external fun sessionSendJson(session: Long, command: ByteArray): Int
    external fun sessionPollEventJson(session: Long): ByteArray?
    external fun sessionFree(session: Long)
}

class GrytSession(config: JSONObject = JSONObject()) : AutoCloseable {
    private var handle = GrytNative.sessionNew(config.toString().toByteArray())

    init {
        check(handle != 0L) { "gryt_session_new refused the config" }
    }

    fun send(command: JSONObject): Unit = synchronized(this) {
        check(handle != 0L) { "the session is closed" }
        check(GrytNative.sessionSendJson(handle, command.toString().toByteArray()) == 0) { "gryt_session_send_json refused $command" }
    }

    val events: Flow<JSONObject> = flow {
        while (true) {
            val event = synchronized(this@GrytSession) {
                if (handle == 0L) return@flow
                GrytNative.sessionPollEventJson(handle)
            }
            if (event == null) delay(20) else emit(JSONObject(String(event)))
        }
    }

    override fun close(): Unit = synchronized(this) {
        if (handle != 0L) GrytNative.sessionFree(handle)
        handle = 0L
    }
}
