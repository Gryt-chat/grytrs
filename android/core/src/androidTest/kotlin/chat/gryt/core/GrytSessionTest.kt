package chat.gryt.core

import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Test

class GrytSessionTest {
    @Test
    fun aPingComesBackAsAPongAndJunkAsAnError(): Unit = runBlocking {
        GrytSession().use { s ->
            s.send(JSONObject(mapOf("type" to "ping", "id" to 1)))
            s.send(JSONObject(mapOf("type" to "fly")))
            val pong = withTimeout(5_000) { s.events.first() }
            assertEquals("pong", pong.getString("type"))
            assertEquals(1, pong.getInt("id"))
            assertEquals("error", withTimeout(5_000) { s.events.first() }.getString("type"))
        }
    }

    @Test
    fun joinsAndReadsItsOwnMessageBack(): Unit = runBlocking {
        val host = InstrumentationRegistry.getArguments().getString("grytHost")
        assumeTrue("pass -e grytHost <host:port> to join a server", host != null)
        GrytSession().use { s ->
            s.send(JSONObject(mapOf("type" to "connect", "host" to host, "nickname" to "kotlin", "secret" to SECRET)))
            val channels = withTimeout(20_000) { s.events.first { it.getString("type") == "channels" } }.getJSONArray("channels")
            val text = (0 until channels.length()).map(channels::getJSONObject).first { it.getString("kind") == "text" }.getString("id")
            s.send(JSONObject(mapOf("type" to "join", "conversation_id" to text)))
            withTimeout(10_000) { s.events.first { it.getString("type") == "history" } }
            val said = "kotlin 🦉 ${System.currentTimeMillis()}"
            s.send(JSONObject(mapOf("type" to "send", "conversation_id" to text, "text" to said)))
            withTimeout(10_000) { s.events.first { it.getString("type") == "message" && it.getString("text") == said } }
        }
    }

    private companion object {
        const val SECRET = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc"
    }
}
